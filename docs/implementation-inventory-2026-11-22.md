# Implementation Inventory — 2026-11-22 session

Scope: everything implemented in this session, reconstructed from the tail of
`リクエスト履歴.md` (REQ-385 stage 2/3/4 → REQ-563..576) and `git log --oneline -60`
(head `f7cda134`). This is an **inventory**, not a claim that every item is wired to a
real OS/GPU. See "Honest residual" at the end for what is *not* real.

Final Linux verification (this session, end state):
`cargo test --lib` **1617** green / `--test measurement` **109** green /
`--test codegen_cli` **18 + 1** green (split into `codegen_cli.rs` + `codegen_cli_extra.rs`
by `f7cda134` to honor the 800-line policy) / `all-targets + wasm32` **warning 0** /
800-line policy violations **0** / **CI green**.

---

## 1. Browser / WebGPU host + wasm fixes  (REQ-385 stages 2-4, REQ-437)

Representative modules:
- `src/wasm_runner.rs` — `compile_program` / `js_canvas_size` / `js_resize_canvas`
  (`wasm_bindgen` + `web-sys` + `web-time`; wasm-bindgen 0.2.129).
- `src/wasm_runner.rs` (`WebHost`) — `init_webgpu()` (backend `BrowserWebGpu`)
  and `paint_scene()` (runtime lowering + `WidgetRenderer::draw` → Vello scene record).
- `web/index.html` — host page; calls `init_webgpu()` on compile.
- `src/web_host_test.rs` — target-independent host-contract pins.
- `tools/req385_webgpu_smoke.py` — fixed real-browser reproduction steps.
- `src/lang/compile.rs`, `src/lang/ame_runtime_actions/part02.rs`,
  `src/widgets/state_types.rs`, `src/widgets.rs`, `src/wasm_time.rs` — wasm compatibility fixes.
- `src/lang/lower/widgets` + `WidgetMisc` — REQ-437 `.material_dynamic(Name, intensity:, drift:)`.

Pins:
- `host_page_references_the_wasm_exports`
- `webgpu_present_path_is_wired` (marker removed → `scene.fill` removal makes it FAIL)
- `full_widget_paint_is_wired_from_webgpu_init`
- dynamic-material pin: intensity change → >500 painted pixels change.

Real-browser evidence: headless Chromium/Playwright + wasm bindgen —
`wasm init → live adapter/device (maxTex 8192) → .ame compile (WebSmoke) →
WebHost.init_webgpu() (BrowserWebGpu, 480x240 surface)` PASS.

Wasm fixes: inline parser on wasm32 (`std::thread::scope` unsupported), `web_time::Instant`,
skip asset-decode thread spawn on wasm, cfg-gated `Mutex` import, wasm time/font fix.

---

## 2. CLI / AI diagnostics & E2E-audit fixes  (REQ-468/494/497-500/509/512/525/526/528/508/448 + audit)

Representative modules:
- `src/bin/amec/agent_cli.rs`, `agent_cli_targets.rs`, `trace.rs`, `measure.rs` —
  `amec check --format json`, `amec schema`, `amec measure --list-targets`,
  `amec check --dry-run --scenario`, `amec semantic-tree`, `amec trace`,
  `amec tree`, `amec build --minimal`.
- `src/cap_policy.rs` (paste / ForEach / SVG caps), `src/type_ahead.rs` +
  `src/widgets/focus/type_ahead.rs`, `src/thumbnail_scope.rs` — helper/policy logic.
- `semantic_export::redact_sensitive_values()`, `compile_file_with_options()` +
  `CompileOptions { sandbox_root }`, Markdown URL-scheme allowlist — security guards.
- `src/persist_store.rs` / `src/type_ahead.rs` — `PersistStore` + `MemoryPersistStore`,
  `PersistBinding<T>`, 1 s type-ahead buffer.
- CLI test binaries: `tests/req494_cli.rs`, `tests/trace_cli.rs`, `tests/req508_cli.rs`,
  `tests/codegen_cli.rs` + `tests/codegen_cli_extra.rs`.

Pins (representative):
- `req494_check_json_reports_structured_diagnostics`
- `req494_schema_describes_widgets_arguments_modifiers_theme_accessibility`
- `req494_list_targets_reports_search_and_run`
- `req494_dry_run_validates_scenario_targets`
- `amec_trace_output_file_is_valid_chrome_trace_with_layout_and_paint`,
  `amec_trace_stdout_emits_multiple_frame_events`
- `req508_minimal_manifest_carries_size_profile`,
  `req508_without_minimal_manifest_keeps_release_defaults`,
  `req508_unknown_platform_is_rejected`
- `amec_empty_source_reports_diagnostic_without_panicking`,
  `amec_check_json_reports_missing_file_as_json`,
  `amec_trace_rejects_excessive_frame_count`
- semantic-tree exporter pin (`grp08`), tree-redaction pin (leaks 0).

E2E audit fixes (headline commits):
- `5a38be87` — "E2E audit findings": empty-source diagnostic, lazy-list panic,
  wasm time/font, CLI JSON error contract (43 files; structured `missing_input` /
  `io_error` JSON diagnostics).
- `1f8e7b10` — `initialize_lazy_windows_for_headless()` so headless CLI builds
  `lazy: true` VirtualList examples.
- `3116d0b4` — `--list-targets` exposes listitem stable keys as labels.
- `c7166908` — examples README: declaration-only `.ame` fragments are not runnable.
- `f7cda134` — split codegen_cli tests to honor the 800-line policy.

---

## 3. Pure algorithm foundations  (REQ-552..576 + parallel batches)

Animation/motion: `RetargetSpring` (velocity-preserving target swap), `Transition`/`Stagger`
(Enter/Hold/Exit phase windows), `PressScale`/`PointerGlow`, `NumberRoll`/`TextStagger`,
`DragReleaseSpring` (critically damped release), `CaretMotion` (120 ms smoothstep),
`TabIndicatorMotion` (180 ms glide), `anim_foundation` (`TransitionSpec` /
`MotionPolicy` / `UnifiedMotion`), `frame_animation_bridge`,
`reduced_motion` (tween collapse), `caret_scroll` (blink + scroll anchor).

SDF/optics/color: `src/sdf.rs` (Circle/Box + union/subtract/intersect/smooth_union,
normals, AA, Transform/Clip), `src/core/oklch.rs` (`harmonize`, WCAG ≥ 4.5,
`scrollbar_opacity`), `hdr` (wide-range `HdrColor`, monotone `ToneMapper`,
`glow_accumulate`, specular), `liquid_glass` (SDF-normal refraction, chromatic
aberration, bezel/roughness), `src/alpha_mask.rs`, 8x8 Bayer dither
(`dither_rgba_gradient`), metaball field with 4-connected classification,
`src/text_style.rs` (gradient fill / stroke / shadow), squircle corners
(`smooth_rounded_rect_path`).

Layout: `src/grid_named.rs`, `src/variable_virtual.rs` (variable-height virtualization),
`src/dirty_region.rs`, `src/multi_window.rs`, `src/design_tokens.rs` (deterministic
SceneParams digest), `rtl_layout`, `fill_available` (`FillSpec`), `canvas_basis`
(coordinate spaces/anchor-preserving zoom), `fluid_reflow` (LCS clusters),
`AlignGroup` shared label width, baseline alignment + tabular-width math,
`View::ZoomLod` policy.

Input/a11y: `src/a11y_bridge.rs`, `src/caret_scroll.rs`, `src/locale_negotiation.rs`,
`src/cross_window_dnd.rs`, `src/dynamic_tray.rs`, `src/key_sequence.rs`,
`src/ime_bridge.rs` + `CompositionState`, `src/global_hotkey.rs`,
`DragTransaction` / `CrossWindowDrag` / `DragUndoManager`, bidi selection (UAX#9 L2),
`host_contract` (`Capability` / negotiate), `src/lsp_features.rs` (+ `_more`, `_tests`),
`visual_regression.rs`, `quality_gate.rs`.

Persistence: `PersistStore`/`MemoryPersistStore` + `PersistBinding<T>`,
`src/hot_reload.rs` (`transfer_preserving_state`), `src/crash_recovery.rs`,
`snapshot_policy` (128-bit digest / `diff_report` / `PerfReport`).

Security: `src/cap_policy.rs` (paste 128 KiB / 65536 chars, ForEach 10000 rows,
SVG 8192 px / 16 Mpx / 4 MiB), import path sandbox, URL-scheme allowlist
(http/https only), secret redaction in diagnostics, `secure: true` field guards,
`BudgetGuard` resource checks.

---

## 4. Renderer adapters with pixel pins  (REQ-552..562 + measurement suite)

Representative adapters (pure model → real Vello/WidgetRenderer *paint*):
- `src/widgets/render/gpu_effect_paint.rs`, `shape_effects_paint.rs`, `reflow_paint.rs`
  (REQ-552/562/554), `src/hdr_integration.rs`, `src/net_image_view.rs`,
  `src/frame_animation_bridge.rs`, `src/layout_direction_bridge.rs`,
  `src/runtime_input_bridge.rs`, `src/dsl_runtime_parity.rs`, `src/os_feature_matrix.rs`.
- Earlier wired paint paths: magnetic snap (`snap_drag_point`), concentric corners
  (`concentric_parents`), inner shadow, smooth caret/tab indicator, tooltip warmup +
  viewport flip, row-reorder indicator, breadcrumb elision.

Pixel pins (offscreen Vello readback + `SnapshotDiff`, not just model assertions):
- `req552_shader_declaration_lowers_and_paints_offscreen`,
  `req552_sdf_declaration_lowers_and_paints_offscreen`
- `req554_interpolated_reflow_paint_y_moves_monotonically`
- `req562_effects_change_painted_pixels`, `req562_declaration_lowers_into_shape_effect_options`
- `req561_frame_animation_*`, `req560_*` (DSL/runtime parity)
- `req441_corner_smoothing_changes_corner_pixels` (corner diff ≥30 px, flat interior 0)
- `req442_differently_sized_text_shares_one_baseline`, `req442_tnum_makes_111_and_888_equal_width`
- `req449_inner_shadow_changes_inside_border_luminance_gradient`
- `req432_paint` (path-morph progress/trim continuous pixels), `req527_selected_row_text_is_inset_past_the_accent_bar`
- `req519_ink_e2e` (stroke→zoom→page-switch→undo fingerprint), `req521_launcher_cycle`.

---

## 5. E2E audit findings and fixes

Findings surfaced by the audit and fixed this session (head commits `5a38be87`,
`1f8e7b10`, `3116d0b4`, `c7166908`, `f7cda134`):

| Finding | Fix | Pin |
|---|---|---|
| Empty/`.ame`-less source panicked `amec check` | structured `missing_input` / `io_error` JSON in `agent_cli.rs` | `amec_empty_source_reports_diagnostic_without_panicking`, `amec_check_json_reports_missing_file_as_json` |
| `amec measure/trace` on `lazy: true` VirtualList examples hit stale range / headless failure | `initialize_lazy_windows_for_headless()` + virtual-list filter guard | `virtual_list_filter_with_stale_range_does_not_panic` (new `tests/measurement/req_virtual_filter_panic.rs`), codegen_cli lazy-list pin |
| Excessive `--frame-count` accepted by `amec trace` | bound check | `amec_trace_rejects_excessive_frame_count` |
| wasm time/font mismatch in headless run | `src/wasm_time.rs`, font-init in `src/widgets/init.rs` | wired through lib/measurement pins |
| `--list-targets` omitted listitem stable keys | expose as labels (`agent_cli_targets.rs`) | measurement/target pin |
| Declaration-only `.ame` fragments treated as runnable | `examples/README.md` clarification | docs (no pin) |
| codegen_cli file exceeded 800-line policy | split into `codegen_cli_extra.rs` | CI policy check (0 violations) |

All audit pins were confirmed FAIL before the fix and green after; the suite feeds the
final numbers above.

---

## Honest residual — what is NOT real

These items have decision logic + pins, but **no real platform/GPU/protocol runtime**.
They are deliberately kept as foundations, not claimed as production features:

- **OS windows / tray / hotkeys** — `multi_window`, `dynamic_tray`, `window_lifecycle`,
  `global_hotkey`, `cross_window_dnd`, `deep_link` (single-instance IPC), outbound file
  drag (`FileDragBackend`) are models/mocks. No real winit windows, no OS tray, no OS
  hotkey registration, no real IPC/clipboard backend (実 OS 呼び出しなし).
- **GPU shader compilation / timestamps / partial submission** — WGSL is only
  *structurally* validated (naga `parse_str` in `req453`; no Validator, no GPU execution).
  `inspect_hud` GPU time is a proxy, not real timestamps. No partial submission, no real
  wgpu texture/feedback/GPU raster connection (offscreen Vello CPU readback is the only
  pixel proof). AdaptiveQuality tier is a policy layer, not a wired frame loop.
- **Real LSP protocol** — `src/lsp_features*.rs` implement feature *decision logic* only;
  no JSON-RPC / LSP wire protocol. `host_contract` negotiate is likewise not connected to
  a real JSON Lines handshake.
- **Real multi-OS screen reader** — `a11y_bridge`, `semantic-tree`, `--list-targets` are
  structural/JSON outputs. No platform accessibility API (AX / AT-SPI / UIA) integration
  and no real screen-reader verification on any OS.
- **Real fuzz / coverage / benchmark runs** — `tests/fuzz_smoke.rs`, `frame_bench.rs`,
  `visual/` and `quality_gate.rs` exist as smoke/gate scaffolding. No real fuzzing
  campaign, coverage instrumentation, or benchmark measurement was executed; the numbers
  quoted here are unit/measurement test counts, not coverage or perf results.

Also outstanding (from history residuals, non-exhaustive): browser full widget paint +
rAF loop unverified; `keep_alive` persist restore on real hardware; host-level
`set_binding` autosave/restore; `.ame` DSL modifiers for several wired renderer paths;
real resource-store implementations (Application Support / XDG / localStorage); and
`AssetDecodePool` cancel API for REQ-526 (row not retired).

---

# 2026-11-23 セッション追加: Raycast 風常駐ランチャー（AmeUI 実アプリ）

`examples/launcher.rs` を「作って終わり」のデモから、毎日使えるネイティブランチャーへ昇格させた。
中心は `src/launcher_*.rs` の純粋モジュール群を実配線すること。

## 実装したもの
- **ランチャー本体**: 820x640・中央配置（`WindowPlacement::Center`）・暗色 Raycast パレット。
  実インストールアプリを `/Applications` と `~/.local/share/applications` から走査し、
  空クエリでは frecency 順に実アプリを先頭表示。fuzzy 検索・カテゴリ prefix
  (`file:`/`action:`/`app:`/`clipboard:`)、インライン電卓・単位変換、
  Quick Look（人間向け説明、生メタデータなし）、選択ピルのバネ追従。
- **新規モジュール**: `launcher_filesystem`（実アプリ走査）、`launcher_frecency`
  （7 日半減期の使用履歴スコア＋JSON 永続）、`launcher_calculator`（`eval` なしの
  安全な電卓＋単位変換）、`launcher_clipboard`（機密edited 対応履歴）、
  `launcher_clipboard_host`（arboard による実 OS クリップボード、headless は fail-soft）、
  `launcher_app_icons`（NSWorkspace による実 16bit RGBA アイコン抽出＋PNG アセット化）、
  `launcher_pill_anim`（選択ピルのスプリング位置→paint オフセット）、
  `launcher_actions/preview/theme/input/model/recents`（前回セッション）。
- **エンジン配線**: macOS の OS-global Option+Space（`native_hotkey`, NSEvent global
  monitor）→ `App::on_global_hotkey`、起動時 `focus_window()`、
  キー/テキスト入力後の確実な再描画要求、`AME_DEBUG_KEYS=1` の in-band 配送トレース。
- **E2E の正直化**: Linux（X11）と macOS（AppleScript）の両スクリプトで、
  キー送信コマンドの成功ではなく「ウィンドウ内の実フレーム変化」と
  「engine へのキー到達」を検証。X11 の PID 厳密ウィンドウ特定、
  ソフトウェアレンダリングの再描画待ち、AE 小数値パースに対応。

## 検証（Linux ホスト）
- **アイコン描画の完全化**: node シーンキャッシュが `AssetImage` のプレースホルダーを再生して
  行 5〜10 がデコードを再サブミットしない問題を修正。デコードradain時に未デコードの
  asset leaf のノードキャッシュを無効化し follow-up 再描画を要求（4 並列 cap は維持）。
  10-asset 回帰テスト（修正前 4 個→修正後 10 個）、実 macOS スクショで全10行に実アイコン。
- `--lib` 1761 / `--test measurement` 190 / `--test codegen_cli` 18 green。
- `wasm32-unknown-unknown --lib` warning 0、`--all-targets` warning 0、800 行違反 0。
- macOS E2E・Linux E2E ともにクエリ／電卓／クリップボードの全ステップ PASS。

## Honest residual
- グローバルホットキーは macOS のみ（Windows/Linux の OS monitor 未実装）。
- アイコンは macOS NSWorkspace のみ（Linux `.desktop` / Windows はグリフォールバック）。
- OS クリップボードは起動時 1 回スナップショット（監視デーモンなし、headless は mock に退避）。
- `-live` 実行は `AME_LAUNCHER_LIVE=1` の opt-in（既定は dry-run、E2E は一切プロセスを起動しない）。
- ガラス / 半透明は `CardStyled` が不透明塗りのため視覚に出ていない。

---

# 2026-11-23 追加: SwiftUI 級のビジュアル（CSD + 定量ゲート）

他フレームワーク（Qt/Slint/SwiftUI/Kotlin/GTK/Flutter/Electron/Avalonia）を一切使わず、
AmeUI のみで Raycast/Spotlight 級のランチャー外観を実現したセッション。

- **実 CSD** (`src/core/window/csd_native.rs`, `WindowConfig.csd/csd_corner_radius/csd_shadow`):
  macOS でタイトルバーなし・14px 角丸・ネイティブ影・空白領域ドラッグ。
  回帰（中身が真っ黒）の真因は backing layer の `setOpaque:false` で、
  borderless ウィンドウでは `setWantsLayer:true` が必須（A/B テストで確認、13 pin）。
- **ガラス風パネル**: 2 トーン不透明レイヤー + 1px ベゼル + 選択行のアクセントバー +
  キーキャップフッタ + タイポグラフィ階層。`View::backdrop_blur` はこの host で
  ビュー全体を空白にするため意図的に不使用（回帰テストでガード）。
- **定量ビジュアルゲート** (`src/launcher_visual_gate.rs`): 余白グリッド・文字階層・
  アクセント予算・コントラストを重み付け、出荷ランチャー 1.00 / 平坦な既定 <0.6
  （17 unit + 5 measurement pin）。「SwiftUI より良い」を測定可能な主張に変換。
- 実 macOS スクショ `/tmp/csd_fixed.png`: 実アプリアイコン 10 行・Quick Look・
  キーキャップ・角丸ボーダーレス・空白領域なしを目視確認。
- Linux `--lib` 1793 / `--test measurement` 195 / `--test codegen_cli` 18 green、
  wasm warning 0、800 行違反 0、バックログ 0、example 20 tests。
- 残件: CSD/ホットキーは macOS のみ、`backdrop_blur` の 2 パス合成は host で
  空白化する engine バグ（別タスク）、`CardStyled` は不透明 `#RRGGBB` のみ。
