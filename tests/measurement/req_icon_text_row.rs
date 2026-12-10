//! REQ-ICON-TEXT-ROW — grow-collapse regression pins, offscreen real pixels.
//!
//! Fixture-first: pure `View` trees are rendered through the production
//! `WidgetRenderer` and engine to an Rgba8Unorm texture and read back. No
//! pixel mocks. The shape under test is the one the control-center example
//! had to work around with a magic explicit width:
//!
//!   HStack([icon, VStack([title, subtitle, ...]).grow(1)])
//!
//! inside a width-framed surface whose shrink-to-fit `Center` child used to
//! measure the grow column as 0px wide (so the labels never rasterized).

use ame_ui::{
    app::Viewport,
    state::StateContext,
    theme::Theme,
    view::{Caption, Center, HStack, IconTextRow, Svg, Text, TextWeight, VStack, View, ViewTree},
    widgets::WidgetRenderer,
};
use image::RgbaImage;
use vello::{Scene, peniko::Color, wgpu};

const FRAME_W: u32 = 360;
const FRAME_H: u32 = 160;
const HALF_W: u32 = FRAME_W / 2;
const VIEWPORT: Viewport = Viewport {
    width: FRAME_W,
    height: FRAME_H,
};
const BG: Color = Color::from_rgb8(18, 18, 20);
const SURFACE: &str = "#333338";
const RED_ICON: &str = "#ff3b30";

// ---------------------------------------------------------------------------
// Shared GPU rig, copied from req_control_center_mac.rs / req_filer_row.rs.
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
            label: Some("REQ-ICON-TEXT-ROW frame"),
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
            .render_to_texture(device, queue, scene, &view, FRAME_W, FRAME_H, BG)
            .expect("frame renders");
        readback(device, queue, &texture)
    }
}

fn readback(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> RgbaImage {
    let row_bytes = FRAME_W * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-ICON-TEXT-ROW readback"),
        size: u64::from(padded) * u64::from(FRAME_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-ICON-TEXT-ROW copy"),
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

// ---------------------------------------------------------------------------
// Fixtures and pixel helpers.
// ---------------------------------------------------------------------------

/// Render a view fixture with the production pipeline; one rig per frame is
/// fine here (four small frames) and keeps each pin independently fixture-first.
fn render_view(view: View) -> RgbaImage {
    let tree: ViewTree = view.build().expect("fixture view builds").tree;
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    let mut states = StateContext::default().view_state_store();
    let theme = Theme::dark();
    renderer.invalidate_paint_cache();
    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree, VIEWPORT, &mut states, &theme, 1.0)
        .expect("real WidgetRenderer draw succeeds");
    rig.render(&scene)
}

/// Solid red SVG square: unambiguous icon ink, separable from theme text ink.
fn red_svg(size: u32) -> View {
    Svg(
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><rect x='0' y='0' width='24' height='24' fill='{RED_ICON}'/></svg>"
        ),
        size,
        size,
    )
}

/// The shrink-to-fit slot that exposed the zero-width grow column: a framed
/// surface whose `Center` child measures its HStack at intrinsic width.
fn framed_surface(row: View) -> View {
    View::surface_styled(
        vec![Center(vec![row])],
        Some(SURFACE.to_owned()),
        None,
        Some(12.0),
        None,
    )
    .frame(Some(320), Some(96))
}

#[derive(Clone, Copy)]
enum Ink {
    Icon,
    Text,
}

fn matches_ink(px: &image::Rgba<u8>, ink: Ink) -> bool {
    let [r, g, b, a] = px.0;
    if a < 180 {
        return false;
    }
    match ink {
        // The icon fixture is a pure red fill.
        Ink::Icon => r > 180 && g < 110 && b < 110,
        // Theme::dark() body text is #f7f8f8; secondary is #d0d6e0.
        Ink::Text => r > 190 && g > 190 && b > 190,
    }
}

fn ink_bbox(image: &RgbaImage, ink: Ink, q: [u32; 4]) -> Option<[u32; 4]> {
    let [x0, y0, x1, y1] = q;
    let (mut minx, mut miny, mut maxx, mut maxy) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in y0..y1.min(image.height()) {
        for x in x0..x1.min(image.width()) {
            if matches_ink(image.get_pixel(x, y), ink) {
                minx = minx.min(x);
                miny = miny.min(y);
                maxx = maxx.max(x);
                maxy = maxy.max(y);
            }
        }
    }
    (maxx >= minx).then_some([minx, miny, maxx + 1, maxy + 1])
}

fn ink_count(image: &RgbaImage, ink: Ink, q: [u32; 4]) -> u64 {
    let [x0, y0, x1, y1] = q;
    (y0..y1.min(image.height()))
        .flat_map(|y| (x0..x1.min(image.width())).map(move |x| image.get_pixel(x, y)))
        .filter(|p| matches_ink(p, ink))
        .count() as u64
}

/// Number of horizontally-separated ink bands (title + each caption line).
fn ink_bands(image: &RgbaImage, ink: Ink) -> usize {
    let mut bands = 0;
    let mut active = false;
    for y in 0..image.height() {
        let count = ink_count(image, ink, [0, y, image.width(), y + 1]);
        if count > 0 && !active {
            bands += 1;
        }
        active = count > 0;
    }
    bands
}

// ---------------------------------------------------------------------------
// Pins.
// ---------------------------------------------------------------------------

#[test]
fn grow_column_in_shrink_fit_surface_paints_icon_and_text() {
    let row = HStack(vec![
        red_svg(28),
        VStack(vec![
            Text("Wi-Fi").weight(TextWeight::Bold),
            Caption("subtitle one"),
        ])
        .grow(1),
    ]);
    let image = render_view(framed_surface(row));
    let icon =
        ink_bbox(&image, Ink::Icon, [0, 0, FRAME_W, FRAME_H]).expect("leading icon ink is painted");
    let text = ink_bbox(&image, Ink::Text, [0, 0, FRAME_W, FRAME_H])
        .expect("grow column text ink must survive intrinsic sizing");
    assert!(
        text[0] > icon[2],
        "text must start right of icon: icon={icon:?} text={text:?}"
    );
    assert!(ink_count(&image, Ink::Text, [0, 0, FRAME_W, FRAME_H]) > 80);
}

#[test]
fn icon_text_row_places_title_and_caption_ink_right_of_icon() {
    let row = IconTextRow(red_svg(28), "Wi-Fi")
        .subtitle("ctc-")
        .subtitle("a-717946 with a very long network name");
    let image = render_view(framed_surface(row.into()));
    let icon = ink_bbox(&image, Ink::Icon, [0, 0, FRAME_W, FRAME_H])
        .expect("IconTextRow icon ink is painted");
    let left_text = ink_count(&image, Ink::Text, [0, 0, HALF_W, FRAME_H]);
    let right_text = ink_count(&image, Ink::Text, [HALF_W, 0, FRAME_W, FRAME_H]);
    let text = ink_bbox(&image, Ink::Text, [0, 0, FRAME_W, FRAME_H])
        .expect("IconTextRow title/subtitle ink is painted");
    assert!(
        icon[2] <= HALF_W,
        "icon should sit in the left half: {icon:?}"
    );
    // The collapse bug this pin guards against yields ZERO text ink in the
    // right half. A cross-platform threshold (>20) still catches that while
    // tolerating font raster differences (macOS Hiragino vs Linux Noto Sans
    // CJK produce different glyph ink counts for the same long caption).
    assert!(
        right_text > 20,
        "caption ink must reach the right half: right={right_text} left={left_text} text={text:?}"
    );
    assert!(
        left_text > 0,
        "title ink should start near the icon: {left_text}"
    );
    assert!(
        text[0] > icon[2],
        "text must be right of icon: {icon:?} {text:?}"
    );
}

#[test]
fn icon_text_row_keeps_title_with_a_long_subtitle_and_no_explicit_width() {
    // Built-in icon name + tint exercises that constructor path too.
    let row = IconTextRow("wifi", "Bluetooth")
        .tint(RED_ICON)
        .subtitle("a-717946-very-long-subtitle-that-must-not-clip-the-title");
    let image = render_view(framed_surface(row.into()));
    let icon = ink_bbox(&image, Ink::Icon, [0, 0, FRAME_W, FRAME_H])
        .expect("tinted built-in icon ink is painted");
    let text = ink_bbox(&image, Ink::Text, [0, 0, FRAME_W, FRAME_H])
        .expect("long-subtitle text ink is painted");
    assert!(
        text[2] - icon[2] >= 110,
        "text column must be wide, not clipped: {icon:?} {text:?}"
    );
    assert!(
        text[1] < 80,
        "bold title ink must still be on the first line: {text:?}"
    );
    assert!(
        ink_bands(&image, Ink::Text) >= 2,
        "title and subtitle are separate bands"
    );
}

#[test]
fn icon_text_row_supports_multiple_captions_and_custom_icon_size() {
    let row = IconTextRow(red_svg(36), "AirDrop")
        .subtitle("すべての人")
        .subtitle("line two")
        .subtitle("line three")
        .icon_size(36);
    let image = render_view(framed_surface(row.into()));
    let icon =
        ink_bbox(&image, Ink::Icon, [0, 0, FRAME_W, FRAME_H]).expect("36px icon ink is painted");
    let icon_width = icon[2] - icon[0];
    assert!(
        (30..=42).contains(&icon_width),
        "custom icon size should be ~36px: {icon:?}"
    );
    assert!(
        ink_bands(&image, Ink::Text) >= 3,
        "title + three captions rasterize"
    );
    let text = ink_bbox(&image, Ink::Text, [0, 0, FRAME_W, FRAME_H])
        .expect("multi-line text ink is painted");
    assert!(
        text[0] > icon[2],
        "text stays right of the larger icon: {icon:?} {text:?}"
    );
}
