//! `amec svg` — vector snapshot of a .ame app's painted nodes.
//!
//! The command reuses the headless harness (same paint walk as the window and
//! accessibility paths) and serializes every painted node as an SVG rect, and
//! every text label as an SVG `<text>`. Intended for documentation, design
//! reviews, and diffing snapshots between commits without a GPU.

use ame_ui::app::Viewport;
use ame_ui::lang::AmeRuntime;
use ame_ui::testing::{PaintedNode, UiTestHarness};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;

pub(super) fn usage() -> &'static str {
    "usage: amec svg FILE.ame [--output PATH] [--width PX --height PX] [--viewport WIDTHxHEIGHT]

Renders the app's painted nodes as an SVG vector snapshot.

  --output PATH          write the SVG to PATH instead of stdout
  --width PX --height PX logical viewport size (default 1280x800)
  --viewport WIDTHxHEIGHT    same as --width x --height"
}

pub(super) fn run(
    _path: String,
    runtime: AmeRuntime,
    arguments: Vec<String>,
) -> Result<(), String> {
    let mut width: u32 = 1280;
    let mut height: u32 = 800;
    let mut output: Option<PathBuf> = None;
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
            other => return Err(format!("unknown svg option `{other}`; use --help")),
        }
    }
    if width == 0 || height == 0 {
        return Err("--width/--height must be greater than zero".to_owned());
    }

    let viewport = Viewport { width, height };
    let mut harness = UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0)
        .map_err(|error| error.to_string())?;
    let nodes = harness.painted_nodes().map_err(|error| error.to_string())?;
    let svg = render_painted_svg(&nodes, width, height);

    match &output {
        Some(path) => fs::write(path, &svg)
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

/// Pure rendering helper — testable without a runtime.
pub(super) fn render_painted_svg(nodes: &[PaintedNode], width: u32, height: u32) -> String {
    let mut svg = String::with_capacity(nodes.len() * 256 + 512);
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{width}\" height=\"{height}\" viewBox=\"0 0 {width} {height}\">"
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

fn escape_xml(input: &str) -> String {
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
        let svg = render_painted_svg(&[node("a & <b> \"c\" 'd'")], 640, 480);
        assert!(svg.contains("a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;"));
        assert!(!svg.contains("<b>"));
        assert!(svg.contains("&amp;"));
    }

    #[test]
    fn renders_rects_and_text() {
        let svg = render_painted_svg(&[node("Save")], 640, 480);
        assert!(svg.contains("viewBox=\"0 0 640 480\""));
        assert!(svg.contains("width=\"120.5\""));
        assert!(svg.contains(">Save</text>"));
        assert!(svg.contains("rect"));
    }

    #[test]
    fn empty_label_skips_text_element() {
        let svg = render_painted_svg(&[node("")], 640, 480);
        assert!(!svg.contains("<text"));
    }
}
