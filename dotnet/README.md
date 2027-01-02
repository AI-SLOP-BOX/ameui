# AmeUI .NET binding (P/Invoke)

Dependency-free C# binding over the AmeUI C ABI v2 (`include/ame_ui.h`).
`AmeUI.cs` exposes the C ABI constants, the fixed-size 32-byte `AmeDrawCmd`
struct, and the minimal `AmeNative` P/Invoke surface; `AmeUI.csproj` builds it
as a class library for the `net8.0` target.

## Setup

Build the native shared library first:

```sh
cargo build --lib
export LD_LIBRARY_PATH="$PWD/target/debug"   # DYLD_LIBRARY_PATH on macOS; target\debug on PATH on Windows
```

## Quickstart

```csharp
using AmeUI;

if (AmeNative.ame_ui_abi_version() != 2)
    throw new InvalidOperationException("unexpected C ABI version");

var error = IntPtr.Zero;
var runtime = AmeNative.ame_runtime_new(
    "app Counter { window { title: \"DotNET\" size: 640, 480 } bind count: Int = 0; view { Text(\"Count: {count}\") } }",
    ref error);
try
{
    AmeNative.ame_runtime_set_int(runtime, "count", 42, ref error);
}
finally
{
    AmeNative.ame_runtime_free(runtime);
}
```

## Build and smoke test

Build the library project:

```sh
dotnet build dotnet/AmeUI.csproj
```

Run the smoke test (abi version, runtime binding round trip, canvas command
round trip) against the native library:

```sh
LD_LIBRARY_PATH="$PWD/target/debug" dotnet run --project dotnet/smoke/AmeUI.Smoke.csproj
```

Expected output: `dotnet binding smoke OK`. The CI `language-bindings` job runs
the same smoke project with `--configuration Release`.

## Version and stability

- Wire contract: C ABI **v2**; check `AmeNative.ame_ui_abi_version()` at
  startup. `AmeDrawCmd` must remain 32 bytes matching `include/ame_ui.h`.
- The binding follows the pre-1.0 baseline (`0.1.0`): it is an early
  integration contract with no compatibility promise yet. See
  [`docs/stability-policy.md`](../docs/stability-policy.md).
