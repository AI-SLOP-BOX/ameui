package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"reflect"

	"github.com/ame-ui/ame-ui/go/amehost"
)

func main() {
	if len(os.Args) != 3 {
		fmt.Fprintln(os.Stderr, "usage: roundtrip JSON_HOST APP.ame")
		os.Exit(2)
	}
	host, err := amehost.StartProgram([]string{os.Args[1], "--ame", os.Args[2], "--headless"})
	if err != nil {
		fail(err)
	}
	defer func() {
		if err := host.Close(); err != nil {
			fail(err)
		}
	}()
	event, err := host.Next()
	if err != nil {
		fail(err)
	}
	fmt.Println(event["type"])
	if err := host.SendBinding("query", "東京"); err != nil {
		fail(err)
	}
	event, err = host.Next()
	if err != nil {
		fail(err)
	}
	if event["type"] != "binding_updated" || event["name"] != "query" || event["value"] != "東京" {
		fail(fmt.Errorf("typed binding update was not accepted: %v", event))
	}
	fmt.Println("typed query binding accepted")
	if _, err := host.Next(); err != nil {
		fail(err)
	}
	if err := host.SendTheme("dark"); err != nil {
		fail(err)
	}
	event, err = host.Next()
	if err != nil {
		fail(err)
	}
	if event["theme"] != "dark" {
		fail(fmt.Errorf("dark theme update was not applied: %v", event))
	}
	fmt.Println("dark theme applied by Go host")
	if err := host.SendBinding("include_archived", true); err != nil {
		fail(err)
	}
	event, err = host.Next()
	if err != nil {
		fail(err)
	}
	if event["type"] != "binding_updated" || event["name"] != "include_archived" {
		fail(fmt.Errorf("typed boolean binding update failed: %v", event))
	}
	fmt.Println("typed boolean binding accepted")
	if _, err := host.Next(); err != nil {
		fail(err)
	}
	if err := host.SendBinding("query", false); err != nil {
		fail(err)
	}
	event, err = host.Next()
	if err != nil {
		fail(err)
	}
	if event["type"] != "error" || event["binding"] != "query" {
		fail(fmt.Errorf("binding type mismatch was not rejected: %v", event))
	}
	fmt.Println("binding type mismatch rejected by Rust runtime")

	for _, name := range []string{"maybe_count", "maybe_zoom", "maybe_enabled", "maybe_label"} {
		assertBinding(host, name, nil)
	}
	assertBinding(host, "maybe_count", 42)
	// JSON encoders in JavaScript and Go emit an integral float as `1`; the
	// declaration must still make this a valid Float? update.
	assertBinding(host, "maybe_zoom", 1)
	assertBinding(host, "maybe_enabled", true)
	assertBinding(host, "maybe_label", "東京")
	fmt.Println("optional scalar null and value roundtrips accepted")
}

func assertBinding(host *amehost.Host, name string, value any) {
	if err := host.SendBinding(name, value); err != nil {
		fail(err)
	}
	event, err := host.Next()
	if err != nil {
		fail(err)
	}
	if event["type"] != "binding_updated" || event["name"] != name {
		fail(fmt.Errorf("binding update for %s was rejected: %v", name, event))
	}
	encoded, err := json.Marshal(value)
	if err != nil {
		fail(err)
	}
	var expected any
	decoder := json.NewDecoder(bytes.NewReader(encoded))
	decoder.UseNumber()
	if err := decoder.Decode(&expected); err != nil {
		fail(err)
	}
	if !reflect.DeepEqual(event["value"], expected) {
		fail(fmt.Errorf("binding %s returned %v, expected %v", name, event["value"], expected))
	}
	if frame, err := host.Next(); err != nil || frame["type"] != "headless_frame" {
		fail(fmt.Errorf("binding update for %s did not render a frame: %v, %v", name, frame, err))
	}
}

func fail(err error) { fmt.Fprintln(os.Stderr, err); os.Exit(1) }
