use super::super::*;
use super::tracking_px_to_em;
use cosmic_text::{
    Attrs, Ellipsize, Family, FeatureTag, FontFeatures, Metrics, Style as TextStyle,
    UnderlineStyle, Weight,
};

pub(super) fn build_plain_text_cache_signature(
    text: &str,
    letter_spacing_milli: Option<i16>,
    font_family: Option<&str>,
    ellipsize: Option<Ellipsize>,
) -> String {
    use std::fmt::Write as _;
    let mut signature = String::with_capacity(text.len() + 48);
    signature.push_str(text);
    if let Some(milli) = letter_spacing_milli {
        let _ = write!(signature, "|milli:{milli},");
    }
    if let Some(font) = font_family {
        signature.push_str("|font:");
        signature.push_str(font);
    }
    if let Some(ellipsize) = ellipsize {
        let _ = write!(signature, "|ellipsize:{ellipsize:?}");
    }
    signature
}

pub(super) fn build_text_cache_signature(
    spans: &[TextSpan],
    font_family: Option<&str>,
    theme: Option<&Theme>,
    ellipsize: Option<Ellipsize>,
    paint: Option<&crate::text_style::TextPaintStyle>,
) -> String {
    let mut signature = markdown_cache_signature(spans);
    // `markdown_cache_signature` only keys whole-pixel tracking. Milli
    // tracking must also split both the raster and the shaping buffer, or
    // two spans differing only by -0.6px would reuse the first one's ink.
    use std::fmt::Write as _;
    if spans.iter().any(|span| span.letter_spacing_milli.is_some()) {
        signature.push_str("|milli:");
        for span in spans {
            let _ = write!(signature, "{},", span.letter_spacing_milli.unwrap_or(0));
        }
    }
    if spans.iter().any(|span| span.color.is_some()) {
        signature.push_str("|color:");
        for span in spans {
            signature.push_str(span.color.as_deref().unwrap_or(""));
            signature.push(',');
        }
    }
    if let Some(font) = font_family {
        signature.push_str("|font:");
        signature.push_str(font);
    }
    if let Some(theme) = theme {
        let accent = theme.accent.to_rgba8();
        let secondary = theme.secondary_text.to_rgba8();
        let _ = write!(
            signature,
            "|theme:{},{},{},{}:{},{},{},{}",
            accent.r,
            accent.g,
            accent.b,
            accent.a,
            secondary.r,
            secondary.g,
            secondary.b,
            secondary.a,
        );
    }
    if let Some(ellipsize) = ellipsize {
        // Text raster cache entries must distinguish clipping from each
        // ellipsis mode; otherwise a prior plain draw can hide the mode change.
        let _ = write!(signature, "|ellipsize:{ellipsize:?}");
    }
    if let Some(paint) = paint.filter(|paint| paint.is_active()) {
        // REQ-457: a gradient/stroke/shadow draw must never reuse a plain
        // raster (or a differently-styled one) from the cache.
        signature.push_str(&paint.cache_signature());
    }
    signature
}

pub(super) fn attrs_for_span<'a>(
    span: &'a TextSpan,
    fallback_family: Option<&'a str>,
    theme: Option<&Theme>,
    scale_factor: f32,
    font_size: f32,
) -> Attrs<'a> {
    // Whole-pixel tracking keeps priority so existing trees shape
    // byte-for-byte; otherwise fall back to sub-pixel milli tracking.
    let spacing_px = span
        .letter_spacing
        .map(|v| v as f32)
        .or_else(|| span.letter_spacing_milli.map(|v| v as f32 / 1000.0))
        .unwrap_or(0.0)
        * scale_factor;
    let role_font_size = span.role.map(|role| match role {
        TextRole::Title => theme.map_or(font_size, |theme| theme.title_font_size * scale_factor),
        TextRole::Caption => {
            theme.map_or(font_size, |theme| theme.caption_font_size * scale_factor)
        }
        TextRole::Body | TextRole::Low | TextRole::Accent => font_size,
    });
    let run_font_size = role_font_size.unwrap_or(font_size)
        * f32::from(span.font_scale_per_mille.unwrap_or(1000))
        / 1000.0;
    let mut attrs = ui_font_attrs_with(span.font_family.as_deref().or(fallback_family))
        .letter_spacing(tracking_px_to_em(spacing_px, run_font_size));
    // REQ-442: pass `tnum` through to the shaper so a font that exposes
    // the feature paints equal-advance digits. Width normalization in
    // the measure path keeps columns stable even when it does not.
    // Residual: variable-font axes (`wght` / `wdth`) are not exposed by
    // this span API, so continuous axis interpolation is not wired;
    // `font_feature` is an OpenType feature tag, not an axis setter.
    if span.font_feature.as_deref() == Some("tnum") {
        let mut features = FontFeatures::new();
        features.enable(FeatureTag::new(b"tnum"));
        attrs = attrs.font_features(features);
    }
    if span.role.is_some() || span.font_scale_per_mille.is_some() {
        // Scale glyphs per script while retaining the shared line box,
        // so mixed Latin/CJK runs stay baseline-aligned.
        attrs = attrs.metrics(Metrics::new(
            run_font_size,
            role_font_size.unwrap_or(font_size) * 1.35,
        ));
    }
    if let (Some(role), Some(theme)) = (span.role, theme) {
        let color = match role {
            TextRole::Body | TextRole::Title => theme.text,
            TextRole::Caption => theme.secondary_text,
            TextRole::Low => theme.placeholder_text,
            TextRole::Accent => theme.accent,
        }
        .to_rgba8();
        attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
    }
    if let Some([r, g, b, a]) = span.color.as_deref().and_then(parse_span_hex_color) {
        attrs = attrs.color(TextColor::rgba(r, g, b, a));
    }
    match span.style {
        TextSpanStyle::Plain => {}
        TextSpanStyle::Medium => attrs = attrs.weight(Weight::MEDIUM),
        TextSpanStyle::Semibold => attrs = attrs.weight(Weight::SEMIBOLD),
        TextSpanStyle::Strong => attrs = attrs.weight(Weight::BOLD),
        TextSpanStyle::Emphasis => attrs = attrs.style(TextStyle::Italic),
        TextSpanStyle::Underline => attrs = attrs.underline(UnderlineStyle::Single),
        TextSpanStyle::EmphasisUnderline => {
            attrs = attrs
                .style(TextStyle::Italic)
                .underline(UnderlineStyle::Single)
        }
        TextSpanStyle::Code => attrs = attrs.family(Family::Monospace),
        TextSpanStyle::Link => {
            if let Some(theme) = theme {
                let color = theme.accent.to_rgba8();
                attrs = attrs
                    .color(TextColor::rgba(color.r, color.g, color.b, color.a))
                    .underline(UnderlineStyle::Single);
            } else {
                attrs = attrs.underline(UnderlineStyle::Single);
            }
        }
    }
    if span.style == TextSpanStyle::Code
        && let Some(theme) = theme
    {
        let color = theme.secondary_text.to_rgba8();
        attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
    }
    attrs
}

fn parse_span_hex_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    match hex.len() {
        6 => Some([
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            255,
        ]),
        8 => Some([
            u8::from_str_radix(&hex[0..2], 16).ok()?,
            u8::from_str_radix(&hex[2..4], 16).ok()?,
            u8::from_str_radix(&hex[4..6], 16).ok()?,
            u8::from_str_radix(&hex[6..8], 16).ok()?,
        ]),
        _ => None,
    }
}
