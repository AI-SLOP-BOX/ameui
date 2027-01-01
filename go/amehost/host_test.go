package amehost

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"runtime"
	"strings"
	"testing"
	"time"
)

func TestClientRoundTrip(t *testing.T) {
	initial := json.RawMessage(fmt.Sprintf(`{"version":%d,"root":{"id":0,"identity":{"segments":[]},"kind":{"type":"text","value":"Go host"},"children":[]}}`, TreeVersion))
	old := os.Getenv("AME_HOST_HELPER")
	_ = os.Setenv("AME_HOST_HELPER", "1")
	defer os.Setenv("AME_HOST_HELPER", old)
	host, err := Start([]string{os.Args[0], "-test.run=TestHostHelperProcess"}, initial)
	if err != nil {
		t.Fatal(err)
	}
	defer host.Close()
	frame, err := host.Next()
	if err != nil || frame["type"] != "headless_frame" {
		t.Fatalf("initial frame = %v, %v", frame, err)
	}
	if err := host.SendTheme("dark"); err != nil {
		t.Fatal(err)
	}
	dark, err := host.Next()
	if err != nil || dark["theme"] != "dark" {
		t.Fatalf("theme roundtrip = %v, %v", dark, err)
	}
	// Host protocol v10: an optional accent reaches the runtime verbatim.
	if err := host.SendTheme("dark", "#E98245"); err != nil {
		t.Fatal(err)
	}
	accented, err := host.Next()
	if err != nil || accented["theme"] != "dark" || accented["accent"] != "#E98245" {
		t.Fatalf("accented theme roundtrip = %v, %v", accented, err)
	}
	if err := host.SendTheme("dark", "#ABC"); err == nil {
		t.Fatal("invalid accent must be rejected")
	}
}

func TestProgramBindingRoundTrip(t *testing.T) {
	old := os.Getenv("AME_HOST_HELPER")
	_ = os.Setenv("AME_HOST_HELPER", "1")
	defer os.Setenv("AME_HOST_HELPER", old)
	command := []string{os.Args[0], "-test.run=TestHostHelperProcess", "--", "--program"}
	host, err := StartProgram(command)
	if err != nil {
		t.Fatal(err)
	}
	defer host.Close()
	if _, err := host.Next(); err != nil { // initial frame
		t.Fatal(err)
	}
	if err := host.SendBinding("query", "東京"); err != nil {
		t.Fatal(err)
	}
	updated, err := host.Next()
	if err != nil || updated["type"] != "binding_updated" || updated["value"] != "東京" {
		t.Fatalf("binding acknowledgement = %v, %v", updated, err)
	}
	if _, err := host.Next(); err != nil { // rendered frame after the update
		t.Fatal(err)
	}
}

func TestHostHelperProcess(t *testing.T) {
	if os.Getenv("AME_HOST_HELPER") != "1" {
		return
	}
	programMode := false
	for _, arg := range os.Args {
		if arg == "--program" {
			programMode = true
		}
	}
	input := bufio.NewScanner(os.Stdin)
	if !programMode && !input.Scan() {
		os.Exit(3)
	}
	fmt.Printf("{\"type\":\"ready\",\"protocol_version\":%d,\"tree_version\":%d}\n", ProtocolVersion, TreeVersion)
	fmt.Println(`{"type":"headless_frame","theme":"light"}`)
	for input.Scan() {
		if programMode && strings.Contains(input.Text(), `"type":"set_binding"`) {
			fmt.Println(`{"type":"binding_updated","name":"query","value":"東京"}`)
			fmt.Println(`{"type":"headless_frame","theme":"light"}`)
		} else if strings.Contains(input.Text(), `"type":"set_theme"`) && strings.Contains(input.Text(), `"theme":"dark"`) {
			var record map[string]string
			if json.Unmarshal([]byte(input.Text()), &record) != nil {
				continue
			}
			fmt.Printf("{\"type\":\"headless_frame\",\"theme\":\"dark\",\"accent\":%q}\n", record["accent"])
		}
	}
	os.Exit(0)
}

func TestAcceptsPrecisionPreservingNumericHandshakes(t *testing.T) {
	payload := `{"type":"ready","protocol_version":10.0,"tree_version":8e1}`
	cmd := []string{"/bin/sh", "-c", fmt.Sprintf("printf '%%s\\n' %q; cat >/dev/null", payload)}
	host, err := StartProgram(cmd)
	if err != nil {
		t.Fatalf("numeric handshake %s rejected: %v", payload, err)
	}
	if err := host.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestDecodeEventPreservesNumberPrecision(t *testing.T) {
	event, err := decodeEvent([]byte(`{"type":"probe","integer":9007199254740993,"decimal":0.1}`))
	if err != nil {
		t.Fatal(err)
	}
	integer, ok := event["integer"].(json.Number)
	if !ok || string(integer) != "9007199254740993" {
		t.Fatalf("large integer lost precision: %T %v", event["integer"], event["integer"])
	}
	decimal, ok := event["decimal"].(json.Number)
	if !ok || string(decimal) != "0.1" {
		t.Fatalf("decimal was not preserved: %T %v", event["decimal"], event["decimal"])
	}
}

func TestValidateValueNumberSemantics(t *testing.T) {
	cases := []struct {
		name    string
		value   json.Number
		wantErr bool
	}{
		{"safe_integer", json.Number("9007199254740991"), false},
		{"unsafe_integer", json.Number("9007199254740992"), true},
		{"unsafe_exponent_integer", json.Number("9.007199254740992e15"), true},
		{"unsafe_decimal_integer", json.Number("9007199254740992.0"), true},
		{"fraction", json.Number("0.1"), false},
		{"infinite", json.Number("1e309"), true},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			err := validateValue(tc.value)
			if (err != nil) != tc.wantErr {
				t.Fatalf("validateValue(%s) error = %v, wantErr %v", tc.value, err, tc.wantErr)
			}
		})
	}
}

func TestNumberAndBindingNameBounds(t *testing.T) {
	for _, raw := range []string{"1e999999999", "1e-999999999", strings.Repeat("9", maxNumberBytes+1)} {
		if err := validateValue(json.Number(raw)); err == nil {
			t.Fatalf("validateValue(%q) accepted an out-of-range number", raw)
		}
	}
	for _, raw := range []string{"1e999999999", "1e-999999999"} {
		if _, ok := exactInteger(json.Number(raw)); ok {
			t.Fatalf("exactInteger(%q) accepted an out-of-range number", raw)
		}
	}
	if got, ok := exactInteger(json.Number("1e2")); !ok || got != 100 {
		t.Fatalf("exactInteger(1e2) = %d, %v", got, ok)
	}
	if !validBindingName(strings.Repeat("a", maxBindingName)) {
		t.Fatal("128-character binding name must be valid")
	}
	if validBindingName(strings.Repeat("a", maxBindingName+1)) {
		t.Fatal("129-character binding name must be rejected")
	}
}

func TestJSONStructureLimits(t *testing.T) {
	deep := strings.Repeat("[", maxJSONDepth+1) + "0" + strings.Repeat("]", maxJSONDepth+1)
	if _, err := decodeEvent([]byte(`{"type":"probe","value":` + deep + `}`)); err == nil || !strings.Contains(err.Error(), "nested deeper") {
		t.Fatalf("deep event error = %v", err)
	}
	var nested any = 0
	for range maxJSONDepth + 1 {
		nested = []any{nested}
	}
	if err := validateValue(nested); err == nil || !strings.Contains(err.Error(), "nested deeper") {
		t.Fatalf("deep binding value error = %v", err)
	}
	longKey := strings.Repeat("k", maxJSONKeyRunes+1)
	if _, err := decodeEvent([]byte(`{"type":"probe","` + longKey + `":1}`)); err == nil || !strings.Contains(err.Error(), "object key exceeds") {
		t.Fatalf("long key error = %v", err)
	}
	var keys bytes.Buffer
	keys.WriteString(`{"type":"probe"`)
	for i := 0; i <= maxJSONKeys; i++ {
		fmt.Fprintf(&keys, `,"k%d":%d`, i, i)
	}
	keys.WriteString("}")
	if _, err := decodeEvent(keys.Bytes()); err == nil || !strings.Contains(err.Error(), "exceeds 65536 keys") {
		t.Fatalf("too many keys error = %v", err)
	}
	if err := validateValue(map[string]any{longKey: json.Number("1")}); err == nil || !strings.Contains(err.Error(), "object key exceeds") {
		t.Fatalf("long binding key error = %v", err)
	}
}

func TestRecordSizeLimits(t *testing.T) {
	oversized := append(bytes.Repeat([]byte(" "), maxRecordBytes+1), '\n')
	host := &Host{stdout: bufio.NewReaderSize(bytes.NewReader(oversized), 64*1024)}
	if _, err := host.readLine(); err == nil || !strings.Contains(err.Error(), "exceeded") {
		t.Fatalf("oversized input error = %v", err)
	}
	exact := append(bytes.Repeat([]byte(" "), maxRecordBytes), '\n')
	host = &Host{stdout: bufio.NewReaderSize(bytes.NewReader(exact), 64*1024)}
	line, err := host.readLine()
	if err != nil || len(line) != maxRecordBytes {
		t.Fatalf("exact-size input = %d bytes, %v", len(line), err)
	}
	stdin := &bufferWriteCloser{}
	host = &Host{stdin: stdin}
	tooLarge := append([]byte(`["`), bytes.Repeat([]byte("a"), maxRecordBytes)...)
	tooLarge = append(tooLarge, []byte(`"]`)...)
	if err := host.write(tooLarge); err == nil || !strings.Contains(err.Error(), "exceeded") {
		t.Fatalf("oversized output error = %v", err)
	}
	if stdin.Len() != 0 {
		t.Fatalf("oversized output wrote %d bytes", stdin.Len())
	}
}

type bufferWriteCloser struct{ bytes.Buffer }

func (*bufferWriteCloser) Close() error { return nil }

func TestClosePropagatesExitStatusAndIsIdempotent(t *testing.T) {
	payload := fmt.Sprintf(`{"type":"ready","protocol_version":%d,"tree_version":%d}`, ProtocolVersion, TreeVersion)
	cmd := []string{"/bin/sh", "-c", fmt.Sprintf("printf '%%s\\n' %q; exit 7", payload)}
	host, err := StartProgram(cmd)
	if err != nil {
		t.Fatal(err)
	}
	firstErr := host.Close()
	if firstErr == nil || !strings.Contains(firstErr.Error(), "exited with an error") {
		t.Fatalf("Close error = %v", firstErr)
	}
	secondErr := host.Close()
	if secondErr == nil || secondErr.Error() != firstErr.Error() {
		t.Fatalf("second Close error = %v, want %v", secondErr, firstErr)
	}
}

func TestNextConcurrentWithClose(t *testing.T) {
	old := os.Getenv("AME_HOST_HELPER")
	_ = os.Setenv("AME_HOST_HELPER", "1")
	defer os.Setenv("AME_HOST_HELPER", old)
	host, err := StartProgram([]string{os.Args[0], "-test.run=TestHostHelperProcess", "--", "--program"})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := host.Next(); err != nil {
		t.Fatal(err)
	}
	nextDone := make(chan error, 1)
	go func() {
		_, err := host.Next()
		nextDone <- err
	}()
	time.Sleep(20 * time.Millisecond)
	if err := host.Close(); err != nil {
		t.Fatal(err)
	}
	select {
	case err := <-nextDone:
		if err == nil {
			t.Fatal("Next after close returned nil error")
		}
	case <-time.After(time.Second):
		t.Fatal("Next did not return after Close")
	}
}

func TestLaunchFailuresDoNotLeakPipes(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("descriptor counting requires /proc")
	}
	countFDs := func() int {
		entries, err := os.ReadDir("/proc/self/fd")
		if err != nil {
			t.Skipf("cannot read /proc/self/fd: %v", err)
		}
		return len(entries)
	}
	// Warm up runtime file descriptors before taking the baseline.
	_, _ = StartProgram([]string{"/definitely/not/an/ame-host"})
	before := countFDs()
	for range 64 {
		if _, err := StartProgram([]string{"/definitely/not/an/ame-host"}); err == nil {
			t.Fatal("expected launch to fail")
		}
	}
	after := countFDs()
	if after > before+1 {
		t.Fatalf("descriptor count grew from %d to %d", before, after)
	}
}

func TestRejectsIncompatibleReadyHandshakes(t *testing.T) {
	cases := []struct {
		name    string
		payload string
	}{
		{"fractional_protocol", `{"type":"ready","protocol_version":10.9,"tree_version":80}`},
		{"fractional_tree", `{"type":"ready","protocol_version":10,"tree_version":80.9}`},
		{"fractional_both", `{"type":"ready","protocol_version":10.9,"tree_version":80.9}`},
		{"fractional_protocol_precision", `{"type":"ready","protocol_version":10.0000000000000001,"tree_version":80}`},
		{"string_versions", `{"type":"ready","protocol_version":"10","tree_version":"80"}`},
		{"null_versions", `{"type":"ready","protocol_version":null,"tree_version":null}`},
		{"wrong_integer", fmt.Sprintf(`{"type":"ready","protocol_version":%d,"tree_version":%d}`, ProtocolVersion-1, TreeVersion)},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			cmd := []string{"/bin/sh", "-c", fmt.Sprintf("printf '%%s\\n' %q; cat >/dev/null", tc.payload)}
			h, err := StartProgram(cmd)
			if h != nil {
				defer h.Close()
			}
			if err == nil {
				t.Fatalf("expected handshake %s to be rejected", tc.payload)
			}
		})
	}
}
