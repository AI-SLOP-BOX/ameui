// Package amehost is a small JSON Lines adapter for the native Ame runtime.
// It owns process and protocol plumbing only; layout and rendering stay in Ame.
package amehost

import (
	"bufio"
	"bytes"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"os"
	"os/exec"
	"regexp"
	"strconv"
	"sync"
	"time"
	"unicode/utf8"
)

const (
	ProtocolVersion = 10
	TreeVersion     = 80
)

// Protocol v10 accepts an optional host brand colour on set_theme.
var accentPattern = regexp.MustCompile(`^#[0-9a-fA-F]{6}$`)

// Host owns one native Ame process. Send the initial ViewTree before reading
// events; the runtime responds with a versioned ready record.
type Host struct {
	cmd    *exec.Cmd
	stdin  io.WriteCloser
	stdout *bufio.Scanner
	mu     sync.Mutex
	ready  bool
	closed bool
}

// Start launches command and sends its initial versioned ViewTree JSON.
func Start(command []string, initialTree json.RawMessage) (*Host, error) {
	host, err := launch(command)
	if err != nil {
		return nil, err
	}
	if err := host.SendTree(initialTree); err != nil {
		_ = host.Close()
		return nil, err
	}
	if err := host.waitReady(); err != nil {
		_ = host.Close()
		return nil, err
	}
	return host, nil
}

// StartProgram launches the runtime with a .ame source supplied on command
// line, then validates its ready handshake. Use SendBinding to update the
// program's typed host-owned values.
func StartProgram(command []string) (*Host, error) {
	host, err := launch(command)
	if err != nil {
		return nil, err
	}
	if err := host.waitReady(); err != nil {
		_ = host.Close()
		return nil, err
	}
	return host, nil
}

func launch(command []string) (*Host, error) {
	if len(command) == 0 {
		return nil, errors.New("Ame host command must not be empty")
	}
	cmd := exec.Command(command[0], command[1:]...)
	cmd.Stderr = os.Stderr // stdout remains protocol-only
	stdin, err := cmd.StdinPipe()
	if err != nil {
		return nil, fmt.Errorf("open Ame host stdin: %w", err)
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return nil, fmt.Errorf("open Ame host stdout: %w", err)
	}
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("start Ame host: %w", err)
	}
	host := &Host{cmd: cmd, stdin: stdin, stdout: bufio.NewScanner(stdout)}
	host.stdout.Buffer(make([]byte, 64*1024), 8*1024*1024)
	return host, nil
}

func (h *Host) waitReady() error {
	ready, err := h.Next()
	if err != nil {
		return err
	}
	if ready["type"] != "ready" {
		return fmt.Errorf("expected Ame host ready handshake, got %v", ready)
	}
	return nil
}

// Next reads one protocol event and validates the first ready handshake.
func (h *Host) Next() (map[string]any, error) {
	if !h.stdout.Scan() {
		if err := h.stdout.Err(); err != nil {
			return nil, fmt.Errorf("read Ame host event: %w", err)
		}
		return nil, io.EOF
	}
	var event map[string]any
	if err := json.Unmarshal(h.stdout.Bytes(), &event); err != nil {
		return nil, fmt.Errorf("invalid JSON from Ame host: %w", err)
	}
	if event == nil {
		return nil, errors.New("Ame host event must be a JSON object")
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if !h.ready {
		if event["type"] != "ready" || number(event["protocol_version"]) != ProtocolVersion || number(event["tree_version"]) != TreeVersion {
			return nil, fmt.Errorf("incompatible Ame host handshake: %v", event)
		}
		h.ready = true
	}
	return event, nil
}

// SendTree sends a complete shared ViewTree replacement.
func (h *Host) SendTree(tree json.RawMessage) error {
	if err := validateTree(tree); err != nil {
		return err
	}
	return h.write(tree)
}

// SendTheme changes the semantic palette used by the native runtime. The
// optional accent is a #RRGGBB brand colour from host protocol v10; callers
// that pass none keep the v9 wire shape and the runtime theme palette.
func (h *Host) SendTheme(theme string, accent ...string) error {
	if theme != "light" && theme != "dark" {
		return fmt.Errorf("unknown Ame theme %q", theme)
	}
	if len(accent) > 1 {
		return errors.New("accent must be a single #RRGGBB value")
	}
	record := map[string]string{"type": "set_theme", "theme": theme}
	if len(accent) == 1 {
		if !accentPattern.MatchString(accent[0]) {
			return fmt.Errorf("accent must be '#RRGGBB', got %q", accent[0])
		}
		record["accent"] = accent[0]
	}
	return h.writeJSON(record)
}

// SendBinding submits a JSON value for a binding declared in .ame. The native
// runtime rejects unknown names and type mismatches before rebuilding the tree.
func (h *Host) SendBinding(name string, value any) error {
	if !validBindingName(name) {
		return errors.New("binding name must be an Ame identifier")
	}
	encoded, err := json.Marshal(value)
	if err != nil {
		return fmt.Errorf("encode binding value: %w", err)
	}
	decoder := json.NewDecoder(bytes.NewReader(encoded))
	decoder.UseNumber()
	var normalized any
	if err := decoder.Decode(&normalized); err != nil {
		return fmt.Errorf("decode binding value: %w", err)
	}
	if err := validateValue(normalized); err != nil {
		return err
	}
	return h.writeJSON(map[string]any{"type": "set_binding", "name": name, "value": normalized})
}

// SendAsset returns bounded app-owned image bytes requested by the runtime.
// The size check happens before base64 encoding to cap both memory use and the
// JSONL record size at the shared host-protocol limit.
func (h *Host) SendAsset(assetID string, revision uint64, mime string, data []byte) error {
	if err := validateAssetIdentity(assetID, revision); err != nil {
		return err
	}
	if len(data) < 1 || len(data) > 4*1024*1024 {
		return errors.New("Ame asset data must contain 1–4 MiB of bytes")
	}
	switch mime {
	case "image/png", "image/jpeg", "image/webp", "image/gif":
	case "image/svg+xml":
		if !utf8.Valid(data) {
			return errors.New("SVG asset data must be valid UTF-8")
		}
	default:
		return fmt.Errorf("unsupported Ame asset MIME type %q", mime)
	}
	return h.writeJSON(map[string]any{
		"type": "asset_response", "asset_id": assetID, "revision": revision,
		"mime": mime, "data": base64.StdEncoding.EncodeToString(data),
	})
}

// FailAsset returns a recoverable lookup/decode failure for one requested asset.
func (h *Host) FailAsset(assetID string, revision uint64, message string) error {
	if err := validateAssetIdentity(assetID, revision); err != nil {
		return err
	}
	if message == "" {
		return errors.New("Ame asset error message must not be empty")
	}
	return h.writeJSON(map[string]any{
		"type": "asset_response", "asset_id": assetID, "revision": revision,
		"error": truncateRunes(message, 1024),
	})
}

func validateAssetIdentity(assetID string, revision uint64) error {
	if assetID == "" || utf8.RuneCountInString(assetID) > 1024 {
		return errors.New("Ame asset ID must contain 1–1024 characters")
	}
	if revision > 9_007_199_254_740_991 {
		return errors.New("Ame asset revision must be a safe non-negative integer")
	}
	return nil
}

func truncateRunes(value string, limit int) string {
	if limit <= 0 {
		return ""
	}
	if utf8.RuneCountInString(value) <= limit {
		return value
	}
	end := 0
	for range limit {
		_, size := utf8.DecodeRuneInString(value[end:])
		end += size
	}
	return value[:end]
}

func (h *Host) writeJSON(value any) error {
	line, err := json.Marshal(value)
	if err != nil {
		return err
	}
	return h.write(line)
}

func (h *Host) write(line []byte) error {
	var compact bytes.Buffer
	if err := json.Compact(&compact, line); err != nil {
		return fmt.Errorf("invalid Ame protocol JSON: %w", err)
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.closed {
		return errors.New("Ame host is closed")
	}
	if _, err := h.stdin.Write(append(compact.Bytes(), '\n')); err != nil {
		return fmt.Errorf("write Ame host update: %w", err)
	}
	return nil
}

// Close closes stdin and waits for the runtime to exit.
func (h *Host) Close() error {
	h.mu.Lock()
	if h.closed {
		h.mu.Unlock()
		return nil
	}
	h.closed = true
	_ = h.stdin.Close()
	h.mu.Unlock()
	waited := make(chan error, 1)
	go func() { waited <- h.cmd.Wait() }()
	var err error
	timer := time.NewTimer(2 * time.Second)
	defer timer.Stop()
	select {
	case err = <-waited:
	case <-timer.C:
		_ = h.cmd.Process.Kill()
		err = <-waited
	}
	if err != nil {
		return fmt.Errorf("Ame host exited with an error: %w", err)
	}
	return nil
}

func number(value any) int {
	if n, ok := value.(float64); ok {
		if math.IsNaN(n) || math.IsInf(n, 0) || math.Trunc(n) != n || n < math.MinInt || n > math.MaxInt {
			return -1
		}
		return int(n)
	}
	return -1
}

func validateTree(raw json.RawMessage) error {
	var tree struct {
		Version int `json:"version"`
	}
	if err := json.Unmarshal(raw, &tree); err != nil {
		return fmt.Errorf("invalid ViewTree JSON: %w", err)
	}
	if tree.Version != TreeVersion {
		return fmt.Errorf("unsupported ViewTree version %d (supported %d)", tree.Version, TreeVersion)
	}
	return nil
}

func validBindingName(name string) bool {
	if name == "" || !((name[0] >= 'a' && name[0] <= 'z') || (name[0] >= 'A' && name[0] <= 'Z') || name[0] == '_') {
		return false
	}
	for i := 1; i < len(name); i++ {
		c := name[i]
		if !((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_') {
			return false
		}
	}
	return true
}

func validateValue(value any) error {
	switch value := value.(type) {
	case nil:
		return nil
	case bool, string:
		return nil
	case json.Number:
		if integer, err := value.Int64(); err == nil {
			if integer > 9_007_199_254_740_991 || integer < -9_007_199_254_740_991 {
				return errors.New("Ame host binding integers must be cross-language safe")
			}
			return nil
		}
		raw := string(value)
		if !strings.ContainsAny(raw, ".eE") {
			return errors.New("Ame host binding integers must be cross-language safe")
		}
		floating, err := strconv.ParseFloat(raw, 64)
		if err != nil || math.IsNaN(floating) || math.IsInf(floating, 0) {
			return errors.New("Ame host binding floats must be finite")
		}
		if math.Trunc(floating) == floating && (floating > 9_007_199_254_740_991 || floating < -9_007_199_254_740_991) {
			return errors.New("Ame host binding integers must be cross-language safe")
		}
		return nil
	case []any:
		for _, item := range value {
			if err := validateValue(item); err != nil {
				return err
			}
		}
		return nil
	case map[string]any:
		for _, item := range value {
			if err := validateValue(item); err != nil {
				return err
			}
		}
		return nil
	default:
		return fmt.Errorf("unsupported Ame host binding value %T", value)
	}
}
