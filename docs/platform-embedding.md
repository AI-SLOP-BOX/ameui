# Platform Embedding

AmeUI separates `.ame` authoring and the versioned `ViewTree` contract from
the host language and platform. This page picks the right host path and points
to the detailed guide for each target.

## Choose a host path

| Path | Entry point | Guide |
| --- | --- | --- |
| Rust (in-process, incremental migration) | `ame_ui::lang::compile` + `runtime.embedded_view()` | [host-adapters.md](host-adapters.md) |
| C / C++ ABI | `include/ame_ui.h` (ABI version 2) | [host-adapters.md](host-adapters.md) |
| JSON Lines host adapters (Go, Java, JavaScript, Kotlin, Python, Swift) | adapter directories at the repo root | [host-adapters.md](host-adapters.md) |
| Other adapters (dotnet, Ruby, Zig) | `dotnet/`, `ruby/`, `zig/` | [host-adapters.md](host-adapters.md) |
| iOS | winit iOS backend + Metal, Swift host adapter | [ios.md](ios.md) |
| Android | winit Android backend, Kotlin host bridges | [android.md](android.md) |
| Web / WASM | `src/wasm_runner.rs`, `WebHost` wasm exports | [web-wasm.md](web-wasm.md) |

## Rust embedding

- Compile `.ame` with `ame_ui::lang::compile` and embed the result incrementally
  through `runtime.embedded_view()`. Keep the existing Rust `App`, window, data
  model, and `view!` content; route `AmeEvent::ActionInvoked.action_id` to
  `runtime.invoke_action(...)`. Node IDs are rebased when the mixed tree builds.
- Runnable samples: `cargo run --example rust_ame_hybrid` and
  `cargo run --example rust_ame_search`.
- Headless tests use `UiTestHarness` (see
  [desktop-interaction.md](desktop-interaction.md#headless-rust-ui-interaction)).
- Pure-slice modules that are not yet wired into the renderer live in the
  hidden `unstable` tier; see [stability-policy.md](stability-policy.md).

## C ABI and JSON Lines adapters

- `include/ame_ui.h` declares the versioned C ABI
  (`ame_ui_abi_version() == 2` currently). Smoke test on macOS/Linux:
  `sh tests/embedding/run_cpp_smoke.sh`.
- Go, Java, JavaScript, Kotlin, Python, and Swift adapters exchange versioned
  JSON Lines with the native window process. `scripts/check_adapter_versions.py`
  checks every adapter against `ViewTree::CURRENT_VERSION` (80) and
  `HOST_PROTOCOL_VERSION` (10).
- After changing either version, update the adapters and run:

```sh
python3 scripts/check_adapter_versions.py --self-test
python3 scripts/check_adapter_versions.py
```

- The wire contracts are documented in
  [schema-compatibility.md](schema-compatibility.md) and
  [host-adapters.md](host-adapters.md).

## Mobile (iOS / Android)

- [ios.md](ios.md) covers the Swift host adapter, winit iOS backend, building,
  input contract, and current platform gaps.
- [android.md](android.md) covers the Kotlin host adapter/bridges, Gradle
  setup, soft-keyboard IME overlay, and build steps.
- [mobile-adapters.md](mobile-adapters.md) is the shared reference for platform
  declarations, transaction/entitlement rules, and adapter lifecycle.
- [platform-native-backends.md](platform-native-backends.md) lists the native
  backends (battery, sensors, notifications, haptics, and friends).
- [platform-content-backends.md](platform-content-backends.md) documents file
  and content backends with manual verification steps.
- Starter scaffolds: `examples/ios_app/`, `examples/android_native_activity/`.
- Real-device checks: [mobile-smoke-tests.md](mobile-smoke-tests.md) and
  [manual-qa-checklist.md](manual-qa-checklist.md).

## Web / WASM

- [web-wasm.md](web-wasm.md) covers building the wasm package, the `WebHost`
  DOM event mapping, the `amec new NAME --web` starter, browser requirements
  (WebGPU, secure context), verification, and deployment notes.

## Shared platform services

- Assets and embedded fonts: [assets.md](assets.md) and
  [navigation-and-fonts.md](navigation-and-fonts.md).
- Network image loading with a bounded transport: [network-images.md](network-images.md).
- Desktop pointer/keyboard/window model: [desktop-interaction.md](desktop-interaction.md).

## Contract stability

The `ViewTree` schema, host protocol, and C ABI are separately versioned. What
is stable in v1, what is explicitly unstable, and how versions are bumped is
recorded in [stability-policy.md](stability-policy.md) and enforced by
`scripts/check_adapter_versions.py` plus the schema snapshot tests.
