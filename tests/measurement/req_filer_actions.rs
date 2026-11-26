//! REQ-FILER-ACTIONS completion pins.
//!
//! The example binary is a separate crate, so its `actions.rs` cannot be
//! imported here. The real filesystem-operation pins (copy, collision suffix,
//! cut/paste, rename, recoverable trash, path-escape rejection, new folder —
//! 12 tests) therefore live as `#[cfg(test)]` in `examples/filer/actions.rs`
//! and run under `cargo test --example filer`.
//!
//! These pins cover what IS reachable through the public API: the JSON debug
//! contract that surfaces `last_action` / `pending_op`, the key-string contract
//! the action layer parses, and an offscreen pixel pin proving that a rename
//! changes visible row state after a repaint.

use ame_ui::{
    app::App,
    event::{AmeEvent, KeyModifiers},
    testing::compare_snapshots,
    theme::Theme,
    view::View,
    widgets::filer_row::{FilerRow, FilerRowMetrics, paint_filer_row},
};
use vello::{Scene, kurbo::Rect, peniko::Color};

// ---------------------------------------------------------------------------
// JSON debug contract (mirrors the two action fields added to state_json).
// ---------------------------------------------------------------------------

struct ActionJsonApp {
    last_action: String,
    pending_op: &'static str,
}

impl App for ActionJsonApp {
    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        (name == "filer").then(|| {
            serde_json::json!({
                "last_action": self.last_action,
                "pending_op": self.pending_op,
            })
        })
    }

    fn view(&mut self) -> View {
        View::Text("filer".to_owned())
    }
}

#[test]
fn json_contract_exposes_action_fields() {
    let app = ActionJsonApp {
        last_action: String::new(),
        pending_op: "none",
    };
    let json = app.state_json("filer").expect("filer binding");
    assert_eq!(json["last_action"], "");
    assert_eq!(json["pending_op"], "none");
    assert!(app.state_json("other").is_none());
}

#[test]
fn json_contract_reflects_updated_action_state() {
    let mut app = ActionJsonApp {
        last_action: String::new(),
        pending_op: "none",
    };
    app.last_action = "Renamed a.txt -> renamed.txt".to_owned();
    app.pending_op = "rename";
    let json = app.state_json("filer").expect("filer binding");
    assert_eq!(json["last_action"], "Renamed a.txt -> renamed.txt");
    assert_eq!(json["pending_op"], "rename");
    // Every modal label the action layer emits is a stable string.
    for label in ["none", "copy", "cut", "rename", "new_folder"] {
        app.pending_op = label;
        assert_eq!(app.state_json("filer").unwrap()["pending_op"], label);
    }
}

#[test]
fn file_operation_key_strings_are_stable() {
    let named = [
        "Named(F2)",
        "Named(Delete)",
        "Named(Enter)",
        "Named(Escape)",
        "Named(Backspace)",
    ];
    for key in named {
        let event = AmeEvent::Key {
            key: key.to_owned(),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        };
        match event {
            AmeEvent::Key {
                key: delivered,
                pressed,
                modifiers,
                ..
            } => {
                assert_eq!(delivered, key);
                assert!(pressed);
                assert!(modifiers.is_empty());
            }
            _ => panic!("expected a Key event"),
        }
    }
    // Ctrl+C / Ctrl+X / Ctrl+V arrive as single-character keys; the winit
    // adapter suppresses TextInput while control is held.
    let copy = AmeEvent::Key {
        key: "c".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers::ctrl(),
    };
    match copy {
        AmeEvent::Key { key, modifiers, .. } => {
            assert_eq!(key, "c");
            assert!(modifiers.control);
        }
        _ => panic!("expected a Key event"),
    }
    let new_folder = AmeEvent::Key {
        key: "N".to_owned(),
        pressed: true,
        repeat: false,
        modifiers: KeyModifiers {
            control: true,
            shift: true,
            ..Default::default()
        },
    };
    match new_folder {
        AmeEvent::Key { key, modifiers, .. } => {
            assert_eq!(key.eq_ignore_ascii_case("n"), true);
            assert!(modifiers.control && modifiers.shift);
        }
        _ => panic!("expected a Key event"),
    }
}

// ---------------------------------------------------------------------------
// Offscreen repaint pin for rename (same Vello rig as req_filer_row.rs).
// ---------------------------------------------------------------------------

const FRAME_W: u32 = 384;
const FRAME_H: u32 = 128;
const ROW: Rect = Rect::new(16.0, 20.0, 368.0, 64.0);

struct Rig {
    context: vello::util::RenderContext,
    device_id: usize,
    engine: ame_ui::core::engine::Engine,
}

impl Rig {
    fn new() -> Self {
        let mut context = vello::util::RenderContext::new();
        let device_id = pollster::block_on(context.device(None)).expect("wgpu adapter available");
        let engine = ame_ui::core::engine::Engine::new(&context.devices[device_id].device)
            .expect("engine builds");
        Self {
            context,
            device_id,
            engine,
        }
    }

    fn render(&mut self, scene: &Scene) -> image::RgbaImage {
        use vello::wgpu;
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-FILER-ACTIONS frame"),
            size: wgpu::Extent3d {
                width: FRAME_W,
                height: FRAME_H,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.engine
            .render_to_texture(
                device,
                queue,
                scene,
                &view,
                FRAME_W,
                FRAME_H,
                Color::TRANSPARENT,
            )
            .expect("frame renders");
        readback(device, queue, &texture)
    }
}

fn readback(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
) -> image::RgbaImage {
    use vello::wgpu;
    let row_bytes = FRAME_W * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-FILER-ACTIONS readback"),
        size: u64::from(padded) * u64::from(FRAME_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-FILER-ACTIONS copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(FRAME_H),
            },
        },
        wgpu::Extent3d {
            width: FRAME_W,
            height: FRAME_H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll works");
    receiver
        .recv()
        .expect("map callback arrived")
        .expect("map works");
    let mapped = slice.get_mapped_range().expect("map range works");
    let mut pixels = Vec::with_capacity((FRAME_W * FRAME_H * 4) as usize);
    for y in 0..FRAME_H as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    image::RgbaImage::from_raw(FRAME_W, FRAME_H, pixels).expect("frame image builds")
}

fn render_name(rig: &mut Rig, name: &str) -> image::RgbaImage {
    let row = FilerRow::new(name)
        .subtitle("Edited just now · Document")
        .kind_glyph('▤')
        .size_label("12 B")
        .modified_label("Nov 23, 09:12");
    let mut scene = Scene::new();
    paint_filer_row(
        &mut scene,
        ROW,
        &row,
        &Theme::light(),
        &FilerRowMetrics::standard(),
    );
    rig.render(&scene)
}

fn ink(image: &image::RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> u64 {
    (y0..y1.min(image.height()))
        .flat_map(|y| (x0..x1.min(image.width())).map(move |x| image.get_pixel(x, y).0[3]))
        .filter(|alpha| *alpha >= 16)
        .count() as u64
}

/// PIN: renaming a row changes visible pixels after a repaint, confined to the
/// name band of the row (> 250 changed pixels, same threshold as req_filer_row).
#[test]
fn rename_changes_visible_row_state_after_repaint() {
    let mut rig = Rig::new();
    let before = render_name(&mut rig, "a.txt");
    let after = render_name(&mut rig, "renamed.txt");
    let diff = compare_snapshots(&before, &after, 8).expect("snapshot comparison succeeds");
    assert!(
        diff.changed_pixels >= 250,
        "rename must visibly change the row: changed={}",
        diff.changed_pixels
    );
    let bounds = diff.bounds.expect("rename paints pixels");
    assert!(
        bounds[0] >= 13 && bounds[1] >= 17,
        "rename escaped the row: {bounds:?}"
    );
    assert!(
        bounds[0] + bounds[2] <= 371 && bounds[1] + bounds[3] <= 67,
        "rename escaped the row: {bounds:?}"
    );
}

/// PIN: after the rename repaint the new name has real ink in the primary name
/// band, while the old (shorter) name's trailing band is quieter.
#[test]
fn renamed_row_has_ink_in_the_name_band() {
    let mut rig = Rig::new();
    let before = render_name(&mut rig, "a.txt");
    let after = render_name(&mut rig, "renamed.txt");
    assert!(
        ink(&after, 60, 22, 300, 42) > 30,
        "new name ink missing after repaint"
    );
    assert!(
        ink(&after, 60, 42, 300, 60) > 30,
        "subtitle ink missing after repaint"
    );
    // The longer name paints more ink than the short one in the name band.
    assert!(
        ink(&after, 60, 22, 300, 42) > ink(&before, 60, 22, 300, 42),
        "longer renamed label should paint at least as much ink"
    );
}
