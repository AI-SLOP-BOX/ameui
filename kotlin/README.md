# Ame host SDK for Kotlin

A single-file, dependency-free JSON Lines client for the native Ame runtime.
Mirror the Java adapter (`java/ui/ame/AmeHost.java`) when reading at a
glance: the same host protocol, the same shared ViewTree version,
the same handshake, the same binding/asset validation policy.

```kotlin
import ui.ame.AmeHost

val host = AmeHost.startProgram(listOf("./json_host", "--ame", "app.ame", "--headless"))
try {
    host.next()                     // {"type":"headless_frame",...}
    host.sendBinding("query", "\"東京\"")
    host.sendTheme("dark")
} finally {
    host.close()
}
```

Compile it into any Kotlin project, Android app, or server process:

```sh
kotlinc kotlin/ui/ame/AmeHost.kt -include-runtime -d ame-host.jar
```

## Contract

- `start(command, initialTree)` / `startProgram(command)`: launch the host,
  validate the ready handshake (protocol and tree versions), and hand back a
  ready-to-use client. stdout remains protocol-only; diagnostics inherit
  stderr on purpose.
- `sendTree(json)`: sends one complete tree replacement; version must match
  `AmeHost.TREE_VERSION` (currently 80).
  Send exactly one `sendTree` per launch before reading events (mirrors the
  Go/Java adapters).
- `sendTheme(theme, accent = null)`: `light` or `dark`, with an optional
  host protocol v10 `#RRGGBB` brand colour. A null accent keeps the v9 wire
  shape and the runtime theme palette.
- `sendBinding(name, jsonValue)`: Ame identifier rules, finite floats,
  cross-language-safe integers, recursion limit 128 — same rules as the Java
  and Go adapters.
- `sendAsset` / `failAsset`: 1–4 MiB, MIME allowlist `image/png`,
  `image/jpeg`, `image/webp`, `image/svg+xml` (UTF-8 checked); revision must
  be ≤ 2^53−1. Error messages truncate at 1024 code points.
- `next()` returns one validated JSON object event as a String; the raw line
  is retained verbatim for the host's typed API.
- `close()` flushes stdin closed, waits 2 seconds, then force-kills. A
  non-zero exit code is an IOException.

Host frames are validated for syntax on the way in; full typed schema
validation lives in the Rust runtime (see `src/lang/ffi.rs` and
`docs/architecture.md`).

## Status

Early integration contract, not a compatibility promise. The Swift adapter
lives in `swift/`; the C++ example is listed in the top-level README.
