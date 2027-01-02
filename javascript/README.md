# AmeUI JavaScript host adapter

Zero-dependency Node.js client for the AmeUI JSON Lines host protocol
(`ame-host.js`, package `@ame-ui/host`). It owns process and protocol plumbing
only — layout and rendering stay in the Rust runtime.

- Ready handshake validation (`PROTOCOL_VERSION`, `TREE_VERSION`)
- `AmeHost.start(command, initialTree)` / `AmeHost.startProgram(command)`
- `sendTree` / `sendTheme` / `sendBinding` / `sendAsset` / `failAsset`
- Bounded 8 MiB records and 128-level JSON values

## Quickstart

```js
import { AmeHost } from "./ame-host.js";

const host = await AmeHost.startProgram(["./json_host", "--ame", "app.ame", "--headless"]);
try {
  await host.next();                       // ready / headless_frame
  await host.sendBinding("query", "東京");
  await host.sendTheme("dark");
  await host.sendTheme("dark", "#E98245"); // optional host protocol v10 brand colour
} finally {
  await host.close();
}
```

## Build, test, and smoke

Requires Node.js 20 or newer.

```sh
cargo build --example json_host
(cd javascript && npm test)
(cd javascript && node example.mjs ../target/debug/examples/json_host ../examples/host_bound_controls.ame)
```

The repo-wide `sh scripts/host_language_smoke.sh` runs the same tests and round
trip alongside the Go and Java adapters against the real native runtime.

## Version and stability

- Host protocol **v10**, ViewTree schema **v80**, ESM (`"type": "module"`).
  Version constants are exported from `ame-host.js` and checked by
  `scripts/check_adapter_versions.py`.
- Early integration contract, not a compatibility promise: the package is
  pre-1.0 (`0.1.0`) and may change between `0.y` releases. See
  [`docs/stability-policy.md`](../docs/stability-policy.md) and
  [`docs/host-adapters.md`](../docs/host-adapters.md).
