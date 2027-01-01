use super::super::*;
use parley::style::{
    FontFamily, FontFeature, FontFeatures, FontStyle, FontWeight, GenericFamily, LineHeight,
    StyleProperty,
};
use std::borrow::Cow;
use std::ops::Range;

pub(super) fn build_plain_text_cache_signature(
    text: &str,
    letter_spacing_milli: Option<i32>,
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
        let role_colors = [
            theme.text,
            theme.secondary_text,
            theme.placeholder_text,
            theme.accent,
        ]
        .map(|color| color.to_rgba8());
        signature.push_str("|theme:");
        for color in role_colors {
            let _ = write!(
                signature,
                "{},{},{},{};",
                color.r, color.g, color.b, color.a
            );
        }
        let _ = write!(
            signature,
            "|role_fs:{},{}",
            theme.title_font_size.to_bits(),
            theme.caption_font_size.to_bits(),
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

pub(super) struct SpanStyleContext<'a> {
    pub(super) fallback_family: Option<&'a str>,
    pub(super) theme: Option<&'a Theme>,
    pub(super) default_rgba: [u8; 4],
    pub(super) scale_factor: f32,
    pub(super) font_size: f32,
    pub(super) line_height: f32,
}

pub(super) fn push_span_styles<'a>(
    builder: &mut parley::RangedBuilder<'a, [u8; 4]>,
    range: Range<usize>,
    span: &'a TextSpan,
    ctx: &SpanStyleContext<'a>,
) {
    let SpanStyleContext {
        fallback_family,
        theme,
        default_rgba,
        scale_factor,
        font_size,
        line_height,
    } = *ctx;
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

    if span.style == TextSpanStyle::Code {
        builder.push(
            StyleProperty::FontFamily(FontFamily::Single(parley::FontFamilyName::Generic(
                GenericFamily::Monospace,
            ))),
            range.clone(),
        );
    } else if let Some(family) = span.font_family.as_deref().or(fallback_family) {
        builder.push(
            StyleProperty::FontFamily(FontFamily::named(family)),
            range.clone(),
        );
    }

    if spacing_px != 0.0 {
        builder.push(StyleProperty::LetterSpacing(spacing_px), range.clone());
    }

    let use_tabular_nums = span.font_feature.as_deref() == Some("tnum")
        || crate::widgets::optical_typography::looks_like_numeric_readout(&span.text);
    if use_tabular_nums {
        const TNUM_FEATURES: &[FontFeature] = &[
            FontFeature::new(parley::setting::Tag::from_bytes(*b"tnum"), 1),
            FontFeature::new(parley::setting::Tag::from_bytes(*b"lnum"), 1),
        ];
        builder.push(
            StyleProperty::FontFeatures(FontFeatures::List(Cow::Borrowed(TNUM_FEATURES))),
            range.clone(),
        );
    }

    if span.role.is_some() || span.font_scale_per_mille.is_some() {
        builder.push(StyleProperty::FontSize(run_font_size), range.clone());
        let script = crate::widgets::optical_typography::script_profile(&span.text);
        let lh_mult = crate::widgets::optical_typography::optical_line_height_multiplier(script);
        let lh = role_font_size.map_or(line_height, |rs| rs * lh_mult);
        builder.push(
            StyleProperty::LineHeight(LineHeight::Absolute(lh)),
            range.clone(),
        );
    }

    let mut rgba = default_rgba;
    if let (Some(role), Some(theme)) = (span.role, theme) {
        let color = match role {
            TextRole::Body | TextRole::Title => theme.text,
            TextRole::Caption => theme.secondary_text,
            TextRole::Low => theme.placeholder_text,
            TextRole::Accent => theme.accent,
        }
        .to_rgba8();
        rgba = [color.r, color.g, color.b, color.a];
    }
    if let Some(parsed) = span.color.as_deref().and_then(parse_span_hex_color) {
        rgba = parsed;
    }

    match span.style {
        TextSpanStyle::Plain => {}
        TextSpanStyle::Medium => {
            builder.push(
                StyleProperty::FontWeight(FontWeight::new(500.0)),
                range.clone(),
            );
        }
        TextSpanStyle::Semibold => {
            builder.push(
                StyleProperty::FontWeight(FontWeight::new(600.0)),
                range.clone(),
            );
        }
        TextSpanStyle::Strong => {
            builder.push(
                StyleProperty::FontWeight(FontWeight::new(700.0)),
                range.clone(),
            );
        }
        TextSpanStyle::Emphasis => {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
        }
        TextSpanStyle::Underline => {
            builder.push(StyleProperty::Underline(true), range.clone());
        }
        TextSpanStyle::EmphasisUnderline => {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
            builder.push(StyleProperty::Underline(true), range.clone());
        }
        TextSpanStyle::Code => {
            if let Some(theme) = theme {
                let color = theme.secondary_text.to_rgba8();
                rgba = [color.r, color.g, color.b, color.a];
            }
        }
        TextSpanStyle::Link => {
            if let Some(theme) = theme {
                let color = theme.accent.to_rgba8();
                rgba = [color.r, color.g, color.b, color.a];
            }
            builder.push(StyleProperty::Underline(true), range.clone());
        }
    }

    builder.push(StyleProperty::Brush(rgba), range);
}

fn parse_span_hex_color(value: &str) -> Option<[u8; 4]> {
    let hex = value.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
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

#[cfg(test)]
mod theme_signature_tests {
    use super::*;

    fn plain_span(role: TextRole) -> TextSpan {
        TextSpan {
            text: "hello".to_owned(),
            style: TextSpanStyle::Plain,
            role: Some(role),
            target: None,
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }
    }

    fn signature(spans: &[TextSpan], theme: &Theme) -> String {
        build_text_cache_signature(spans, None, Some(theme), None, None)
    }

    #[test]
    fn theme_role_colors_and_font_sizes_split_the_text_cache_signature() {
        let span = [plain_span(TextRole::Low)];
        let base = Theme::light();
        let base_sig = signature(&span, &base);

        let mut low_color = Theme::light();
        low_color.placeholder_text = vello::peniko::Color::from_rgb8(1, 2, 3);
        assert_ne!(
            base_sig,
            signature(&span, &low_color),
            "placeholder_text paints TextRole::Low spans and must split the raster cache"
        );

        let mut body_color = Theme::light();
        body_color.text = vello::peniko::Color::from_rgb8(4, 5, 6);
        assert_ne!(
            base_sig,
            signature(&span, &body_color),
            "text paints TextRole::Body/Title spans and must split the raster cache"
        );

        let caption = [plain_span(TextRole::Caption)];
        let mut caption_size = Theme::light();
        caption_size.caption_font_size = 22.0;
        assert_ne!(
            signature(&caption, &Theme::light()),
            signature(&caption, &caption_size),
            "caption_font_size changes role glyph size and must split the raster cache"
        );

        let title = [plain_span(TextRole::Title)];
        let mut title_size = Theme::light();
        title_size.title_font_size = 34.0;
        assert_ne!(
            signature(&title, &Theme::light()),
            signature(&title, &title_size),
            "title_font_size changes role glyph size and must split the raster cache"
        );
    }
}
