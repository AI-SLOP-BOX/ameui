# AmeUI Zig binding

Minimal zero-dependency Zig binding over the AmeUI C ABI v2
(`include/ame_ui.h`). `ame_ui.zig` exposes the runtime and canvas handles, the
48 draw-kind constants, the fixed-size 32-byte `DrawCmd` struct, and a typed
`submitCommands` helper; `smoke.zig` round-trips bindings and canvas commands
against the native library.

## Setup

Build the native shared library first:

```sh
cargo build --lib
```

Zig 0.14.1 or newer is expected (matching CI).

## Build, test, and smoke

With `zig/build.zig`:

```sh
(cd zig && zig build test)
(cd zig && zig build smoke)
```

Or invoke the compiler directly, as CI does:

```sh
zig test zig/ame_ui.zig -lc -L target/debug -lame_ui
zig build-exe zig/smoke.zig -lc -Iinclude -L target/debug -lame_ui -rpath "$PWD/target/debug" --name ame_ui_zig_smoke
./ame_ui_zig_smoke
```

Expected output from the smoke test: `zig binding smoke OK`. The smoke binary
must be able to find `libame_ui` (`target/debug` on the loader path or
`LD_LIBRARY_PATH` / `DYLD_LIBRARY_PATH`).

Use the binding from a project by adding `ame_ui.zig` as a module and linking
`-lc -L <dir> -lame_ui` with `-Iinclude` for the C header.

## Version and stability

- Wire contract: C ABI **v2**; `ame_ui.abi_version` / `validateAbiVersion`
  check it at startup. `DrawCmd` stays 32 bytes and mirrors `AmeDrawCmd`.
- The binding follows the pre-1.0 baseline (`0.1.0`): early integration
  contract with no compatibility promise yet. See
  [`docs/stability-policy.md`](../docs/stability-policy.md).
