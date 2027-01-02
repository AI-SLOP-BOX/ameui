# AmeUI Go host adapter

Dependency-free Go client (`github.com/ame-ui/ame-ui/go/amehost`) for the
AmeUI JSON Lines host protocol. It owns process and protocol plumbing only —
layout and rendering stay in the Rust runtime.

- Ready handshake validation (`protocol_version` / `tree_version`)
- `amehost.Start(command, initialTree)` / `amehost.StartProgram(command)`
- `SendTree` / `SendTheme` / `SendBinding` / `SendAsset` / `FailAsset`
- Typed `Next()` events, bounded 8 MiB records and 128-level JSON values

## Quickstart

```go
host, err := amehost.StartProgram([]string{"./json_host", "--ame", "app.ame", "--headless"})
if err != nil {
    log.Fatal(err)
}
defer host.Close()

if _, err := host.Next(); err != nil { // ready / headless_frame
    log.Fatal(err)
}
if err := host.SendBinding("query", "東京"); err != nil {
    log.Fatal(err)
}
if err := host.SendTheme("dark"); err != nil {
    log.Fatal(err)
}
if err := host.SendTheme("dark", "#E98245"); err != nil { // optional v10 brand colour
    log.Fatal(err)
}
```

## Build, test, and smoke

```sh
cargo build --example json_host
(cd go && go test ./...)
(cd go && go run ./examples/roundtrip ../target/debug/examples/json_host ../examples/host_bound_controls.ame)
```

The repo-wide `sh scripts/host_language_smoke.sh` runs the same Go tests and
round trip alongside the Java and JavaScript adapters against the real native
runtime.

## Version and stability

- Host protocol **v10**, ViewTree schema **v80**, Go `1.23+` (module
  `github.com/ame-ui/ame-ui/go`). Version constants live in
  `amehost/host.go` and are checked by `scripts/check_adapter_versions.py`.
- Early integration contract, not a compatibility promise: the binding is
  pre-1.0 (`0.1.0`) and may change between `0.y` releases. See
  [`docs/stability-policy.md`](../docs/stability-policy.md) and
  [`docs/host-adapters.md`](../docs/host-adapters.md).
