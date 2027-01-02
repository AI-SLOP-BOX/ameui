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

- The seven standalone interaction state-machine modules (`drag_machine`,
  `exit_retention_machine`, `hover_machine`, `ime_composition_machine`,
  `interaction_fsm`, `press_machine`, `selection_machine`) moved from `src/`
  root into `src/machines/`. `src/lib.rs` re-exports them unchanged, so
  `ame_ui`'s public API is identical.
- The `amec` CLI/bundler/measurement binary (`src/bin/amec.rs` + `src/bin/amec/`
  and its pure `build_profile` resolver) moved into the new workspace crate
  `crates/amec` (`amec` package, depending on `ame-ui`). Build/run it with
  `cargo build -p amec --bin amec` / `cargo run -p amec -- <command>`; CLI
  integration tests now live in `crates/amec/tests/`. The binary name, flags,
  and output are unchanged.
- GPU effect/overlay modules moved from `src/core/` to `src/render/`
  (`alpha_mask_gpu`, `shader_effect_gpu`, `text_decoration_gpu`,
  `gpu_timer`, `hdr_overlay`), with `src/core/` re-exporting them so
  existing `ame_ui::core::*` module paths remain compatible. Stray
  `sdf_tests.rs` and `atomic_file*_tests.rs` moved into module-local
  test subdirectories.
- Pure window/display policy contracts (`aspect_ratio`, `cursor_visibility`,
  `window_buttons`, `resize_increments`, `titlebar_action`, `window_shadow`,
  `font_scale`, `text_aa`, `refresh_rate`, `hdr_output`, `wide_gamut`,
  `window_backdrop`, `window_tabbing`, `window_placement`,
  `window_ownership`, `skip_taskbar`) moved into the new
  `crates/ameui-platform-contracts` workspace crate. `ame_ui::platform`
  re-exports them unchanged.
- Second `ameui-platform-contracts` slice: pure backend policy/state modules
  with no `crate::` dependencies moved out of `src/platform/` (`system_proxy`,
  `gpu_recovery`, `gamepad_nav`, `native_surface`, `display_events`,
  `increased_contrast`, `frame_rate_hint`, `document_proxy`, `keyboard_layout`,
  `font_fallback`, `opentype_config`, `carousel_snap`, `memory_warning`,
  `os_dirs`, `app_menu`, `dock_menu`, `wifi`, `usb_serial`, `geofence`,
  `thermal_state`, `device_plugin`, `vpn`, `webauthn`, `sso_auth`, `lock_keys`,
  `wallet_pay`, `wallet_pass`, `nfc`, `health_data`, `ar`,
  `tracking_transparency`, `pull_to_refresh`, `predictive_back`,
  `car_platform`, `home_widget`, `splash_screen`, `live_activity`, `webrtc`,
  `text_recognition`, `voip`, `screen_recording`, `video_player`,
  `image_cropper`). `ame_ui::platform` re-exports every module (path and glob)
  unchanged, and the moved unit tests now run under
  `cargo test -p ameui-platform-contracts`.
- `src/widgets/` flat modules grouped into domain subdirectories (`a11y/`,
  `animation/`, `draw/`, `interaction/`, `overlays/`, `timeline/`, `text/`,
  `inspector/`, `state/`, `media/`) and the eight standalone `*_tests.rs`
  files moved into each module's local `tests/` directory. Module paths and
  public re-exports from `src/widgets.rs` are unchanged.
- `src/app/` grouped by responsibility: `canvas*.rs` now live under
  `src/app/canvas/` (`mod.rs`, `cursor.rs`, `dispatch.rs`, `events.rs`,
  `gpu.rs`, `text.rs`, `vector_text.rs`) and `window_manager*.rs` under
  `src/app/window_manager/` (`mod.rs`, `commands.rs`, `platform.rs`).
  `src/app.rs` re-exports are unchanged.
- `src/web/wasm_runner*` grouped under `src/web/wasm_runner/` (`mod.rs`,
  `web.rs`, `gpu.rs`); `ame_ui::wasm_runner` and `ame_ui::web::wasm_runner`
  keep their paths.
- Documented the ownership boundary between `src/window/` (host-facing
  in-process window/desktop state) and `src/platform/` (OS-specific contracts
  and bridges slated for the `ameui-platform` split, #3288) for `clipboard`,
  `haptics`, `notification`, and `system_appearance`.
- `src/view/` family files grouped into subdirectories: `kind_a11y.rs`,
  `kind_types.rs`, and `kind_view.rs` moved under `kind/`;
  `validate_details.rs` and `validate_details_tail.rs` under `validate/`;
  `builder_motion.rs` and `builder_tail.rs` under the existing `builder/`
  directory; and `macros_children.rs` under `macros/`. The standalone
  `widgets_tests.rs` moved into `tests/`. Module paths and re-exports from
  `src/view.rs` are unchanged.
- `docs/web.md` content merged into [docs/web-wasm.md](docs/web-wasm.md);
  the duplicate page was removed.
- Historical `docs/mvp-0.1.md`–`docs/mvp-0.8.md` snapshots moved under
  `docs/history/`.
- Split oversized `crates/amec/src/amec/` modules to restore the file-size
  ratchet headroom: `new_cmd.rs` now delegates the Android, iOS, and web
  scaffolds to `new_cmd/{android,ios,web}.rs`, `measure.rs` moves `run_inner`
  into `measure/run_inner.rs`, and the inline test modules moved to
  `new_cmd/tests.rs`, `usage_and_tests/{main_thread_tests,drag_cli_tests}.rs`,
  and `bundle_plan/tests.rs` (#3360).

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
- Dedicated workspace crates: `amec`, `ameui-color`, `ameui-locale`,
  `ameui-motion`, `ameui-platform-contracts`, `ameui-resident`.
