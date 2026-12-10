//! REQ-CONTROL-CENTER-MAC completion pins — fixture-first, real pixels.
//!
//! The exact production view tree (`examples/control_center_mac/ui.rs`) is
//! built from a pure `CcState` fixture, drawn through `WidgetRenderer` and a
//! public AmeUI `Engine` to an Rgba8Unorm texture, then read back. No pixel
//! mocks: the white chips, blue pigment, bright hairlines, medium-grey pills
//! and the slider fill are all measured in the rendered frame.

#[path = "../../examples/control_center_mac/os.rs"]
mod os;
#[path = "../../examples/control_center_mac/theme.rs"]
mod theme;
#[path = "../../examples/control_center_mac/ui.rs"]
mod ui;

use ame_ui::{
    app::Viewport,
    state::StateContext,
    theme::Theme,
    view::{ViewId, ViewKind, ViewNode},
    widgets::WidgetRenderer,
};
use image::RgbaImage;
use vello::{Scene, peniko::Color, wgpu};

use theme::*;
use ui::CcState;

const FRAME_W: u32 = CANVAS_W;
const FRAME_H: u32 = CANVAS_H;
const VIEWPORT: Viewport = Viewport {
    width: FRAME_W,
    height: FRAME_H,
};
const CANVAS_BG: Color = Color::from_rgb8(22, 22, 22);

// ---------------------------------------------------------------------------
// Shared GPU rig, copied from the palette / filer-row measurement fixtures.
// ---------------------------------------------------------------------------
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

    fn render(&mut self, scene: &Scene) -> RgbaImage {
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-CONTROL-CENTER-MAC frame"),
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
            .render_to_texture(device, queue, scene, &view, FRAME_W, FRAME_H, CANVAS_BG)
            .expect("frame renders");
        readback(device, queue, &texture)
    }
}

fn readback(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> RgbaImage {
    let row_bytes = FRAME_W * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-CONTROL-CENTER-MAC readback"),
        size: u64::from(padded) * u64::from(FRAME_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-CONTROL-CENTER-MAC copy"),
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
    RgbaImage::from_raw(FRAME_W, FRAME_H, pixels).expect("frame image builds")
}

fn render_state(
    state: &CcState,
    theme: &Theme,
    renderer: &mut WidgetRenderer,
    states: &mut ame_ui::state::ViewStateStore,
    rig: &mut Rig,
) -> RgbaImage {
    let tree = ui::view(state)
        .build()
        .expect("control center view builds")
        .tree;
    renderer.invalidate_paint_cache();
    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree, VIEWPORT, states, theme, 1.0)
        .expect("real WidgetRenderer draw succeeds");
    rig.render(&scene)
}

// ---------------------------------------------------------------------------
// Pixel helpers.
// ---------------------------------------------------------------------------
fn is_chip_white(px: &image::Rgba<u8>) -> bool {
    let [r, g, b, a] = px.0;
    a > 200 && r >= 250 && g >= 250 && b >= 250
}

fn luma(px: &image::Rgba<u8>) -> u32 {
    let [r, g, b, _] = px.0;
    (u32::from(r) * 2126 + u32::from(g) * 7152 + u32::from(b) * 722) / 10000
}

/// 4-connected components of near-pure-white pixels, with area and bbox
/// circularity filters. A 56px chip has ~2300 interior pixels and a 56x56
/// bounding box; hairlines, labels and the #f5f5f5 slider fill do not qualify.
fn white_discs(image: &RgbaImage, q: [u32; 4]) -> Vec<[u32; 4]> {
    let [x0, y0, x1, y1] = q;
    let (w, h) = (image.width(), image.height());
    let mut seen = vec![false; (w * h) as usize];
    let mut discs = Vec::new();
    for y in y0..y1.min(h) {
        for x in x0..x1.min(w) {
            let start = (y * w + x) as usize;
            if seen[start] || !is_chip_white(image.get_pixel(x, y)) {
                continue;
            }
            let mut stack = vec![(x, y)];
            seen[start] = true;
            let mut area = 0u32;
            let (mut minx, mut miny, mut maxx, mut maxy) = (x, y, x, y);
            while let Some((cx, cy)) = stack.pop() {
                area += 1;
                minx = minx.min(cx);
                miny = miny.min(cy);
                maxx = maxx.max(cx);
                maxy = maxy.max(cy);
                for (nx, ny) in [
                    (cx + 1, cy),
                    (cx.saturating_sub(1), cy),
                    (cx, cy + 1),
                    (cx, cy.saturating_sub(1)),
                ] {
                    if nx >= x0 && ny >= y0 && nx < x1.min(w) && ny < y1.min(h) {
                        let idx = (ny * w + nx) as usize;
                        if !seen[idx] && is_chip_white(image.get_pixel(nx, ny)) {
                            seen[idx] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            let bw = maxx - minx + 1;
            let bh = maxy - miny + 1;
            let ratio = area as f32 / (bw * bh) as f32;
            if area >= 1200 && bw >= 40 && bh >= 40 && (0.55..=1.02).contains(&ratio) {
                discs.push([minx, miny, maxx + 1, maxy + 1]);
            }
        }
    }
    discs
}

fn blue_pixels(image: &RgbaImage, q: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = q;
    (y0..y1.min(image.height()))
        .flat_map(|y| (x0..x1.min(image.width())).map(move |x| image.get_pixel(x, y)))
        .filter(|p| {
            let [r, g, b, a] = p.0;
            a > 180 && r < 130 && (60..=170).contains(&g) && b > 175
        })
        .count() as u64
}

/// Longest run of near-white pixels in a band. The filled slider track is by
/// far the longest such run; its width is a direct read-out of the state value.
fn longest_white_run(image: &RgbaImage, q: [u32; 4]) -> u32 {
    let [x0, y0, x1, y1] = q;
    let mut best = 0u32;
    for y in y0..y1.min(image.height()) {
        let mut run = 0u32;
        for x in x0..x1.min(image.width()) {
            let [r, g, b, _] = image.get_pixel(x, y).0;
            if r >= 240 && g >= 240 && b >= 240 {
                run += 1;
                best = best.max(run);
            } else {
                run = 0;
            }
        }
    }
    best
}

fn changed(a: &RgbaImage, b: &RgbaImage) -> u64 {
    a.pixels()
        .zip(b.pixels())
        .filter(|(left, right)| {
            (0..4).any(|channel| left.0[channel].abs_diff(right.0[channel]) > 8)
        })
        .count() as u64
}

fn find_kind(node: &ViewNode, want: fn(&ViewKind) -> bool) -> Option<ViewId> {
    if want(&node.kind) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_kind(child, want))
}

fn count_kind(node: &ViewNode, want: fn(&ViewKind) -> bool) -> usize {
    usize::from(want(&node.kind))
        + node
            .children
            .iter()
            .map(|child| count_kind(child, want))
            .sum::<usize>()
}

// ---------------------------------------------------------------------------
// PIN (a): near-white circular chips are real painted pixels in the left
// column (Wi-Fi / Bluetooth / AirDrop), not just colours in a theme struct.
// ---------------------------------------------------------------------------
#[test]
fn white_circular_chips_are_painted_in_the_left_column() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();
    let frame = render_state(
        &CcState::new(),
        &theme,
        &mut renderer,
        &mut states,
        &mut rig,
    );

    // The renderer's ButtonView inset shifts the whole panel inside its
    // canvas slot, so locate the left-column chips from real pixels rather
    // than from nominal row constants.
    let discs: Vec<[u32; 4]> = white_discs(&frame, [0, 0, FRAME_W, FRAME_H])
        .into_iter()
        .filter(|disc| disc[0] < PILL_X + PILL_W + 40)
        .collect();
    assert!(
        discs.len() >= 3,
        "expected >=3 near-white circular chips in the left column, got {}: {discs:?}",
        discs.len()
    );
    // Reference white chips measure ~64px in the user's screenshot; the exact
    // disc is CHIP_SIZE minus the 1px hairline and antialiasing, so derive the
    // tolerance from the shipped constant instead of hard-coding 56.
    let chip_min = CHIP_SIZE.saturating_sub(6);
    let chip_max = CHIP_SIZE + 2;
    let round_chips = discs
        .iter()
        .filter(|disc| {
            let side = disc[2] - disc[0];
            (chip_min..=chip_max).contains(&side)
        })
        .count();
    assert!(
        round_chips >= 3,
        "expected >=3 ~{CHIP_SIZE}px chips, got {round_chips}: {discs:?}"
    );

    // The title + subtitle column to the right of each left-column chip must
    // carry real ink, not an empty pill. Titles are ~247 luma, captions ~168.
    // The standalone music button is also a white disc now, but it has no
    // label to its right; only the pill chips (upper rows) carry title ink.
    for disc in discs
        .iter()
        .filter(|disc| disc[0] < PILL_X + PILL_W && disc[3] < 700)
    {
        let q = [
            disc[2] + 4,
            disc[1].saturating_sub(6),
            (disc[2] + 170).min(FRAME_W),
            (disc[3] + 6).min(FRAME_H),
        ];
        let ink = (q[1]..q[3])
            .flat_map(|y| {
                let image = &frame;
                (q[0]..q[2]).map(move |x| image.get_pixel(x, y))
            })
            .filter(|p| luma(p) >= 110)
            .count() as u64;
        assert!(
            ink >= 80,
            "pill labels next to a chip are missing: ink={ink} chip={disc:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// PIN (b): the measured blue pigment (#2F6EED) inside the three blue chips.
// ---------------------------------------------------------------------------
#[test]
fn blue_glyph_pigment_is_inside_the_white_chips() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();
    let frame = render_state(
        &CcState::new(),
        &theme,
        &mut renderer,
        &mut states,
        &mut rig,
    );

    // Locate the chips from real pixels instead of hard-coded layout offsets:
    // the renderer's ButtonView content inset is an implementation detail.
    let discs = white_discs(&frame, [0, 0, FRAME_W, FRAME_H]);
    assert!(
        discs.len() >= 4,
        "expected >=4 white chips, got {}",
        discs.len()
    );
    let mut blue_chips = 0u64;
    for disc in &discs {
        let blue = blue_pixels(&frame, *disc);
        if blue >= 60 {
            blue_chips += 1;
        }
    }
    assert!(
        blue_chips >= 4,
        "at least four chips must contain the measured blue glyph pigment: {blue_chips}"
    );
}

// ---------------------------------------------------------------------------
// PIN (c): the bright ~1px hairline around pills (edge brighter than interior).
// ---------------------------------------------------------------------------
#[test]
fn pills_have_bright_hairlines_and_medium_grey_interiors() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();
    let frame = render_state(
        &CcState::new(),
        &theme,
        &mut renderer,
        &mut states,
        &mut rig,
    );

    // Find the brightest horizontal hairline in the Bluetooth row's band.
    // The ButtonView content inset shifts the pill a little inside its row, so
    // scanning the band is stronger than asserting one hard-coded y.
    let mut edge = 0u32;
    let mut edge_y = ROW_B_Y;
    for y in (ROW_B_Y - 12).max(1)..(ROW_B_Y + 24).min(FRAME_H - 1) {
        let row_luma = (PILL_X + 40..PILL_X + PILL_W - 20)
            .flat_map(|x| [frame.get_pixel(x, y), frame.get_pixel(x, y + 1)])
            .map(luma)
            .max()
            .unwrap_or(0);
        if row_luma > edge {
            edge = row_luma;
            edge_y = y;
        }
    }
    let interior = luma(frame.get_pixel(PILL_X + 180, edge_y + ROW_H / 2));
    assert!(edge >= 140, "pill hairline is too dim: edge luma {edge}");
    assert!(
        edge > interior + 60,
        "edge must be brighter than pill interior: {edge} vs {interior}"
    );
    assert!(
        (28..=80).contains(&interior),
        "pill interior must read as medium grey: {interior}"
    );
}

// ---------------------------------------------------------------------------
// PIN (d): the rejected orange hue must never appear.
// ---------------------------------------------------------------------------
#[test]
fn rendered_frame_has_no_orange_pixels() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();
    let frame = render_state(
        &CcState::new(),
        &theme,
        &mut renderer,
        &mut states,
        &mut rig,
    );
    let orange = frame
        .pixels()
        .filter(|p| {
            let [r, g, b, a] = p.0;
            a > 0 && r > 180 && (90..=170).contains(&g) && b < 90
        })
        .count() as u64;
    assert!(orange <= 20, "orange pixels must not dominate: {orange}");
}

// ---------------------------------------------------------------------------
// PIN (e2): the slider fill must be as thin as the reference (8px). The raw
// `View::surface_styled` constructor leaves padding as None, which the layout
// engine fills with theme.panel_padding_y (16px top + 16px bottom), inflating
// an 8px track into a 40px bar. The production code uses `surface(..., 0, 0)`.
// ---------------------------------------------------------------------------
#[test]
fn slider_track_matches_reference_thickness() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();
    let frame = render_state(
        &CcState::new(),
        &theme,
        &mut renderer,
        &mut states,
        &mut rig,
    );

    let mut thickest = 0u32;
    for x in (PILL_X + 80)..(PILL_X + 220) {
        let mut run = 0u32;
        for y in ROW_E_Y..(ROW_E_Y + SLIDER_ROW_H) {
            let [r, g, b, _] = frame.get_pixel(x, y).0;
            if r >= 235 && g >= 235 && b >= 235 {
                run += 1;
                thickest = thickest.max(run);
            } else {
                run = 0;
            }
        }
    }
    assert!(
        (6..=12).contains(&thickest),
        "slider fill must be ~8px like the reference, got {thickest}px"
    );
}

// ---------------------------------------------------------------------------
// PIN (e): the state -> view pure function makes the slider fill move real
// pixels; a toggle changes the frame as well.
// ---------------------------------------------------------------------------
#[test]
fn slider_value_and_toggle_change_the_rendered_frame() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();

    let mut low = CcState::new();
    low.brightness = 0.25;
    let mut high = CcState::new();
    high.brightness = 0.85;
    let low_frame = render_state(&low, &theme, &mut renderer, &mut states, &mut rig);
    let high_frame = render_state(&high, &theme, &mut renderer, &mut states, &mut rig);

    // Find the longest white run in the slider band: the filled track. Its
    // pixel width must grow with brightness, independent of panel placement.
    let band = [PILL_X + 20, ROW_D_Y - 60, FRAME_W - 20, ROW_E_Y + ROW_H];
    let low_run = longest_white_run(&low_frame, band);
    let high_run = longest_white_run(&high_frame, band);
    assert!(
        high_run > low_run + 60,
        "a higher brightness must paint a wider white track: {low_run} -> {high_run}"
    );
    assert!(
        changed(&low_frame, &high_frame) >= 1000,
        "slider state must move real pixels"
    );

    let mut toggled = CcState::new();
    toggled.wifi = false;
    let toggled_frame = render_state(&toggled, &theme, &mut renderer, &mut states, &mut rig);
    assert!(
        changed(&low_frame, &toggled_frame) >= 40,
        "a toggle must change the frame"
    );
}

// ---------------------------------------------------------------------------
// PIN (f): the production tree really contains two-pass frosted glass, alpha
// glass fills, the measured pigments and all six Japanese labels.
// ---------------------------------------------------------------------------
#[test]
fn production_tree_has_glass_tokens_and_every_label() {
    let state = CcState::new();
    let tree = ui::view(&state).build().expect("control center tree").tree;
    let blur = count_kind(&tree.root, |kind| {
        matches!(kind, ViewKind::BackdropBlur { .. })
    });
    assert!(blur >= 1, "a real backdrop_blur panel is required");
    assert!(
        find_kind(&tree.root, |kind| matches!(
            kind,
            ViewKind::BackdropBlur { .. }
        ))
        .is_some()
    );

    let json = serde_json::to_string(&tree).expect("serializes");
    // The focus title wraps to two lines in the reference ("おやすみ"/"モード"),
    // so the serialized tree contains the parts rather than the joined string.
    for label in [
        "Wi-Fi",
        "Bluetooth",
        "KDE Connect",
        "集中モード",
        "ディスプレイ",
        "サウンド",
        "再生停止中",
    ] {
        assert!(json.contains(label), "missing label {label}");
    }
    for token in [
        "#21212694",
        "#575961ff",
        "#303030eb",
        "#434343eb",
        "#2F6EED",
        "#5E5CE6",
        "#eaeaea",
        "#f5f5f5",
    ] {
        assert!(json.contains(token), "missing measured token {token}");
    }
    assert!(
        !json.contains("#ff9500"),
        "no orange may appear in the tree"
    );
}

/// Writes the exact frame the parent reviews. Runs as part of this pin module
/// so no extra example/binary target is needed.
#[test]
fn write_review_preview_png() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let theme = theme::app_theme();
    let mut states = StateContext::default().view_state_store();
    let frame = render_state(
        &CcState::new(),
        &theme,
        &mut renderer,
        &mut states,
        &mut rig,
    );
    std::fs::create_dir_all("target").expect("target dir");
    let path = "target/ame-ui-cc-mac-preview.png";
    frame.save(path).expect("preview png saved");
    assert_eq!(frame.dimensions(), (FRAME_W, FRAME_H));
}

// ---------------------------------------------------------------------------
// OS integration pins (g) / (h) / (i). These are deliberately pure: no pin may
// mutate the host's real Wi-Fi, volume or display, so they exercise the clamp
// helper, the pure action->OS mapping and the serialized trace field instead.
// ---------------------------------------------------------------------------

/// PIN (g): absurd fractions are clamped to 0..=1 by the exact helper that
/// `set_volume` / `set_brightness` call before touching the OS, and they never
/// panic (including non-finite inputs).
#[test]
fn absurd_fractions_clamp_before_any_os_call() {
    assert_eq!(os::clamp_fraction(-1.0), 0.0);
    assert_eq!(os::clamp_fraction(2.0), 1.0);
    assert_eq!(os::clamp_fraction(-0.001), 0.0);
    assert_eq!(os::clamp_fraction(1.001), 1.0);
    assert_eq!(os::clamp_fraction(f32::NAN), 0.0);
    assert_eq!(os::clamp_fraction(f32::NEG_INFINITY), 0.0);
    assert_eq!(os::clamp_fraction(f32::INFINITY), 1.0);
    assert_eq!(os::clamp_fraction(0.37), 0.37);
    // The OS-facing description clamps too: an out-of-range input can never
    // produce a command carrying an out-of-range value.
    let cmd = os::command_for("cc.volume", "2.0").expect("volume mapping");
    assert!(
        cmd.preview.contains("100") || cfg!(target_os = "macos"),
        "clamped full volume must appear in the preview: {}",
        cmd.preview
    );
    let cmd = os::command_for("cc.volume", "-1.0").expect("volume mapping");
    assert!(
        cmd.preview.contains("0%") || cmd.preview.contains("volume 0"),
        "clamped muted volume must appear in the preview: {}",
        cmd.preview
    );
}

/// PIN (h): `state_json` surfaces `last_os` after a dispatched action. The
/// production `App::state_json` delegates to `CcState::to_json`, so this pure
/// check pins the exact field the E2E reads from `AME_CC_STATE:`.
#[test]
fn state_json_includes_last_os_after_a_dispatched_action() {
    let mut state = CcState::new();
    assert!(state.last_os.is_none());
    assert!(state.to_json()["last_os"].is_null());

    state.last_os = Some("volume=0.30 ok".to_owned());
    let json = state.to_json();
    assert_eq!(json["last_os"], "volume=0.30 ok");
    assert_eq!(json["volume"], 0.25);
    assert_eq!(json["focused"], "wifi");

    state.last_os = Some("wifi=off err: nmcli radio wifi off -> failed".to_owned());
    assert_eq!(
        state.to_json()["last_os"],
        "wifi=off err: nmcli radio wifi off -> failed"
    );

    // `format_outcome` is the only writer of that field in the host.
    assert_eq!(os::format_outcome("volume=0.30", Ok(())), "volume=0.30 ok");
    let err = os::format_outcome("wifi=off", Err("nmcli -> no device".to_owned()));
    assert!(err.starts_with("wifi=off err: nmcli -> no device"));
}

/// PIN (i): every actionable control maps to the intended logical OS
/// operation, and unknown ids map to nothing. This pins the mapping without
/// executing a single OS command (works on both Linux CI and macOS hosts).
#[test]
fn action_to_os_command_mapping_is_pinned() {
    let cases = [
        ("cc.volume", "0.50", "volume"),
        ("cc.brightness", "0.50", "brightness"),
        ("cc.toggle.wifi", "false", "wifi"),
        ("cc.toggle.bluetooth", "false", "bluetooth"),
        ("cc.toggle.focus", "true", "focus"),
        ("cc.media.play", "true", "media"),
        ("cc.music.play", "true", "media"),
    ];
    for (action, value, operation) in cases {
        let command = os::command_for(action, value)
            .unwrap_or_else(|| panic!("action {action} lost its OS mapping"));
        assert_eq!(
            command.operation, operation,
            "wrong OS operation for {action}"
        );
        assert_eq!(command.value, value, "wrong new value for {action}");
        assert!(!command.preview.is_empty(), "empty preview for {action}");
    }
    assert!(os::command_for("cc.none", "").is_none());
    assert!(os::command_for("cc.toggle.unknown", "true").is_none());
    assert!(os::command_for("", "").is_none());
    // The diagnostic string must report both the target and the mappings.
    let described = os::describe();
    assert!(described.contains("target="), "{described}");
    assert!(described.contains("mappings["), "{described}");
    assert!(described.contains("volume="), "{described}");
}

/// PIN (j): the Wi-Fi caption comes only from the OS-read SSID. No reference
/// screenshot string may ever leak into the tree, and AirDrop is a static
/// status chip (no action id) because it has no real OS control.
#[test]
fn wifi_caption_is_real_ssid_and_airdrop_is_not_a_button() {
    let offline = CcState::new();
    let offline_json = serde_json::to_string(&ui::view(&offline).build().unwrap().tree).unwrap();
    assert!(
        offline_json.contains("接続なし"),
        "missing SSID must read honestly"
    );
    assert!(
        !offline_json.contains("ctc-"),
        "reference SSID leaked into the Wi-Fi pill"
    );
    assert!(
        !offline_json.contains("a-717946"),
        "reference SSID leaked into the Wi-Fi pill"
    );
    assert!(
        !offline_json.contains("cc.toggle.airdrop"),
        "AirDrop must not expose a fake toggle"
    );
    assert!(
        offline_json.contains("共有待機"),
        "AirDrop status chip must say it is display-only"
    );
    assert!(offline.to_json()["ssid"].is_null());

    let mut online = CcState::new();
    online.ssid = Some("Coffee Shop Guest Network Long Name".to_owned());
    let online_json = serde_json::to_string(&ui::view(&online).build().unwrap().tree).unwrap();
    assert!(
        online_json.contains("Coffee Shop Guest"),
        "real SSID first line missing"
    );
    assert!(
        online_json.contains("Network Long Name"),
        "real SSID second line missing"
    );
    assert!(!online_json.contains("接続なし"));
    assert_eq!(
        online.to_json()["ssid"],
        "Coffee Shop Guest Network Long Name"
    );

    let mut disabled = CcState::new();
    disabled.wifi = false;
    let disabled_json = serde_json::to_string(&ui::view(&disabled).build().unwrap().tree).unwrap();
    assert!(disabled_json.contains("オフ"), "Wi-Fi off must be explicit");
}
