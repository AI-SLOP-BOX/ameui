//! Text, raster, and retained-scene cache records used by WidgetRenderer.

use super::*;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct TextImageKey {
    pub(super) text: String,
    pub(super) font_size: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) color: [u8; 4],
    pub(super) wrap: u8,
    pub(super) alignment: u8,
    pub(super) scroll_line: usize,
    pub(super) scroll_vertical: u32,
    pub(super) scroll_horizontal: u32,
}

pub(super) fn markdown_plain_text(spans: &[TextSpan]) -> String {
    spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
}

pub(super) fn markdown_cache_signature(spans: &[TextSpan]) -> String {
    if spans
        .iter()
        .all(|span| {
            span.style == TextSpanStyle::Plain
                && span.target.is_none()
                && span.letter_spacing.is_none()
                && span.font_family.is_none()
        })
    {
        markdown_plain_text(spans)
    } else {
        format!(
            "markdown:{}",
            serde_json::to_string(spans).unwrap_or_else(|_| markdown_plain_text(spans))
        )
    }
}

pub(super) fn markdown_render_cache_signature(
    spans: &[TextSpan],
    font_family: Option<&str>,
    layout_direction: crate::app::LayoutDirection,
    theme: Option<&Theme>,
) -> String {
    let mut signature = markdown_cache_signature(spans);
    if let Some(font) = font_family {
        signature.push_str("|font:");
        signature.push_str(font);
    }
    signature.push_str(match layout_direction {
        crate::app::LayoutDirection::LeftToRight => "|dir:ltr",
        crate::app::LayoutDirection::RightToLeft => "|dir:rtl",
    });
    if let Some(theme) = theme {
        let accent = theme.accent.to_rgba8();
        let secondary = theme.secondary_text.to_rgba8();
        signature.push_str(&format!(
            "|theme:{},{},{},{}:{},{},{},{}",
            accent.r,
            accent.g,
            accent.b,
            accent.a,
            secondary.r,
            secondary.g,
            secondary.b,
            secondary.a,
        ));
    }
    signature
}

#[derive(Clone)]
pub(super) struct TextFieldBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) value: String,
    pub(super) password: bool,
    pub(super) masked: bool,
    pub(super) clear_button_bounds: Option<[f32; 4]>,
    pub(super) reveal_button_bounds: Option<[f32; 4]>,
    pub(super) multiline: bool,
    pub(super) editable: bool,
    pub(super) editor: State<TextEditorState>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    /// Editable text viewport after prefix/suffix/clear affordances are reserved.
    /// Pointer mapping and native IME placement must use the same origin as paint.
    pub(super) content_x: f32,
    pub(super) content_width: f32,
    /// Untransformed field box and paint transform are kept separately because
    /// hit testing rewrites `x/y/width/height` to an axis-aligned transformed
    /// rectangle; the native IME caret needs the actual transformed caret point.
    pub(super) ime_bounds: [f32; 4],
    pub(super) ime_transform: Affine,
    pub(super) clips: Vec<ClipBounds>,
}

pub(super) struct NodeSceneCacheEntry {
    pub(super) node: ViewNode,
    pub(super) parent_origin: (u32, u32),
    pub(super) size: (u32, u32),
    pub(super) theme: Theme,
    pub(super) scale_bits: u32,
    pub(super) scene: Scene,
}

pub(super) struct RepaintFlashRegion {
    pub(super) bounds: [f32; 4],
    pub(super) started: Instant,
}
