# Ame UI Cross-Language Runtime MVP 0.6

## Product outcome

A Python application can launch the real Ame JSON host, send a shared view tree,
answer an asset request, and have that response decoded into the live renderer
without opening a native window. This makes the versioned host boundary
executable and verifiable in CI, rather than relying on schema validation or a
mock subprocess.

This is an integration milestone after the shared-tree, Python frontend, and
managed-asset contracts. It does not claim native window behavior or replace
native high-DPI and input testing.

## Acceptance criteria

1. **Real host process:** `JsonHost` can start the built Ame JSON host in a
   headless runtime mode. The process reports protocol/tree versions and keeps
   stdout limited to valid JSON Lines records.
2. **Round-trip asset flow:** a Python-built v20 tree referencing a missing
   revision causes a typed asset request. Python responds with valid image
   bytes; the host stores them, asynchronously decodes them, records a Vello
   scene with the decoded image, and reports the asset as ready. The test uses the actual
   Rust host process, not a Python fake.
3. **Live updates:** replacing the tree prunes assets no longer referenced;
   sending a later revision requests/replaces that revision without restarting
   the process. Theme updates are applied in the same session.
4. **Recoverable failures:** malformed updates are rejected or ignored with a
   diagnostic on stderr, while later valid updates still work. Missing or
   undecodable assets produce a recoverable frame result and do not terminate
   the process.
5. **Resource and shutdown behavior:** EOF exits cleanly, the Python client
   closes/joins the process without leaking it, and headless rendering reports
   bounded completion rather than waiting forever on a failed decode.
6. **Release gate:** a real Python-to-Rust subprocess integration test, Rust
   and Python unit suites, protocol fixtures, offscreen image preview, and
   supported macOS/Linux/Windows compile checks pass. No native window is
   opened by this gate.

## Explicitly after 0.6

Native gallery screenshot/interaction review, accessibility APIs, mobile
lifecycle, `.ui` parsing, and additional language frontends remain later
milestones. The headless integration result is not evidence of native input,
window, or DPI behavior.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Real host process | Complete | `src/bin/json_host.rs` exposes the host as an executable; `--headless` emits the versioned ready record and processes JSONL updates without winit or a native window. |
| Round-trip asset flow | Complete | `tests/python_host_e2e.rs` starts the real Rust binary through the Python `JsonHost`, observes `asset_requested`, sends SVG bytes, and verifies asynchronous decode plus a Vello scene with the image ready. |
| Live updates | Complete | The end-to-end test changes theme and tree, removes an asset, sends a late response for its old revision, then loads and fails new revisions in the same process. |
| Recoverable failures | Complete | Provider failure and malformed SVG decode are exercised; an invalid JSON update is followed by a valid theme update, with the host diagnostic checked on stderr. |
| Resource and shutdown behavior | Complete | The host drops late responses to unreferenced keys and bounds decode waiting to three seconds; the Python test asserts a clean process exit under a 30-second watchdog. |
| Release gate | Complete | `cargo test --all-targets`, 25 Python tests, Python compilation, format/whitespace checks, and `cargo check --all-targets` for Linux x86_64, Windows MSVC x86_64, and macOS Apple Silicon pass. The Vello asset preview was rendered and inspected offscreen. No native window was opened. |
