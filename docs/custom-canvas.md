# Custom Canvas and External GPU Content

## Goal

Let an Ame screen reserve a normal layout rectangle for host-owned interactive
content such as a VFX viewport, video surface, map, or graph editor. The `.ame`
file describes where the region belongs. The host keeps ownership of its
renderer, GPU resources, domain state, and specialized pointer behavior.

This is a general-purpose escape hatch. Ame must not grow Kagari-only timeline,
particle, or keyframe widgets as part of this feature.

## Ownership boundary

- The shared view tree contains a stable canvas slot identifier and ordinary
  layout/accessibility metadata. It never contains a `wgpu::Texture`, texture
  view, device pointer, callback, or other process-local handle.
- Rust hosts receive a `CanvasContext` with the window's wgpu device, queue, and
  Vello texture registry. They can register a same-device `Rgba8Unorm` texture
  with `COPY_SRC`, draw its returned image handle in the slot's Vello scene, and
  replace or unregister it. The image handle is tied to that Vello renderer.
  Vello copies it GPU-to-GPU into its image atlas; this avoids CPU readback but
  is not zero-copy. Other hosts can use a
  host-specific bridge without changing the `.ame` source contract.

```rust,ignore
// `rendered_texture` was produced on context.device() and has COPY_SRC usage.
if let Ok(image) = context.register_texture(rendered_texture) {
    context.draw_texture(scene, &image, bounds); // Ame applies the Canvas clip.
}
```

`examples/cpu_canvas_upload.rs` is a runnable proof of the CPU fallback: it
generates RGBA pixels, uploads them through the CanvasContext queue, and scrubs
a playhead by mapping slot-relative pointer x to a normalized fraction. It
reuses returned GPU textures instead of allocating one for each pointer event.
This is a bring-up path, not a 60 FPS video target; CPU generation and upload
costs scale with pixel count.

For changing content, render into a replacement texture and call
`context.replace_texture(&image, next_texture)`. It returns the previous texture
so the host can reuse it as the next frame's target. The registered dimensions
must remain fixed; unregister and register a new image to resize.
- Ame owns the slot's logical bounds, clipping, stacking position, and scale
  reporting. It routes normalized pointer events to the topmost canvas slot and
  preserves app-level capture after a consumed pointer-down. Hosts can observe
  resize events through the normal app event callback.
- The host owns the GPU resource lifecycle and decides what a canvas action
  means. Removing a slot does not automatically unregister its texture yet;
  the host should call `CanvasContext::unregister_texture` when it no longer
  needs the handle.

## Required composition model

Canvas output must be composited at the canvas node's position in the UI tree,
with following UI siblings and overlay layers remaining above it. A final
full-window blit on top of the finished Ame scene is insufficient: it hides
menus, tooltips, inspector controls, and any later siblings. Composition must
respect the effective clip rectangle and physical scale factor used by normal
widgets.

Textures must be created on the CanvasContext's window device. Vello registers
the texture as an image and copies it into its image atlas on frames that use
it; the host never receives or owns the window surface or presentation
lifecycle. Runtime device-identity checks are not currently available, so
hosts must create textures through `CanvasContext::device()`.

### Embedding another GPU UI renderer (for example, egui)

This is not equivalent to starting an egui app beside an Ame app. Two
independent runtimes must not each create/configure a surface, present frames,
or consume the same winit event stream. The current Ame `Canvas` API also does
not expose the window surface or a shared command encoder, so it is not a
zero-copy egui-wgpu integration point.

A safe first integration has one application shell owning the window, event
loop, surface, device, queue, and final presentation. It forwards each input
event to the focused framework first and delivers it to the other framework
only when unconsumed. Each renderer draws into its own color target (and its
own depth target if it needs depth); a single compositor combines those targets
in an explicit order before presenting once. Do not let a framework clear or
reuse the other's depth attachment. On the current Ame path, a host renderer
may instead render into a same-device `Rgba8Unorm` texture and display it in an
Ame Canvas slot, but Vello copies that image into its atlas and keyboard/focus
routing still has to be handled by the host.

Therefore, side-by-side egui/Ame panels are an application-level integration
that can use the current texture bridge with extra host input plumbing; they
are not currently a turnkey Ame feature. A direct shared-pass backend would
need an explicit renderer-composition interface, surface-format negotiation,
attachment/load-store rules, and unified pointer, keyboard, text-input, and
focus routing. Those are separate from ordinary Canvas texture embedding.

## Update and input contract

- Normal UI state changes continue to use the existing tree update path.
- A host can opt into periodic frames with `App::canvas_frame_interval()` while
  animated canvas content is active. These frames reuse the last UI tree and
  retained layout instead of calling `view()` or revalidating bindings. Ame
  still records and submits the complete UI scene; canvas-only scene submission
  is future work. Idle screens remain event-driven.
- `canvas_frame_interval()` is only a redraw cadence, not a playback clock.
  For audio/video playback, the host should sample its authoritative media
  clock (normally the audio output clock) on each draw and derive the frame or
  playhead from that timestamp. Scrubbing should seek that clock; do not advance
  media time by adding the requested frame interval, since redraws can be late
  or skipped.
- `FrameMetrics` reports tree-build, widget-recording, Canvas callback, and
  Vello render/submit/present CPU wall times. It also reports texture draw
  calls and referenced source bytes. Those bytes are an estimate of source
  texture size, not measured atlas-copy traffic. GPU execution time is not yet
  measured with timestamp queries.
- Canvas pointer events include logical coordinates relative to the slot,
  pointer identity/type, button state, and modifiers. A consumed pointer-down
  captures subsequent move/up events to the same slot and cancellation is
  reported on focus loss. Without OS-level pointer capture, delivery outside
  the window depends on events the OS sends to it.
- `Moved` events are delivered for hover movement as well as during drags, so
  hosts can highlight affordances (trim edges, snap guides) before a press.
- `CanvasPointerEvent::click_count` reports the consecutive-click cadence on
  `Down`/`Up`: 1 single, 2 double, 3 triple. Clicks count while they land
  within 500ms and 2 logical px of the previous press on the same canvas.
- Scroll-wheel input over a canvas is delivered first to that canvas via
  `App::on_canvas_scroll` in slot-local logical coordinates; a consumed wheel
  event stops the underlying scroll containers from also scrolling.
- Native multi-touch gestures (pinch/pan/rotate) reach canvases through
  `App::on_canvas_gesture` at the last known pointer position.
- Consuming a pointer-down claims canvas pointer focus; `App::
  on_canvas_focus_changed` reports the transition, and a press outside every
  canvas releases it. While a canvas holds focus, keyboard input is delivered
  through `App::on_canvas_key_event` (unless a text editor owns the keyboard);
  returning `true` consumes the key so global shortcuts do not also fire.
- `App::canvas_cursor` declares the cursor icon shown while the pointer
  hovers a canvas slot (for example `EwResize` over a trim edge); returning
  `None` keeps the widget-determined cursor. `App::canvas_cursor_spec` extends
  this with a named custom cursor registered through `App::custom_cursors`
  (`CanvasCursorSpec::named("eyedropper")`). The canvas declaration wins over
  widget-declared named cursors; an unregistered name falls through to the
  widget cursor. The precedence is decided by the pure `choose_cursor` policy
  shared by the native window and headless tests.
- `CanvasContext::theme()` exposes the active `Theme` so host canvases follow
  accent and surface colors instead of hard-coding RGB values.
- `CanvasContext::draw_text` rasterizes single-line text at the slot's scale
  factor and records it into the scene at logical coordinates (top-left of
  the line box); `CanvasContext::measure_text` returns the shaped `(width,
  height)` in logical pixels. Both accept an optional font family (`None` =
  the default UI font) and see fonts registered through `App::font_data`.
- `CanvasContext::elide_text_with_overflow` computes string elision under width
  constraints using `TextOverflow` modes (`Visible`, `Clip`, `Ellipsis`,
  `StartEllipsis`, `CenterEllipsis`).
- `CanvasContext::draw_text_in_rect_with_overflow` rasterizes single-line text
  fitted into a target bounding rect with overflow trimming.
- The host may return whether it consumed an event so normal Ame controls do
  not also activate underneath the canvas.
- Canvas accessibility: wrap the slot in `View::accessible(child, role,
  name)` to give the whole canvas a labeled role, and implement
  `App::canvas_accessibility_items(canvas_id)` to expose the content inside
  it — one labeled region per meaningful element (clip, note, marker,
  fader) with canvas-local logical bounds, an optional textual value, and
  optional selected state. Items become read-only labeled regions in the
  accessibility tree under the canvas node; activation and editing stay
  with the host's own keyboard/pointer handling. Without declarations a
  canvas remains an opaque container.

## Canvas slot sizing

Canvases have no intrinsic size. Declare their slot with `.frame(width,
height)` for fixed dimensions (waveform thumbnails, minimaps), place them
inside a grow container for flexible panes, or rely on a parent's definite
height. Ame no longer forces a minimum canvas height, so a declared frame
always wins and host textures render at the exact declared aspect ratio.

## Initial scope

The first implementation slice is available in schema v40:

1. `.ame` and Rust can declare a stable `Canvas("id")` layout slot.
2. Ame reports logical bounds, effective clipping bounds, and scale factor.
3. Rust `App::draw_canvas` can record host-owned Vello vector content or a
   registered GPU texture into the scene at the slot's position. Later Ame
   siblings remain above it.
4. `WidgetRenderer::draw_with_canvas` exposes the same hook for offscreen
   renderers and previews.
5. `examples/after_effects_studio.ame` uses a canvas for its viewport, while
   the sample Rust host draws the perspective grid, emitter guides, and
   particles. `examples/gpu_canvas.rs` demonstrates a same-device wgpu texture.
6. `App::on_canvas_pointer_event` receives logical slot-relative mouse/touch
   events with modifiers and pointer identity. Consuming `Down` captures that
   pointer through `Up` or cancellation.
7. `App::canvas_frame_interval` opts animated hosts into periodic redraws;
   those frames reuse the last UI tree and layout.
8. Idle canvases can skip re-recording entirely: return `false` from
   `App::canvas_scene_dirty(canvas_id)` and Ame replays the slot's cached
   scene (skipping the `draw_canvas` callback) until the slot's geometry or
   scale factor changes or the host reports dirty again. The metrics HUD and
   `FrameMetrics::canvas_scenes_reused` report how many slots replayed.

The host owns texture creation and rendering. Ame does not provide a canvas
render target or canvas-only scene submission yet. Registered textures must
come from the CanvasContext's device; cross-device sharing is not supported.
GPU handles stay out of the shared view tree.

Native video decoding, a full docking manager, domain-specific timeline tools,
cross-device texture sharing, and mobile lifecycle polish are separate work.

## Offscreen benchmark

`examples/bench_canvas.rs` compares a desktop-sized workspace scene with an
empty Canvas, a static texture, and a host-rendered texture replaced every
frame. It reports one-time tree build, CPU time for host texture rendering and
replacement, CPU layout/scene recording, and Vello render plus GPU completion
wait. Run `cargo run --release --example bench_canvas -- 30 1920 1080`; no native
window opens. GPU completion includes queued work and is not an isolated GPU
timestamp for the atlas copy.

## Acceptance checks

- [x] A `.ame` screen can place a canvas among ordinary panels using normal
  layout and modifiers.
- [x] Siblings rendered after the canvas remain above it in scene order.
- [x] Slot bounds include logical placement and the active clip intersection.
- [x] Same-device GPU texture registration and composition at the canvas slot.
- [ ] Zero-copy texture sampling without Vello atlas copies.
- [x] Opt-in periodic canvas frames without rebuilding the `.ame` tree.
- [x] Host pointer routing, app-level capture, and focus-loss cancellation.
- [x] Offscreen benchmark comparing empty, static, and updated-texture frames.
- [ ] OS-level pointer capture and keyboard routing.
- [ ] Canvas-only scene submission that avoids recording unaffected widgets.
- [x] Texture size, `Rgba8Unorm` format, and `COPY_SRC` usage validation.
- [ ] The default host with no canvas renderer reports a useful missing-slot
  error or paints a documented placeholder, without panicking.
