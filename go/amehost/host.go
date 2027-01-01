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
	"math/big"
	"os"
	"os/exec"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
	"unicode/utf8"
)

const (
	ProtocolVersion = 10
	TreeVersion     = 80

	maxRecordBytes  = 8 * 1024 * 1024
	maxJSONDepth    = 128
	maxJSONKeys     = 65536
	maxJSONKeyRunes = 1024
	maxNumberBytes  = 1024
	maxNumberExp    = 1024
	maxBindingName  = 128
	maxSafeInteger  = 9_007_199_254_740_991
)

// Protocol v10 accepts an optional host brand colour on set_theme.
var accentPattern = regexp.MustCompile(`^#[0-9a-fA-F]{6}$`)

// Host owns one native Ame process. Send the initial ViewTree before reading
// events; the runtime responds with a versioned ready record.
type Host struct {
	cmd        *exec.Cmd
	stdin      io.WriteCloser
	stdout     *bufio.Reader
	stdoutFile *os.File
	mu         sync.Mutex
	ready      bool
	closed     bool
	closeOnce  sync.Once
	closeErr   error
}

// Start launches command and sends its initial versioned ViewTree JSON.
func Start(command []string, initialTree json.RawMessage) (*Host, error) {
	host, err := launch(command)
	if err != nil {
		return nil, err
	}
	if err := host.SendTree(initialTree); err != nil {
		if closeErr := host.Close(); closeErr != nil {
			return nil, errors.Join(err, closeErr)
		}
		return nil, err
	}
	if err := host.waitReady(); err != nil {
		if closeErr := host.Close(); closeErr != nil {
			return nil, errors.Join(err, closeErr)
		}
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
		if closeErr := host.Close(); closeErr != nil {
			return nil, errors.Join(err, closeErr)
		}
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
	stdinRead, stdinWrite, err := os.Pipe()
	if err != nil {
		return nil, fmt.Errorf("open Ame host stdin: %w", err)
	}
	stdoutRead, stdoutWrite, err := os.Pipe()
	if err != nil {
		_ = stdinRead.Close()
		_ = stdinWrite.Close()
		return nil, fmt.Errorf("open Ame host stdout: %w", err)
	}
	cmd.Stdin = stdinRead
	cmd.Stdout = stdoutWrite
	if err := cmd.Start(); err != nil {
		_ = stdinRead.Close()
		_ = stdinWrite.Close()
		_ = stdoutRead.Close()
		_ = stdoutWrite.Close()
		return nil, fmt.Errorf("start Ame host: %w", err)
	}
	if err := stdinRead.Close(); err != nil {
		_ = stdinWrite.Close()
		_ = stdoutRead.Close()
		_ = stdoutWrite.Close()
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
		return nil, fmt.Errorf("close Ame host stdin child pipe: %w", err)
	}
	if err := stdoutWrite.Close(); err != nil {
		_ = stdinWrite.Close()
		_ = stdoutRead.Close()
		_ = cmd.Process.Kill()
		_ = cmd.Wait()
		return nil, fmt.Errorf("close Ame host stdout child pipe: %w", err)
	}
	return &Host{
		cmd:        cmd,
		stdin:      stdinWrite,
		stdout:     bufio.NewReaderSize(stdoutRead, 64*1024),
		stdoutFile: stdoutRead,
	}, nil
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
// Numeric JSON values are returned as json.Number so callers do not lose
// integer precision above 2^53.
func (h *Host) Next() (map[string]any, error) {
	line, err := h.readLine()
	if err != nil {
		return nil, err
	}
	event, err := decodeEvent(line)
	if err != nil {
		return nil, fmt.Errorf("invalid JSON from Ame host: %w", err)
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if !h.ready {
		protocol, protocolOK := exactInteger(event["protocol_version"])
		tree, treeOK := exactInteger(event["tree_version"])
		if event["type"] != "ready" || !protocolOK || protocol != ProtocolVersion || !treeOK || tree != TreeVersion {
			return nil, fmt.Errorf("incompatible Ame host handshake: %v", event)
		}
		h.ready = true
	}
	return event, nil
}

func (h *Host) readLine() ([]byte, error) {
	var line []byte
	for {
		fragment, err := h.stdout.ReadSlice('\n')
		if len(line)+len(fragment) > maxRecordBytes+2 {
			return nil, fmt.Errorf("Ame host event exceeded %d bytes", maxRecordBytes)
		}
		line = append(line, fragment...)
		if errors.Is(err, bufio.ErrBufferFull) {
			continue
		}
		if err != nil {
			if errors.Is(err, io.EOF) && len(line) > 0 {
				return finishRecord(line)
			}
			if errors.Is(err, io.EOF) {
				return nil, io.EOF
			}
			return nil, fmt.Errorf("read Ame host event: %w", err)
		}
		return finishRecord(line)
	}
}

func finishRecord(line []byte) ([]byte, error) {
	record := trimRecordEnding(line)
	if len(record) > maxRecordBytes {
		return nil, fmt.Errorf("Ame host event exceeded %d bytes", maxRecordBytes)
	}
	return record, nil
}

func trimRecordEnding(line []byte) []byte {
	if len(line) > 0 && line[len(line)-1] == '\n' {
		line = line[:len(line)-1]
	}
	if len(line) > 0 && line[len(line)-1] == '\r' {
		line = line[:len(line)-1]
	}
	return line
}

func decodeEvent(line []byte) (map[string]any, error) {
	decoder := json.NewDecoder(bytes.NewReader(line))
	decoder.UseNumber()
	keys := 0
	value, err := decodeJSONValue(decoder, 0, &keys)
	if err != nil {
		return nil, err
	}
	if token, err := decoder.Token(); !errors.Is(err, io.EOF) {
		if err != nil {
			return nil, err
		}
		return nil, fmt.Errorf("unexpected trailing JSON token %v", token)
	}
	event, ok := value.(map[string]any)
	if !ok || event == nil {
		return nil, errors.New("Ame host event must be a JSON object")
	}
	return event, nil
}

func decodeJSONValue(decoder *json.Decoder, depth int, keys *int) (any, error) {
	if depth > maxJSONDepth {
		return nil, fmt.Errorf("Ame host JSON is nested deeper than %d levels", maxJSONDepth)
	}
	token, err := decoder.Token()
	if err != nil {
		return nil, err
	}
	delim, ok := token.(json.Delim)
	if !ok {
		return token, nil
	}
	switch delim {
	case '{':
		object := make(map[string]any)
		for decoder.More() {
			keyToken, err := decoder.Token()
			if err != nil {
				return nil, err
			}
			key, ok := keyToken.(string)
			if !ok {
				return nil, errors.New("Ame host JSON object keys must be strings")
			}
			if err := countKey(key, keys); err != nil {
				return nil, err
			}
			value, err := decodeJSONValue(decoder, depth+1, keys)
			if err != nil {
				return nil, err
			}
			object[key] = value
		}
		end, err := decoder.Token()
		if err != nil {
			return nil, err
		}
		if end != json.Delim('}') {
			return nil, errors.New("unterminated Ame host JSON object")
		}
		return object, nil
	case '[':
		array := make([]any, 0)
		for decoder.More() {
			value, err := decodeJSONValue(decoder, depth+1, keys)
			if err != nil {
				return nil, err
			}
			array = append(array, value)
		}
		end, err := decoder.Token()
		if err != nil {
			return nil, err
		}
		if end != json.Delim(']') {
			return nil, errors.New("unterminated Ame host JSON array")
		}
		return array, nil
	default:
		return nil, fmt.Errorf("unexpected JSON delimiter %q", delim)
	}
}

func countKey(key string, keys *int) error {
	*keys++
	if *keys > maxJSONKeys {
		return fmt.Errorf("Ame host JSON exceeds %d keys", maxJSONKeys)
	}
	if utf8.RuneCountInString(key) > maxJSONKeyRunes {
		return fmt.Errorf("Ame host JSON object key exceeds %d characters", maxJSONKeyRunes)
	}
	return nil
}

func exactInteger(value any) (int64, bool) {
	number, ok := value.(json.Number)
	if !ok {
		return 0, false
	}
	rational, ok := parseBoundedRational(string(number))
	if !ok || !rational.IsInt() || !rational.Num().IsInt64() {
		return 0, false
	}
	return rational.Num().Int64(), true
}

// parseBoundedRational parses a JSON number without letting an oversized
// mantissa or exponent drive big.Rat.SetString into allocating huge big.Ints.
func parseBoundedRational(raw string) (*big.Rat, bool) {
	if len(raw) == 0 || len(raw) > maxNumberBytes {
		return nil, false
	}
	if index := strings.IndexAny(raw, "eE"); index >= 0 {
		exponent := raw[index+1:]
		if len(exponent) > 0 && (exponent[0] == '+' || exponent[0] == '-') {
			exponent = exponent[1:]
		}
		if len(exponent) == 0 || len(exponent) > 4 {
			return nil, false
		}
		value := 0
		for i := 0; i < len(exponent); i++ {
			if exponent[i] < '0' || exponent[i] > '9' {
				return nil, false
			}
			value = value*10 + int(exponent[i]-'0')
		}
		if value > maxNumberExp {
			return nil, false
		}
	}
	rational, ok := new(big.Rat).SetString(raw)
	return rational, ok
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
	record := compact.Bytes()
	if len(record) > maxRecordBytes {
		return fmt.Errorf("Ame protocol record exceeded %d bytes", maxRecordBytes)
	}
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.closed {
		return errors.New("Ame host is closed")
	}
	if _, err := h.stdin.Write(append(record, '\n')); err != nil {
		return fmt.Errorf("write Ame host update: %w", err)
	}
	return nil
}

// Close closes stdin, waits for the runtime to exit, and releases its pipes.
func (h *Host) Close() error {
	h.closeOnce.Do(func() { h.closeErr = h.close() })
	return h.closeErr
}

func (h *Host) close() error {
	h.mu.Lock()
	if h.closed {
		h.mu.Unlock()
		return nil
	}
	h.closed = true
	stdinErr := h.stdin.Close()
	h.mu.Unlock()
	waited := make(chan error, 1)
	go func() { waited <- h.cmd.Wait() }()
	timer := time.NewTimer(2 * time.Second)
	defer timer.Stop()
	var waitErr, killErr error
	select {
	case waitErr = <-waited:
	case <-timer.C:
		if err := h.cmd.Process.Kill(); err != nil && !errors.Is(err, os.ErrProcessDone) {
			killErr = err
		}
		waitErr = <-waited
	}
	stdoutErr := h.stdoutFile.Close()
	var errs []error
	if stdinErr != nil {
		errs = append(errs, fmt.Errorf("close Ame host stdin: %w", stdinErr))
	}
	if killErr != nil {
		errs = append(errs, fmt.Errorf("kill Ame host: %w", killErr))
	}
	if waitErr != nil {
		errs = append(errs, fmt.Errorf("Ame host exited with an error: %w", waitErr))
	}
	if stdoutErr != nil {
		errs = append(errs, fmt.Errorf("close Ame host stdout: %w", stdoutErr))
	}
	return errors.Join(errs...)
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
	if name == "" || len(name) > maxBindingName {
		return false
	}
	if !((name[0] >= 'a' && name[0] <= 'z') || (name[0] >= 'A' && name[0] <= 'Z') || name[0] == '_') {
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
	keys := 0
	return validateValueAt(value, 0, &keys)
}

func validateValueAt(value any, depth int, keys *int) error {
	if depth > maxJSONDepth {
		return fmt.Errorf("Ame host binding value is nested deeper than %d levels", maxJSONDepth)
	}
	switch value := value.(type) {
	case nil:
		return nil
	case bool, string:
		return nil
	case json.Number:
		return validateNumber(value)
	case []any:
		for _, item := range value {
			if err := validateValueAt(item, depth+1, keys); err != nil {
				return err
			}
		}
		return nil
	case map[string]any:
		for key, item := range value {
			if err := countKey(key, keys); err != nil {
				return err
			}
			if err := validateValueAt(item, depth+1, keys); err != nil {
				return err
			}
		}
		return nil
	default:
		return fmt.Errorf("unsupported Ame host binding value %T", value)
	}
}

func validateNumber(value json.Number) error {
	raw := string(value)
	if len(raw) > maxNumberBytes {
		return fmt.Errorf("Ame host binding number exceeds %d bytes", maxNumberBytes)
	}
	if strings.ContainsAny(raw, ".eE") {
		floating, err := strconv.ParseFloat(raw, 64)
		if err != nil || math.IsNaN(floating) || math.IsInf(floating, 0) {
			return errors.New("Ame host binding floats must be finite")
		}
	}
	rational, ok := parseBoundedRational(raw)
	if !ok {
		return fmt.Errorf("Ame host binding number %q is out of range", raw)
	}
	if rational.IsInt() {
		if rational.Num().CmpAbs(big.NewInt(maxSafeInteger)) > 0 {
			return errors.New("Ame host binding integers must be cross-language safe")
		}
		return nil
	}
	if !strings.ContainsAny(raw, ".eE") {
		return errors.New("Ame host binding integers must be cross-language safe")
	}
	return nil
}
