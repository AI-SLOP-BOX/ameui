# Changelog

All notable changes to AmeUI are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the crate follows
[Semantic Versioning](https://semver.org/) as described in the
[stability policy](docs/stability-policy.md).

## [Unreleased]

### Added

- Single v1 documentation entry point: [docs/README.md](docs/README.md) now
  routes every guide through eight canonical topics (Quickstart, Architecture,
  Widget Catalog, Layout & Motion, Canvas & Gestures, Testing with `amec`,
  Platform Embedding, Migration & Stability Policy).
- New guides: [docs/widget-catalog.md](docs/widget-catalog.md),
  [docs/canvas-and-gestures.md](docs/canvas-and-gestures.md),
  [docs/platform-embedding.md](docs/platform-embedding.md), and
  [docs/stability-policy.md](docs/stability-policy.md).
- `tests/docs_entry_point.rs` guards the entry point: every top-level guide is
  linked, relative links resolve, the widget catalog covers
  `RESERVED_WIDGET_NAMES`, and the changelog keeps an Unreleased section.

### Changed

- Pure window/display policy contracts (`aspect_ratio`, `cursor_visibility`,
  `window_buttons`, `resize_increments`, `titlebar_action`, `window_shadow`,
  `font_scale`, `text_aa`, `refresh_rate`, `hdr_output`, `wide_gamut`,
  `window_backdrop`, `window_tabbing`, `window_placement`,
  `window_ownership`, `skip_taskbar`) moved into the new
  `crates/ameui-platform-contracts` workspace crate. `ame_ui::platform`
  re-exports them unchanged.
- `docs/web.md` content merged into [docs/web-wasm.md](docs/web-wasm.md);
  the duplicate page was removed.
- Historical `docs/mvp-0.1.md`–`docs/mvp-0.8.md` snapshots moved under
  `docs/history/`.

### Documentation

- Added this changelog and the v1 stability policy.

## [0.1.0] - in development

Pre-1.0 baseline. The crate version is `0.1.0` and no stable 1.0.0 artifact has
been published; see [docs/stability-policy.md](docs/stability-policy.md).

### Added

- `.ame` GUI language compiler/runtime (`amec`: check, tree, measure, record,
  frames, snapshot, dev, preview, run, bundle, lsp) with a shared versioned
  `ViewTree` (schema v80) and JSON Lines host protocol (v10).
- Native desktop runtime (winit + wgpu + Vello + Taffy + Parley) with
  AccessKit accessibility, IME, clipboard, tray, and native menus.
- Incremental Rust embedding (`runtime.embedded_view()`), versioned C ABI
  (v2), and host adapters for Go, Java, JavaScript, Kotlin, Python, Swift,
  dotnet, Ruby, and Zig.
- Mobile hosts (iOS, Android) and a browser/WASM host.
- Dedicated workspace crates: `ameui-color`, `ameui-locale`, `ameui-motion`,
  `ameui-resident`.
