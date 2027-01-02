# Ame UI Managed Image Assets MVP 0.5

## Position in the roadmap

MVP 0.5 follows the accepted desktop editing foundation in
[MVP 0.3](mvp-0.3.md) and the reusable Python frontend in
[MVP 0.4](mvp-0.4.md). It makes images usable in real applications without
making the renderer responsible for filesystem or network access.

## Product outcome

An application can show local, remote, generated, and bundled images through
one language-neutral view-tree contract. The application owns authorization and
loading; Ame UI owns image measurement, decoding handoff, caching, scaling,
invalidation, and rendering. A slow or failed image never blocks the UI thread
or crashes the window.

## Scope and design rules

- Asset identifiers are opaque, stable strings with an explicit revision. A
  view tree never embeds a platform path, URL, file handle, or language callback.
- The host application resolves identifiers and supplies bytes through a
  versioned asset-provider boundary. Network and filesystem policy stays with
  the host.
- Decode work is scheduled away from the event/render thread. Completion is
  returned to the UI thread and invalidates only the views that reference that
  asset.
- PNG, JPEG, WebP, and SVG are in scope. SVG external references stay disabled;
  embedded data images remain subject to the same resource limits.
- Sizing supports `contain`, `cover`, and `fill`, preserves alpha, and uses
  logical dimensions with display-scale-aware raster output.
- Cache accounting is byte-based and bounded. Replacing an asset revision or
  removing its final tree reference releases its cached render resources.
- Loading, unavailable, and invalid assets have deterministic placeholder and
  error states. A malformed asset cannot terminate the host.

## Acceptance criteria

1. **Shared contract:** the next tree schema defines an opaque asset key,
   revision, logical size, and fit mode. Rust and Python builders validate and
   serialize the same shared fixture; stale-schema input is rejected.
2. **Provider boundary:** Rust applications can provide and replace asset bytes
   without giving the renderer filesystem or network access. The JSON host
   protocol can report an asset request and accept a typed response, including
   failure, without restarting the window.
3. **Non-blocking decode:** decoding and SVG rasterization run off the event
   thread, results return safely to the UI thread, and repeated requests for an
   in-flight asset share work.
4. **Rendering semantics:** PNG, JPEG, WebP, and SVG render with transparency at
   the requested logical size for contain, cover, and fill modes. Tests cover
   aspect ratio, clipping, high-DPI output dimensions, and invalid payloads.
5. **Resource lifecycle:** cache byte and entry limits are enforced; replacing a
   revision invalidates the old resource; removed tree references can be
   collected; oversized and malformed inputs fail with a recoverable result.
6. **Cross-language example:** a small image gallery uses only the Python
   frontend and shared asset protocol to load, replace, and fail an image. It
   demonstrates that asset bytes and loading decisions belong to the host app.
7. **Release evidence:** Rust and Python suites, schema fixtures, offscreen
   render snapshots, and macOS/Linux/Windows compile checks pass. Native
   high-DPI behavior is recorded separately from offscreen evidence.

## Explicitly after 0.5

Video playback, animated image timelines, GPU texture import/export, image
editing tools, automatic tinting, and a built-in network client remain later
work. The asset boundary must permit those extensions without putting their
application policy into the renderer.

## Completion ledger

| Criterion | Status | Evidence |
| --- | --- | --- |
| Shared contract | Complete | v20 adds opaque asset IDs, safe-integer revisions, logical dimensions and fit mode. Rust and Python validate shared tree fixtures; a separate protocol-v3 schema and shared valid/invalid asset-response fixture cover the host boundary. |
| Provider boundary | In progress | Rust `App::asset_store` and JSON host protocol v3 handle requested IDs/revisions, bounded MIME/base64 responses, recoverable failures, and entry release after replacement trees. Python-produced success/failure responses and the gallery tree pass the Rust host's headless validator. Native runtime request-to-render round-trip remains unobserved. |
| Non-blocking decode | In progress | Asset-backed SVG/raster decoding runs on worker threads, deduplicates identical in-flight render keys and provider requests, caps active decodes at four, and sends a keyed asset-ready event. Completion rebuilds the changed image leaf and scene ancestors; unrelated leaf scenes and hit/focus metadata are retained. A targeted sibling-cache test proves reuse. Distinct output sizes still perform separate resampling work. |
| Rendering semantics | Complete | PNG/JPEG/WebP decoders preserve the requested output dimensions at a 2× scale; SVG tests cover all fit modes. The managed-asset offscreen Vello preview renders contain/cover/fill and was visually inspected at `/tmp/ame-ui-assets-v20.png`. Invalid raster and SVG bytes return errors without unwinding the host. |
| Resource lifecycle | In progress | Asset render cache is capped at 64 MiB and 24 entries; tests cover both limits, revision replacement, final-reference removal, duplicate requests, and invalid data. JSON host storage also prunes removed keys. Additional sustained-load testing remains. |
| Cross-language example | In progress | `examples/python_asset_gallery.py` builds a Python-owned gallery with revision replacement and recoverable failure. Its v20 tree and Python-generated success/failure responses passed the Rust headless host validators; interactive native-window use is not verified. |
| Release evidence | In progress | `cargo test --all-targets` passes (70 library tests plus integration/example suites); 25 Python tests pass; `cargo check --all-targets` passes for Linux x86_64, Windows MSVC x86_64, and macOS Apple Silicon. Formatting, Python compilation, and whitespace checks pass. The asset Vello preview is rendered and inspected offscreen. Native request-to-render round-trip and sustained-load evidence remain. |
