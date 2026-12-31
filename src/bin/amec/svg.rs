//! `amec svg` — vector snapshot of a .ame app's painted nodes.
//!
//! The command reuses the headless harness (same paint walk as the window and
//! accessibility paths) and serializes every painted node as an SVG element.
//! Intended for documentation, design reviews, and diffing snapshots between
//! commits without a GPU.
//!
//! Output elements per painted node:
//!   * CardStyled — `<rect>` with `fill`/`rx`/`stroke` from the declared
//!     background, radius and border colors (so surfaces, cards and their
//!     rounding read correctly).
//!   * Image / Svg — embedded `<image>` with the source inlined (data URI
//!     passthrough, inline `<svg>` wrapped as base64).
//!   * AssetImage — the registered asset's bytes are looked up in the app's
//!     asset store and embedded as a data URI.
//!   * Everything else keeps the original fallback (dashed outline + text
//!     label) so existing diffs stay meaningful.

use ame_ui::app::{App, Viewport};
use ame_ui::lang::AmeRuntime;
use ame_ui::testing::{PaintedNode, UiTestHarness};
use std::fmt::Write as _;
use std::path::PathBuf;

const MAX_SVG_VIEWPORT_DIMENSION: u32 = 32_768;

fn validate_svg_viewport(width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 {
        return Err("--width/--height must be greater than zero".to_owned());
    }
    if width > MAX_SVG_VIEWPORT_DIMENSION || height > MAX_SVG_VIEWPORT_DIMENSION {
        return Err(format!(
            "--width/--height must be at most {MAX_SVG_VIEWPORT_DIMENSION}"
        ));
    }
    Ok(())
}

pub(super) fn usage() -> &'static str {
    "usage: amec svg FILE.ame [--output PATH] [--width PX --height PX] [--viewport WIDTHxHEIGHT]\n\nRenders the app's painted nodes as an SVG vector snapshot.\n\n  --output PATH          write the SVG to PATH instead of stdout\n  --width PX --height PX logical viewport size (default 1280x800)\n  --viewport WIDTHxHEIGHT    same as --width x --height\n  --wireframe                draw dashed container outlines and debug labels\n  --debug-labels             alias for --wireframe"
}

pub(super) fn run(
    _path: String,
    runtime: AmeRuntime,
    arguments: Vec<String>,
) -> Result<(), String> {
    let mut width: u32 = 1280;
    let mut height: u32 = 800;
    let mut output: Option<PathBuf> = None;
    let mut wireframe = false;
    let mut args = arguments.into_iter();
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "--help" | "-h" => {
                println!("{}", usage());
                return Ok(());
            }
            "--output" => {
                let value = args.next().ok_or("--output requires a path")?;
                output = Some(PathBuf::from(value));
            }
            "--width" => {
                width = args
                    .next()
                    .ok_or("--width requires a value")?
                    .parse::<u32>()
                    .map_err(|_| "--width must be a positive integer".to_owned())?;
            }
            "--height" => {
                height = args
                    .next()
                    .ok_or("--height requires a value")?
                    .parse::<u32>()
                    .map_err(|_| "--height must be a positive integer".to_owned())?;
            }
            "--viewport" => {
                let value = args.next().ok_or("--viewport requires WIDTHxHEIGHT")?;
                let (w, h) = value
                    .split_once('x')
                    .or_else(|| value.split_once('X'))
                    .ok_or("--viewport must look like 1280x800")?;
                width = w
                    .parse::<u32>()
                    .map_err(|_| "invalid --viewport width".to_owned())?;
                height = h
                    .parse::<u32>()
                    .map_err(|_| "invalid --viewport height".to_owned())?;
            }
            "--wireframe" | "--debug-labels" => wireframe = true,
            other => return Err(format!("unknown svg option `{other}`; use --help")),
        }
    }
    validate_svg_viewport(width, height)?;

    let viewport = Viewport { width, height };
    let mut harness = UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0)
        .map_err(|error| error.to_string())?;
    let nodes = harness.painted_nodes().map_err(|error| error.to_string())?;
    let svg = render_painted_svg_with_context(
        &nodes,
        width,
        height,
        Some(PaintContext {
            tree: harness.tree(),
            assets: &harness.app().asset_store(),
        }),
        wireframe,
    );

    match &output {
        Some(path) => ame_ui::atomic_file::atomic_write(path, svg.as_bytes())
            .map_err(|error| format!("{}: {error}", path.display()))
            .map(|_| {
                println!(
                    "{}: svg snapshot written ({} nodes)",
                    path.display(),
                    nodes.len()
                )
            }),
        None => {
            println!("{svg}");
            Ok(())
        }
    }
}

struct PaintContext<'a> {
    tree: &'a ame_ui::view::ViewTree,
    assets: &'a ame_ui::asset::AssetStore,
}

fn render_painted_svg_with_context(
    nodes: &[PaintedNode],
    width: u32,
    height: u32,
    ctx: Option<PaintContext<'_>>,
    wireframe: bool,
) -> String {
    let mut svg = String::with_capacity(nodes.len() * 256 + 512);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\">"
    );
    let _ = writeln!(
        svg,
        "  <title>amec svg snapshot ({count} painted nodes)</title>",
        count = nodes.len()
    );
    let _ = writeln!(
        svg,
        "  <rect x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\" fill=\"#FFFFFF\"/>"
    );
    for node in nodes {
        let [x, y, w, h] = node.bounds;
        let kind = ctx
            .as_ref()
            .and_then(|ctx| ctx.tree.node(node.id))
            .map(|node| &node.kind);
        if let Some(kind) = kind
            && paint_kind(PaintKindArgs {
                svg: &mut svg,
                kind,
                x,
                y,
                w,
                h,
                ctx: ctx.as_ref(),
                node,
                wireframe,
            })
        {
            continue;
        }
        if !wireframe && is_container_debug_label(&node.label) {
            continue;
        }
        let _ = writeln!(
            svg,
            "  <rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"none\" stroke=\"#9AA5B1\" stroke-width=\"0.5\" stroke-dasharray=\"4 3\" opacity=\"0.9\"/>"
        );
        let label = escape_xml(&node.label);
        if label.is_empty() {
            continue;
        }
        let baseline = y + h / 2.0 + 4.0;
        let _ = writeln!(
            svg,
            "  <text x=\"{x:.1}\" y=\"{baseline:.1}\" font-family=\"sans-serif\" font-size=\"11\" fill=\"#111827\">{label}</text>"
        );
    }
    let _ = writeln!(svg, "</svg>");
    svg
}

struct PaintKindArgs<'a> {
    svg: &'a mut String,
    kind: &'a ame_ui::view::ViewKind,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    ctx: Option<&'a PaintContext<'a>>,
    node: &'a PaintedNode,
    wireframe: bool,
}

fn paint_kind(args: PaintKindArgs<'_>) -> bool {
    let PaintKindArgs {
        svg,
        kind,
        x,
        y,
        w,
        h,
        ctx,
        node,
        wireframe,
    } = args;
    use ame_ui::view::ViewKind;
    match kind {
        ViewKind::Card | ViewKind::CardStyled { .. } => {
            let (fill, stroke, stroke_width, rx) = match kind {
                ViewKind::CardStyled {
                    background_color,
                    border,
                    border_color,
                    border_width,
                    radius,
                    ..
                } => {
                    let fill = background_color.as_deref().unwrap_or("none");
                    let width = border_width.unwrap_or(1.0).clamp(0.0, 32.0);
                    let stroke = match (border, border_color.as_deref()) {
                        (Some(true), Some(color)) | (None, Some(color)) if width > 0.0 => {
                            Some(color)
                        }
                        _ => None,
                    };
                    let rx = radius.unwrap_or(0.0);
                    (fill, stroke, width, rx)
                }
                _ => ("none", None, 1.0, 0.0),
            };
            let escaped_fill = escape_xml(fill);
            let _ = writeln!(
                svg,
                "  <rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" rx=\"{rx:.1}\" fill=\"{escaped_fill}\"{stroke}/>",
                stroke = match stroke {
                    Some(color) => format!(
                        " stroke=\"{}\" stroke-width=\"{stroke_width}\"",
                        escape_xml(color)
                    ),
                    None => String::new(),
                },
            );
            if wireframe || !is_container_debug_label(&node.label) {
                let label = escape_xml(&node.label);
                if !label.is_empty() {
                    let baseline = y + h / 2.0 + 4.0;
                    let _ = writeln!(
                        svg,
                        "  <text x=\"{x:.1}\" y=\"{baseline:.1}\" font-family=\"sans-serif\" font-size=\"11\" fill=\"#111827\">{label}</text>"
                    );
                }
            }
            true
        }
        ViewKind::Image { source, .. } => embed_image_href(svg, source, x, y, w, h),
        ViewKind::Svg { source, .. } => embed_image_href(svg, source, x, y, w, h),
        ViewKind::AssetImage {
            asset_id, revision, ..
        } => {
            let Some(ctx) = ctx else {
                return false;
            };
            let key = ame_ui::asset::AssetKey {
                id: asset_id.clone(),
                revision: *revision,
            };
            let href = ctx
                .assets
                .get(&key)
                .and_then(|result| result.as_ref().ok())
                .map(|data| {
                    use base64::Engine as _;
                    format!(
                        "data:{};base64,{}",
                        data.mime.as_str(),
                        base64::engine::general_purpose::STANDARD.encode(data.bytes.as_ref())
                    )
                });
            match href {
                Some(uri) => write_image(svg, &uri, x, y, w, h),
                None => {
                    let _ = writeln!(
                        svg,
                        "  <rect x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" fill=\"#f3f4f6\" stroke=\"#9AA5B1\" stroke-width=\"0.5\"/>",
                    );
                    true
                }
            }
        }
        _ => false,
    }
}

fn embed_image_href(svg: &mut String, source: &str, x: f32, y: f32, w: f32, h: f32) -> bool {
    let href = if source.starts_with("data:")
        || source.starts_with("http://")
        || source.starts_with("https://")
        || source.starts_with("file://")
    {
        source.to_owned()
    } else if source.starts_with('<') && source.contains("</svg>") {
        use base64::Engine as _;
        format!(
            "data:image/svg+xml;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(source.as_bytes())
        )
    } else {
        return false;
    };
    write_image(svg, &href, x, y, w, h)
}

fn write_image(svg: &mut String, href: &str, x: f32, y: f32, w: f32, h: f32) -> bool {
    let _ = writeln!(
        svg,
        "  <image x=\"{x:.1}\" y=\"{y:.1}\" width=\"{w:.1}\" height=\"{h:.1}\" href=\"{}\" xlink:href=\"{}\" preserveAspectRatio=\"xMidYMid meet\"/>",
        escape_xml(href),
        escape_xml(href),
    );
    true
}

fn is_container_debug_label(label: &str) -> bool {
    matches!(
        label,
        "Stack"
            | "HStack"
            | "VStack"
            | "ZStack"
            | "Grow"
            | "Padding"
            | "Card"
            | "Conditional"
            | "Spacer"
            | "ScrollView"
            | "Frame"
            | "RelativeFrame"
            | "Overlay"
    )
}

pub(crate) fn escape_xml(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::ViewId;

    fn node(label: &str) -> PaintedNode {
        PaintedNode {
            id: ViewId(1),
            bounds: [10.0, 20.0, 120.5, 30.0],
            label: label.to_owned(),
        }
    }

    #[test]
    fn escapes_xml_entities() {
        let svg =
            render_painted_svg_with_context(&[node("a & <b> \"c\" 'd'")], 640, 480, None, false);
        assert!(svg.contains("a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;"));
        assert!(!svg.contains("<b>"));
        assert!(svg.contains("&amp;"));
    }

    #[test]
    fn renders_rects_and_text() {
        let svg = render_painted_svg_with_context(&[node("Save")], 640, 480, None, false);
        assert!(svg.contains("viewBox=\"0 0 640 480\""));
        assert!(svg.contains("width=\"120.5\""));
        assert!(svg.contains(">Save</text>"));
        assert!(svg.contains("rect"));
    }

    #[test]
    fn empty_label_skips_text_element() {
        let svg = render_painted_svg_with_context(&[node("")], 640, 480, None, false);
        assert!(!svg.contains("<text"));
    }

    #[test]
    fn card_styled_escapes_fill_and_stroke_attributes() {
        let mut svg = String::new();
        let kind = ame_ui::view::ViewKind::CardStyled {
            padding: None,
            spacing: None,
            hover_color: None,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength: None,
            hover_scale: None,
            background_color: Some("red\" onclick=\"alert(1)".to_owned()),
            border_color: Some("blue<bad>".to_owned()),
            radius: Some(4.0),
            corner_radii: None,
            border: Some(true),
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        };
        assert!(paint_kind(PaintKindArgs {
            svg: &mut svg,
            kind: &kind,
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 50.0,
            ctx: None,
            node: &node("Card"),
            wireframe: false,
        }));
        assert!(svg.contains("fill=\"red&quot; onclick=&quot;alert(1)\""));
        assert!(svg.contains("stroke=\"blue&lt;bad&gt;\""));
    }

    #[test]
    fn svg_viewport_validation_rejects_zero_and_oversized_dimensions() {
        assert!(validate_svg_viewport(1280, 800).is_ok());
        assert!(validate_svg_viewport(0, 800).is_err());
        assert!(validate_svg_viewport(1280, 0).is_err());
        assert!(validate_svg_viewport(32_769, 800).is_err());
        assert!(validate_svg_viewport(800, 32_769).is_err());
    }

    #[test]
    fn hides_container_debug_labels_by_default_and_shows_with_wireframe() {
        let nodes = [
            node("Stack"),
            node("Padding"),
            node("Grow"),
            node("Card"),
            node("GitHub"),
        ];
        let default_svg = render_painted_svg_with_context(&nodes, 390, 844, None, false);
        assert!(!default_svg.contains(">Stack</text>"));
        assert!(!default_svg.contains(">Padding</text>"));
        assert!(!default_svg.contains(">Grow</text>"));
        assert!(!default_svg.contains(">Card</text>"));
        assert!(default_svg.contains(">GitHub</text>"));

        let wireframe_svg = render_painted_svg_with_context(&nodes, 390, 844, None, true);
        assert!(wireframe_svg.contains(">Stack</text>"));
        assert!(wireframe_svg.contains(">Card</text>"));
        assert!(wireframe_svg.contains(">GitHub</text>"));
    }
}
