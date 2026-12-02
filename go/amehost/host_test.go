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
			fmt.Println(`{"type":"headless_frame","theme":"dark"}`)
		}
	}
	os.Exit(0)
}
