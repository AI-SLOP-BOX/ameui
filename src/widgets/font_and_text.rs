use super::*;

#[cfg(target_os = "macos")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Hiragino Sans";
#[cfg(target_os = "windows")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Yu Gothic UI";
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Noto Sans CJK JP";

pub const UI_FONT_FAMILY: &str = DEFAULT_UI_FONT_FAMILY;

/// Picks the best available Japanese-capable sans-serif family from a `fontdb::Database`:
/// macOS prefers Hiragino Sans; all other platforms search Noto Sans first.
#[cfg(feature = "svg")]
pub(crate) fn resolve_ui_font_family_in_usvg(db: &resvg::usvg::fontdb::Database) -> &'static str {
    #[cfg(target_os = "macos")]
    let candidates: &[&str] = &[
        "Hiragino Sans",
        "Hiragino Kaku Gothic ProN",
        "Noto Sans CJK JP",
        "Noto Sans",
    ];
    #[cfg(target_os = "windows")]
    let candidates: &[&str] = &[
        "Yu Gothic UI",
        "Meiryo",
        "Segoe UI",
        "Noto Sans CJK JP",
        "Noto Sans JP",
        "Noto Sans",
    ];
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let candidates: &[&str] = &[
        "Noto Sans CJK JP",
        "Noto Sans JP",
        "Noto Sans",
        "Yu Gothic UI",
    ];

    for candidate in candidates {
        if db.faces().any(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(candidate))
        }) {
            return candidate;
        }
    }
    DEFAULT_UI_FONT_FAMILY
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamilyName<'a> {
    Name(&'a str),
    SansSerif,
    Serif,
    Monospace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiFontAttrs<'a> {
    pub family: FontFamilyName<'a>,
}

/// Returns UI font attributes for the system default UI font family.
pub fn ui_font_attrs() -> UiFontAttrs<'static> {
    UiFontAttrs {
        family: FontFamilyName::Name(DEFAULT_UI_FONT_FAMILY),
    }
}

pub(crate) fn ui_font_attrs_with(custom_font: Option<&str>) -> UiFontAttrs<'_> {
    UiFontAttrs {
        family: FontFamilyName::Name(custom_font.unwrap_or(DEFAULT_UI_FONT_FAMILY)),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Wrap {
    None,
    Glyph,
    Word,
    #[default]
    WordOrGlyph,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum EllipsizeHeightLimit {
    Lines(usize),
    Height(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ellipsize {
    #[allow(dead_code)]
    None,
    End(EllipsizeHeightLimit),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Scroll {
    pub line: usize,
    pub vertical: f32,
    pub horizontal: f32,
}

impl Scroll {
    pub(crate) fn new(line: usize, vertical: f32, horizontal: f32) -> Self {
        Self {
            line,
            vertical,
            horizontal,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum Affinity {
    #[default]
    Before,
    After,
}

impl Affinity {
    pub(crate) fn to_parley(self) -> parley::Affinity {
        match self {
            Self::Before => parley::Affinity::Downstream,
            Self::After => parley::Affinity::Upstream,
        }
    }

    pub(crate) fn from_parley(affinity: parley::Affinity) -> Self {
        match affinity {
            parley::Affinity::Downstream => Self::Before,
            parley::Affinity::Upstream => Self::After,
        }
    }
}

pub(crate) struct ParleyTextCacheEntry {
    pub(crate) layout: parley::Layout<[u8; 4]>,
    pub(crate) max_lines: Option<usize>,
}

pub(super) fn finite_scroll_offset(offset: f32, max_offset: f32) -> f32 {
    if offset.is_finite() {
        offset.clamp(0.0, max_offset.max(0.0))
    } else {
        0.0
    }
}
pub(super) fn elastic_overscroll(displacement: f32, viewport_extent: f32) -> f32 {
    overscroll::rubber_band_offset(
        displacement,
        viewport_extent,
        overscroll::RUBBER_BAND_RESISTANCE,
    )
}
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TextMeasureKey(pub(crate) String, pub(crate) u32, pub(crate) u128);

pub(crate) trait MeasureKeyLookup {
    fn as_parts(&self) -> (&str, u32, u128);
}

impl MeasureKeyLookup for TextMeasureKey {
    fn as_parts(&self) -> (&str, u32, u128) {
        (&self.0, self.1, self.2)
    }
}

impl MeasureKeyLookup for (&str, u32, u128) {
    fn as_parts(&self) -> (&str, u32, u128) {
        (self.0, self.1, self.2)
    }
}

impl<'a> std::borrow::Borrow<dyn MeasureKeyLookup + 'a> for TextMeasureKey {
    fn borrow(&self) -> &(dyn MeasureKeyLookup + 'a) {
        self
    }
}

impl PartialEq for dyn MeasureKeyLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_parts() == other.as_parts()
    }
}

impl Eq for dyn MeasureKeyLookup + '_ {}

impl std::hash::Hash for dyn MeasureKeyLookup + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_parts().hash(state);
    }
}

pub(super) fn text_measurement_entry_bytes(key: &TextMeasureKey) -> usize {
    key.0
        .len()
        .saturating_add(std::mem::size_of::<(f32, f32)>())
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct TextImageKey {
    pub(super) text: String,
    pub(super) font_size: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) color: [u8; 4],
    pub(super) wrap: u8,
    pub(super) scroll_line: usize,
    pub(super) scroll_vertical: u32,
    pub(super) scroll_horizontal: u32,
}

pub(super) trait TextImageKeyLookup {
    fn as_parts(&self) -> (&str, u32, u32, u32, [u8; 4], u8, usize, u32, u32);
}

pub(super) struct TextImageKeyRef<'a> {
    pub(super) text: &'a str,
    pub(super) font_size: u32,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) color: [u8; 4],
    pub(super) wrap: u8,
    pub(super) scroll_line: usize,
    pub(super) scroll_vertical: u32,
    pub(super) scroll_horizontal: u32,
}

impl TextImageKeyLookup for TextImageKey {
    fn as_parts(&self) -> (&str, u32, u32, u32, [u8; 4], u8, usize, u32, u32) {
        (
            &self.text,
            self.font_size,
            self.width,
            self.height,
            self.color,
            self.wrap,
            self.scroll_line,
            self.scroll_vertical,
            self.scroll_horizontal,
        )
    }
}

impl TextImageKeyLookup for TextImageKeyRef<'_> {
    fn as_parts(&self) -> (&str, u32, u32, u32, [u8; 4], u8, usize, u32, u32) {
        (
            self.text,
            self.font_size,
            self.width,
            self.height,
            self.color,
            self.wrap,
            self.scroll_line,
            self.scroll_vertical,
            self.scroll_horizontal,
        )
    }
}

impl<'a> std::borrow::Borrow<dyn TextImageKeyLookup + 'a> for TextImageKey {
    fn borrow(&self) -> &(dyn TextImageKeyLookup + 'a) {
        self
    }
}

impl PartialEq for dyn TextImageKeyLookup + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.as_parts() == other.as_parts()
    }
}

impl Eq for dyn TextImageKeyLookup + '_ {}

impl std::hash::Hash for dyn TextImageKeyLookup + '_ {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_parts().hash(state);
    }
}

pub(super) fn markdown_plain_text(spans: &[TextSpan]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

pub(super) fn script_bucket(
    script: Script,
    japanese_context: bool,
) -> Option<crate::font::FontScript> {
    use crate::font::FontScript;
    Some(match script {
        Script::Latin => FontScript::Latin,
        Script::Hiragana | Script::Katakana => FontScript::Japanese,
        Script::Han => {
            if japanese_context {
                FontScript::Japanese
            } else {
                FontScript::Chinese
            }
        }
        Script::Hangul => FontScript::Korean,
        Script::Arabic => FontScript::Arabic,
        Script::Hebrew => FontScript::Hebrew,
        Script::Cyrillic => FontScript::Cyrillic,
        Script::Greek => FontScript::Greek,
        Script::Devanagari => FontScript::Devanagari,
        Script::Thai => FontScript::Thai,
        Script::Common | Script::Inherited | Script::Unknown => return None,
        _ => return None,
    })
}

pub(super) fn font_profile_spans(
    spans: &[TextSpan],
    profile: &crate::font::FontProfile,
) -> Vec<TextSpan> {
    // Han is shared by Japanese and Chinese; kana in the same text run is a
    // deterministic signal that the run should use its Japanese Han face.
    let japanese_context = spans
        .iter()
        .flat_map(|span| span.text.chars())
        .any(|ch| matches!(ch.script(), Script::Hiragana | Script::Katakana));
    let mut output = Vec::new();
    for span in spans {
        let mut previous_key: Option<(Option<String>, u16)> = None;
        let mut run = String::new();
        let mut last_script = None;
        let flush =
            |run: &mut String, key: &Option<(Option<String>, u16)>, output: &mut Vec<TextSpan>| {
                if run.is_empty() {
                    return;
                }
                let Some((family, scale)) = key.as_ref() else {
                    return;
                };
                let mut styled = span.clone();
                styled.text = std::mem::take(run);
                styled.font_family.clone_from(family);
                styled.font_scale_per_mille = (*scale != 1000).then_some(*scale);
                output.push(styled);
            };
        for ch in span.text.chars() {
            let bucket = script_bucket(ch.script(), japanese_context).or(last_script);
            if let Some(strong) = script_bucket(ch.script(), japanese_context) {
                last_script = Some(strong);
            }
            let face = bucket.and_then(|script| profile.scripts.get(&script));
            let key = if span.font_family.is_some() {
                (
                    span.font_family.clone(),
                    span.font_scale_per_mille.unwrap_or(1000),
                )
            } else if let Some(face) = face {
                (Some(face.family.clone()), face.height_per_mille)
            } else {
                (None, span.font_scale_per_mille.unwrap_or(1000))
            };
            if previous_key.as_ref() != Some(&key) {
                flush(&mut run, &previous_key, &mut output);
                previous_key = Some(key);
            }
            run.push(ch);
        }
        flush(&mut run, &previous_key, &mut output);
    }
    output
}

pub(super) fn markdown_cache_signature(spans: &[TextSpan]) -> String {
    // Keep the text-only fast path limited to runs whose shaping metrics are
    // entirely the platform default; explicit family/spacing must key caches.
    if spans.iter().all(|span| {
        span.style == TextSpanStyle::Plain
            && span.role.is_none()
            && span.target.is_none()
            && span.letter_spacing.is_none()
            && span.font_family.is_none()
            && span.font_scale_per_mille.is_none()
            && span.font_feature.is_none()
    }) {
        markdown_plain_text(spans)
    } else {
        format!(
            "markdown:{}",
            serde_json::to_string(spans).unwrap_or_else(|_| markdown_plain_text(spans))
        )
    }
}
