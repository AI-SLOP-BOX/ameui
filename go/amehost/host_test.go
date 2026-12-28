package amehost

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"strings"
	"testing"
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

func TestRejectsIncompatibleReadyHandshakes(t *testing.T) {
	cases := []struct {
		name    string
		payload string
	}{
		{"fractional_protocol", `{"type":"ready","protocol_version":10.9,"tree_version":80}`},
		{"fractional_tree", `{"type":"ready","protocol_version":10,"tree_version":80.9}`},
		{"fractional_both", `{"type":"ready","protocol_version":10.9,"tree_version":80.9}`},
		{"string_versions", `{"type":"ready","protocol_version":"10","tree_version":"80"}`},
		{"null_versions", `{"type":"ready","protocol_version":null,"tree_version":null}`},
		{"wrong_integer", `{"type":"ready","protocol_version":9,"tree_version":80}`},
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
