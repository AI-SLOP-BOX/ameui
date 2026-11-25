# Ame UI examples

Every runnable example in this directory is catalogued here, organized by
headline. Runnable `.ame` examples pass `scripts/check_examples.sh` (`amec
check` + `amec measure` at the default and 400×240 viewports); `.rs` examples
are exercised by `cargo test --examples`. A few `.ame` files are declaration
fragments meant only for `import` (for example `layout.ame`, `motion.ame`,
`breakpoints.ame`, `components.ame`, `fonts.ame`, `spacing.ame`, `strings.ame`,
`theme.ame`); they intentionally have no
`app` block and are skipped by the standalone checker.

## Benchmarks

- `studio_scale_bench.ame` — StudioBench
- `bench_canvas.rs` — Offscreen Canvas frame benchmark; it never opens a native window.
- `bench_catalog.rs` — Reproducible offscreen costs for the same `.ame` workspace screen at
- `bench_resize.rs` — Measures view-tree construction, CPU layout/scene building, and completed
- `bench_tree_rebuild.rs` — Bench: how expensive is a full tree rebuild when only an unrelated binding changes?
- `lazy_if_bench.rs` — Bench: rebuild cost in a view dominated by *hidden* If branches (REQ-379).
- `memo_bench.rs` — Bench: component-call memo hits (200 identical components, unrelated binding swap; REQ-231 increment).

## Design tokens & motion

- `ame_design_tokens.ame` — DesignTokens
- `layout.ame` — Shared proportional layout values. Grow weights divide available space;
- `layout_motion.ame` — LayoutMotionDemo
- `motion.ame` — Shared timing values for transitions. Easing controls the shape of a motion;
- `motion_effects.ame` — MotionEffects
- `motion_tokens.ame` — MotionTokensExample
- `offset_motion.ame` — OffsetMotionExample
- `proportional_layout.ame` — ProportionalLayout
- `responsive_shell.ame` — Responsive shell: a workspace layout that reacts to bound state.
- `responsive_tokens.ame` — ResponsiveTokensExample
- `scale.ame` — ScaleExample
- `spring_physics_motion.ame` — SpringPhysicsMotion
- `stagger.ame` — StaggerExample
- `theme.ame` — Shared dark visual language for the AmeUI examples. Tune these tokens once
- `spring_motion.rs` — Velocity-carrying spring motion demo (REQ-356).
- `spring_motion_frame_rate.rs` — Measures per-frame animation sampling for a spring easing of a split pane,

## Feature demos & language

- `ame_capabilities.ame` — AmeCapabilities
- `ame_conditions.ame` — Conditions
- `action_const.ame` — REQ-174 local `const` bindings in action bodies
- `local_state_two_way.ame` — REQ-181: Checkbox/Slider/Rating/TextField driven by local `state` + local `action`
- `local_state_pickers.ame` — REQ-181: FontPicker/CurveEditor/GradientPicker/DragValue/Stepper/Switch driven by local `state` + local `action`
- `local_state_two_way_controls.ame` — REQ-181: Checkbox/Switch/Rating/TextField/Slider/Tabs/Select driven by local `state` + local `action`
- `ame_direct_bindings.ame` — DirectBindings
- `ame_enum_records.ame` — EnumRecords
- `ame_expression_sugar.ame` — ExpressionSugar
- `ame_expressions.ame` — A small language-only example: arithmetic and control flow need no host code.
- `ame_nested_record_binding.ame` — NestedRecordBinding
- `badge.ame` — BadgeExample
- `component_parameters.ame` — REQ-173 component parameters: `Record` field paths and `List<Record>` `ForEach` sources
- `breadcrumb.ame` — navigation handled by the host
- `button_content.ame` — The visible contents are a custom horizontal view; the label remains the accessible name.
- `card_density.ame` — CardDensityExample
- `component_slots.ame` — ComponentSlots
- `components.ame` — Reusable visual components. Keep shared structure here so screens use the
- `divider_thickness.ame` — DividerThickness
- `drag_value.ame` — AmeDragValue
- `enum_tool.ame` — EnumTool
- `fonts.ame` — Shared app typography profile. Import this declaration inside the app source.
- `global_search.ame` — GlobalSearchExample
- `host_bound_controls.ame` — SearchPanel
- `host_bound_counter.ame` — Ame declares presentation, host-owned data, and event names.
- `hover_style.ame` — HoverStyleExample
- `layer_tree.ame` — LayerTree
- `ledger_pane.ame` — LedgerPane
- `line_height_check.ame` — LineHeightCheck
- `modifier_actions.ame` — ModifierActions
- `native_menu.ame` — NativeMenuDemo
- `nav_sidebar.ame` — NavigationSidebarExample
- `rating.ame` — RatingExample
- `saved_searches_runtime.ame` — Runtime-backed Global/saved search Phase 2 painted UI.
- `search_debounce.ame` — SearchDebounceProbe
- `spacing.ame` — Shared spacing scale. Use these tokens instead of inventing nearby values
- `stream_feed.ame` — REQ-049 residual — declarative Future/Stream display.
- `strings.ame` — Shared interface copy. Keep keys stable and add each supported locale here
- `surface.ame` — SurfaceExample
- `switch_toggle.ame` — SwitchToggle
- `tabs_keep_alive.ame` — REQ-234 — keep-alive tabs: every page stays mounted, identity is slot-stable,
- `test_modal.ame` — MotionCompositionSettings
- `translations_plural.ame` — Plural-aware translated strings. The `plural` block defines CLDR `one` /
- `cpu_canvas_upload.rs` — CPU-generated RGBA frames uploaded to a same-device Ame Canvas texture.
- `embedded_font.rs` — Embed and use an application-owned font through Ame's public Rust API.
- `gpu_canvas.rs` — Minimal example of embedding a host-rendered wgpu texture in an Ame Canvas.
- `horizontal_marker_band.rs` — Horizontal marker band with windowed ForEach.
- `json_host.rs` — Runs a versioned JSON ViewTree, or a compiled `.ame` program, over stdio.
- `native_menu.rs` — Native menu-bar wiring on macOS and Windows.
- `navigation_stack.rs` — A small desktop app demonstrating browser-like navigation history.
- `notes.rs` — A small notes editor built with Ame UI's public application and view APIs.
- `rust_ame_hybrid.rs` — A migration example: keep a Rust-owned toolbar and move only one panel to
- `rust_ame_search.rs` — A Rust host that owns search behavior while `.ame` owns its controls/layout.
- `system_tray.rs` — System-tray icon, menu, restore, and close-to-tray example.

## Files & drag-and-drop

- `drag_drop.ame` — DragDropExample
- `file_drop_zone.ame` — FileDropZoneExample
- `gesture_surface.ame` — GestureSurfaceExample
- `native_file_dialog.ame` — NativeFileDialogExample
- `overlay_dialog.ame` — OverlayDialog
- `drag_drop.rs`

## Forms & settings

- `form_field.ame` — FormFieldExample
- `form_validation.ame` — FormValidation
- `form_validation_runtime.ame` — FormValidationRuntime
- `localized_settings.ame` — LocalizedSettings
- `settings_row.ame` — SettingsRowExample
- `form_validation_runtime.rs` — Demonstrates `ame_ui::form::FormState` (including item-to-item cross-field

## History & backups

- `backdrop_blur.ame` — BackdropBlurExample
- `backup_diff_preview.ame` — BackupDiffPreview
- `backup_history.ame` — BackupHistoryExample
- `backup_history_runtime.ame` — BackupHistoryRuntime
- `backup_restore_runtime.ame` — BackupRestoreRuntime
- `undo_budget_config.ame` — REQ-247 follow-through: opt the runtime's UndoHistory into an entry cap and
- `undoable_todo.ame` — Undoable to-do list: declares `undoable bind` so the runtime tracks every
- `backup_restore_runtime.rs` — Demonstrates the restore-execution pattern against `ame_ui::backup::BackupHistory`:

## Interaction & cursors

- `ame_tooltip.ame` — TooltipExample
- `cursor_region.ame` — Cursor regions: hovering a canvas slot lets the host declare the pointer
- `custom_cursor.ame` — CustomCursorDemo
- `custom_cursor_button.ame` — CustomCursorButton
- `hit_area.ame` — HitAreaExample
- `opacity_hitbox.ame` — OpacityHitboxExample
- `pressable.ame` — PressableDemo
- `custom_cursor.rs` — REQ-049 residual (custom cursor DSL connection): the .ame window declares

## Lists, grids & tables

- `adaptive_grid_sorted_tasks.ame` — REQ-303 Grid/AdaptiveGrid side: the ForEach windowing surface composes
- `ame_keyed_catalog.ame` — AmeCatalog
- `grid_span.ame` — GridSpanExample
- `horizontal_markers.ame` — HorizontalMarkersExample
- `horizontal_markers_variable.ame` — HorizontalMarkersVariable
- `lazy_binding.ame` — Bind a host-owned collection lazily: the host pushes visible slices into
- `lazy_horizontal_virtual_list.ame` — LazyHorizontalVirtualList
- `lazy_virtual_list.ame` — LazyVirtualList
- `selectable_text.ame` — SelectableTextExample
- `table.ame` — TableExample
- `table_column_widths.ame` — TableColumnWidthsExample
- `table_fold.ame` — TableFold
- `table_horizontal_scroll.ame` — WideTableExample
- `table_lazy_binding.ame` — REQ-246/REQ-231: use the new lazy List binding for host-owned table rows.
- `table_pagination.ame` — TablePaginationExample
- `table_selection.ame` — TableSelectionExample
- `grid_span.rs`
- `large_lazy_list.rs` — Example host for lazy loading an intentionally very large virtualized list.
- `list_patch.rs` — Host-side incremental list update (REQ-232 list-diff update):

## Motion & visuals

- `animated_mesh_gradient.ame` — AnimatedMesh
- `animated_visibility.ame` — AnimatedVisibility
- `border_tracer.ame` — BorderTracerExample
- `breakpoints.ame` — Shared viewport thresholds, in logical pixels. Keep these aligned across
- `chat_scroll.ame` — ChatScroll
- `dock_magnify.ame` — DockMagnify
- `dock_space.ame` — Persistent dock workspace: tabs, split panes, detach-to-floating.
- `exit_retention_overlay.ame` — ExitRetentionOverlay
- `exit_retention.ame` — ExitRetentionDemo
- `liquid.ame` — LiquidExample
- `multi_split.ame` — MultiSplitExample
- `password_reveal.ame` — PasswordRevealExample
- `pendulum.ame` — PendulumExample
- `relative_height.ame` — RelativeHeight
- `relative_width.ame` — RelativeWidthTest
- `reveal.ame` — RevealExample
- `shimmer.ame` — ShimmerExample
- `split_pane.ame` — SplitPaneExample
- `wrap_flow.ame` — WrapFlow

## Offscreen renderers

- `render_after_effects_studio.rs` — Offscreen, non-intrusive preview of the Ame VFX workspace.
- `render_ame.rs`
- `render_asset_preview.rs` — Render revisioned host-owned SVG assets through the async Vello path offscreen.
- `render_control_center.rs` — Render control-center previews offscreen without creating or resizing a window.
- `render_image_fits.rs` — Render contain, cover, and fill examples through Vello without opening a window.
- `render_notes.rs` — Render compact, desktop, and dark Notes previews offscreen.
- `render_photoshop_studio.rs` — Offscreen, non-intrusive preview of the Photoshop-inspired Ame UI.
- `render_svg.rs`
- `render_workspace_catalog.rs` — Offscreen previews of the integrated `.ame` screen at desktop sizes.
- `headless_frame.rs` — Render a `.ame` screen to PNG through `UiTestHarness::render_frame_png` (composed UI + host canvas, no window).
- `compact_drag_value.ame` — Slider-less X/Y/Scale scrub boxes on one dense inspector row.

## Shortcuts

- `ame_row_scope_functions.ame` — RowScopeFunctions
- `codex_command_center.ame` — Material wrappers were removed because the native renderer did not apply them.
- `global_shortcuts.ame` — Global shortcuts: Primary+Z / Primary+Shift+Z trigger the runtime's
- `shortcut_editor.ame` — ShortcutEditorExample
- `codex_command_center.rs` — Ame Codex Command Center - Exact OpenAI Codex Desktop Home Interface.

## Regression repros

- `branch_virtual_list_repro.ame` — REQ-374 repro: If/else branches containing VirtualLists that read the same
- `button_cjk_width_repro.ame` — REQ-378 repro: CJK button labels must not measure wider than the paint
- `click_latency_repro.ame` — ClickLatencyRepro
- `conditional_overlay_overflow_repro.ame` — ConditionalOverlayOverflowRepro
- `drag_value_and_horizontal_scroll_overflow_repro.ame` — DragValueAndHorizontalScrollOverflowRepro
- `lazy_if_lowering.ame` — REQ-379 repro: hidden `If` branches are never lowered
- `surface_hover_static_repro.ame` — SurfaceHoverStaticRepro
- `tree_sort_filter.ame` — REQ-303/Tree `where:` (ancestors kept) + sibling `sort_by:`/`sort_order:`

## Selection & search

- `admin_bulk_selection.ame` — AdminBulkSelection
- `ame_optional_strings.ame` — OptionalStrings
- `searchable_select.ame` — SearchableSelectExample

## Studios & workspaces

- `ae_composition_settings.ame` — MotionCompositionSettings
- `ae_home_authentic.ame` — MotionHome
- `ae_preferences.ame` — MotionPreferences
- `after_effects_studio.ame` — AfterEffectsStudio
- `dock_workspace.ame` — A dock-style workspace built from SplitPane and Tabs; see req545_repro.ame for the declarative DockWorkspace DSL:
- `photo_home.ame` — PhotoStudioHome
- `photo_home_authentic.ame` — Hosts can lift the default 1240 px content cap through
- `photoshop_studio.ame` — PhotoshopStudio
- `workspace_catalog.ame` — WorkspaceCatalog
- `after_effects_studio.rs` — A particle-focused VFX editing workspace composed entirely with `.ame`.
- `control_center.rs` — A small, functional settings dashboard built only from public Ame UI APIs.
- `docking_workspace.rs` — A docking workspace demo: tabs, drag-to-dock with edge zones, resizable
- `photoshop_studio.rs` — A compact Photoshop-inspired UI exercise built in `.ame`.
- `workspace_catalog.rs` — Integrated desktop proof: `.ame` owns the screen; Rust owns catalog rules.

## Text & clipboard

- `context_menu.ame` — ContextMenuExample
- `rich_text.ame` — RichText
- `text_clip_check.ame` — TextClipCheck
- `textfield_sizing.ame` — TextFieldSizing

## Toasts & tasks

- `notification_center.ame` — NotificationCenterExample
- `task_loading_button.ame` — TaskLoadingButton
- `task_search.ame` — TaskSearch
- `task_toast.ame` — TaskToast
- `toast_actions.ame` — ToastActionsExample
- `task_loading_button.rs` — Demonstrates the REQ-258 host wiring end-to-end: a `.ame` Button whose
- `task_search.rs` — Demonstrates screen-scoped, replaceable background work feeding an `.ame` UI.
