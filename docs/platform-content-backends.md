# Platform content and file backends

This page documents the native adapters behind issues #2297–#2304 and how to
verify them by hand when the surrounding OS UI cannot be automated in CI.

| Capability | Module | Default desktop path |
|---|---|---|
| Outbound file drag | `src/platform/file_drag.rs` | Windows: PowerShell `DoDragDrop`. macOS/Linux: host-window bridge required (explicit error). |
| Share sheet | `src/platform/share_sheet.rs` | macOS: `NSSharingService` through JXA. Other hosts: host adapter / no-op. |
| Media picker | `src/platform/media_picker.rs` | macOS `choose file`, Windows `OpenFileDialog`, Linux `zenity`/`kdialog`. |
| PDF render / info | `src/platform/pdf_render.rs` | Poppler `pdfinfo` + `pdftoppm` on macOS/Linux. Limits enforced. |
| Spellcheck | `src/platform/spellcheck.rs` | OS dictionary (`/usr/share/dict/words`) + dictionary-backed fallback. |
| Recent documents | `src/platform/recent_docs.rs` | macOS `NSDocumentController`, Windows Recent shortcuts, Linux XBEL. |
| App shortcuts | `src/platform/app_shortcuts.rs` | Linux `.desktop` actions, iOS `UIApplication.shortcutItems`. |
| Taskbar progress | `src/platform/taskbar_progress.rs` | macOS Dock tile label, Linux Unity LauncherEntry D-Bus, Windows `ITaskbarList3`. |
| Taskbar overlay | `src/platform/taskbar_overlay.rs` | Validated RGBA state + per-window cleanup; Windows `SetOverlayIcon` script builder. |
| App badge | `src/platform/app_badge.rs` | macOS `NSDockTile.badgeLabel`; shutdown clears it. |
| Dock visibility | `src/platform/dock_visibility.rs` | macOS `NSApplication.setActivationPolicy`; shutdown restores Regular. |

## Manual verification

### Outbound file drag (#2297)

1. On Windows, call `start_file_drag(&[path])` from the main thread with an
   existing file and drag onto Desktop; confirm the copy completes and that
   `finish_file_drag_with(FileDragOutcome::Completed, backend)` is invoked.
2. Repeat and press `Esc` mid-drag; confirm the cancellation path is reported.
3. On macOS/Linux, call `start_file_drag` with a real path: the default backend
   returns an explicit host-window bridge error; provide a custom
   `FileDragBackend` backed by your `NSView`/`wl_data_source` session and verify
   the URI list produced by `file_drag_uri_list` matches `text/uri-list`.

### Share sheet and media picker (#2298, #2299)

1. Call `share(&SharePayload::text_only("hello"))` on macOS and confirm a
   sharing service panel appears; `Esc` cancels.
2. Call `pick_media(&MediaPickerRequest::photos(true))` and select multiple
   files; selecting Cancel returns `Ok(vec![])` (no error).
3. Deny Photos access on macOS or the file picker permission on a sandboxed
   host and confirm a `permission denied` error is returned.

### PDF render (#2300)

Install Poppler (`brew install poppler` or `apt install poppler-utils`), then
open a multi-page PDF with `NativePdfRenderBackend::open_file`; verify
`page_count`, `page_size`, and that `render_page` returns a valid RGBA8 buffer.
Corrupt files or files exceeding `PdfRenderLimits` return an error.

### Spellcheck, recent docs, shortcuts, taskbar and badges (#2301–#2304)

1. Focus an editable text field and type a misspelled English word; a red
   underline appears from `check_spelling_cached`. Suggestions are exposed
   through `context_menu_suggestion_actions`.
2. Call `add_recent_document_native(path)` then `list_recent_documents_native`;
   on Linux inspect `~/.local/share/recently-used.xbel`, on macOS inspect the
   Dock menu or `NSDocumentController.recentDocumentURLs`.
3. On Linux, call `set_app_shortcuts` and inspect the generated `.desktop`
   `Actions=` entries; launch the shortcut and relay the id through
   `handle_shortcut_launch`.
4. Call `set_taskbar_progress_native(Normal, 0.5)` and confirm the Dock/taskbar
   indicator; call `shutdown_taskbar_progress`, `shutdown_app_badge`,
   `shutdown_taskbar_overlays`, and `shutdown_dock_visibility` and confirm all
   visual state clears.
