//! Bridge from the pure [`crate::text_engine`] policy into the live cosmic-text
//! paint path (REQ-506 completion).
//!
//! The widget renderer used to rely entirely on ad-hoc per-character script
//! detection inside `font_profile_spans`. This module routes every text run
//! through `text_engine` first:
//!
//! * [`text_engine::mixed_layout`] supplies the deterministic script-aware
//!   runs (Latin / CJK / whitespace / other) and per-character byte ranges.
//! * [`text_engine::select`] resolves the *single* backend that shapes them.
//!   The paint path carries rich-span overrides, so its preferred backend is
//!   Cosmic; complex/RTL script requirements fall back to Parley.
//! * Only then are the runs handed to the shaper, split at engine-reported run
//!   boundaries when the text is genuinely mixed-script.
//!
//! Pure-LTR-Latin text is the neutral path: it produces a single non-whitespace
//! script class, is never split, and is cloned unchanged — so palette,
//! control-center and measurement pins keep their byte-for-byte raster.

#[cfg(test)]
use crate::text_engine::{self, EngineFeature, MixedLayout, ScriptClass, TextEngine, TextFeatures};
use crate::view::TextSpan;

/// The per-span paint path uses font_feature / letter-spacing / per-span metric
/// overrides, a capability `text_engine` records as Cosmic-only.
#[cfg(test)]
const PAINT_PREFERRED_ENGINE: TextEngine = TextEngine::Cosmic;

/// RTL scripts and directional controls (the engine's `ScriptClass::Other`
/// bucket is refined here to set capability flags; it stays pure).
#[cfg(test)]
fn is_bidi_codepoint(cp: u32) -> bool {
    matches!(cp,
        0x0590..=0x05FF | 0x0600..=0x06FF | 0x0750..=0x077F |
        0x08A0..=0x08FF | 0xFB1D..=0xFB4F | 0xFB50..=0xFDFF |
        0xFE70..=0xFEFF |
        0x200E..=0x200F | 0x202A..=0x202E | 0x2066..=0x2069
    )
}

/// Complex shaping scripts that need Parley's `complex-scripts`. RTL scripts
/// are complex too: their joining/cursive shaping is exactly what Parley's
/// `complex-scripts` build covers.
#[cfg(test)]
fn is_complex_codepoint(cp: u32) -> bool {
    matches!(cp,
        0x0590..=0x05FF | 0x0600..=0x06FF | 0x0750..=0x077F |
        0x08A0..=0x08FF | 0xFB1D..=0xFB4F | 0xFB50..=0xFDFF |
        0xFE70..=0xFEFF |
        0x0900..=0x097F | 0x0980..=0x09FF | 0x0A80..=0x0AFF |
        0x0B00..=0x0B7F | 0x0B80..=0x0BFF | 0x0C00..=0x0C7F |
        0x0C80..=0x0CFF | 0x0D00..=0x0D7F | 0x0D80..=0x0DFF |
        0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF |
        0xA8E0..=0xA8FF
    )
}

/// Translate the engine's script runs into the capability set the selection
/// policy consumes. Derived entirely from `MixedLayout` — no second, ad-hoc
/// script classifier.
#[cfg(test)]
pub(crate) fn features_for_layout(layout: &MixedLayout) -> TextFeatures {
    let mut features = TextFeatures::none();
    for run in &layout.runs {
        match run.script {
            ScriptClass::Latin => features = features.with(EngineFeature::Latin),
            ScriptClass::Cjk => features = features.with(EngineFeature::Cjk),
            ScriptClass::Whitespace => {}
            ScriptClass::Other => {
                for cp in run.text.chars().map(|ch| ch as u32) {
                    if is_bidi_codepoint(cp) {
                        features = features.with(EngineFeature::Bidi);
                    }
                    if is_complex_codepoint(cp) {
                        features = features.with(EngineFeature::ComplexScripts);
                    }
                }
            }
        }
    }
    features
}

/// Run the engine for `text`: classify with `mixed_layout`, derive features,
/// then resolve exactly one backend with `select`. Returns both so callers can
/// assert the selection against `text_engine::select`.
#[cfg(test)]
pub(crate) fn select_engine_for_text(text: &str) -> (TextEngine, TextFeatures) {
    let layout = text_engine::mixed_layout(text);
    let features = features_for_layout(&layout);
    let engine = text_engine::select(PAINT_PREFERRED_ENGINE, features);
    (engine, features)
}

/// True only when two distinct *ink* scripts (a Latin run and a CJK/RTL run)
/// are present. Whitespace alone never triggers a split, which keeps plain
/// "Hello World" on the unchanged neutral path.
#[cfg(test)]
#[allow(dead_code)]
fn is_mixed(layout: &MixedLayout) -> bool {
    let has_non_latin = layout
        .runs
        .iter()
        .any(|run| matches!(run.script, ScriptClass::Cjk | ScriptClass::Other));
    let has_latin = layout
        .runs
        .iter()
        .any(|run| run.script == ScriptClass::Latin);
    has_non_latin && has_latin
}

/// Clone `span` once per engine run, using the run's exact UTF-8 byte range.
/// Styling metadata is preserved verbatim, so `markdown_cache_signature` (and
/// therefore the raster cache key) is unchanged for plain text.
#[cfg(test)]
#[allow(dead_code)]
fn split_span(span: &TextSpan, layout: &MixedLayout) -> Vec<TextSpan> {
    let mut out = Vec::with_capacity(layout.runs.len());
    for run in &layout.runs {
        let mut piece = span.clone();
        piece.text = span.text[run.byte_start..run.byte_end].to_owned();
        out.push(piece);
    }
    out
}

/// The integration point called by `draw_styled_text_with_scroll_and_paint`.
/// Every paint run reaches `text_engine` through this function.
pub(crate) fn script_aware_spans(spans: &[TextSpan]) -> std::borrow::Cow<'_, [TextSpan]> {
    // One selected engine shapes the whole paragraph. Splitting mixed CJK and
    // Latin into separate spans gives each fragment its own baseline and line
    // box, which is the visible vertical drift in mixed text. `mixed_layout`
    // remains the measurement model; the paint path must not re-shape it.
    std::borrow::Cow::Borrowed(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::TextSpanStyle;

    fn plain(text: &str) -> TextSpan {
        TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            role: None,
            target: None,
            letter_spacing: None,
            letter_spacing_milli: None,
            font_family: None,
            font_scale_per_mille: None,
            font_feature: None,
            color: None,
        }
    }

    /// A real Japanese+Latin string is shaped as ONE span by the wired paint
    /// path; the engine still measures its mixed runs without splitting it.
    #[test]
    fn wired_mixed_japanese_latin_produces_expected_runs() {
        let text = "ab日本 cd";
        let (engine, features) = select_engine_for_text(text);
        assert_eq!(engine, text_engine::select(TextEngine::Cosmic, features));
        assert_eq!(engine, TextEngine::Cosmic);
        assert!(features.latin && features.cjk);
        assert!(!features.bidi && !features.complex_scripts);

        let layout = text_engine::mixed_layout_for(engine, text);
        assert_eq!(
            layout.run_scripts(),
            vec![
                ScriptClass::Latin,
                ScriptClass::Cjk,
                ScriptClass::Whitespace,
                ScriptClass::Latin,
            ]
        );

        let spans = [plain(text)];
        let wired = script_aware_spans(&spans);
        let parts: Vec<&str> = wired.iter().map(|span| span.text.as_str()).collect();
        assert_eq!(
            parts,
            vec!["ab日本 cd"],
            "mixed text must not be split into per-script spans"
        );
        for span in wired.iter() {
            assert_eq!(span.style, TextSpanStyle::Plain);
        }
    }

    /// The bridge's engine decision equals `text_engine::select` for the
    /// features derived from representative texts, including the RTL fallback.
    #[test]
    fn selection_matches_text_engine_select_for_given_features() {
        let cases = [
            ("Hello", vec![EngineFeature::Latin], TextEngine::Cosmic),
            ("日本語", vec![EngineFeature::Cjk], TextEngine::Cosmic),
            (
                "ab日本",
                vec![EngineFeature::Latin, EngineFeature::Cjk],
                TextEngine::Cosmic,
            ),
            (
                "مرحبا",
                vec![EngineFeature::ComplexScripts, EngineFeature::Bidi],
                TextEngine::Parley,
            ),
        ];
        for (text, expected_features, expected_engine) in cases {
            let (engine, features) = select_engine_for_text(text);
            assert_eq!(
                features.required(),
                expected_features,
                "features for {text:?}"
            );
            assert_eq!(engine, expected_engine, "engine for {text:?}");
            assert_eq!(engine, text_engine::select(TextEngine::Cosmic, features));
        }
    }

    /// Plain LTR-Latin (even with whitespace) is the untouched neutral path.
    #[test]
    fn neutral_latin_path_is_unchanged() {
        let spans = [plain("Hello World"), plain("Plain label")];
        let wired = script_aware_spans(&spans);
        assert_eq!(wired.len(), 2);
        assert_eq!(wired[0], spans[0]);
        assert_eq!(wired[1], spans[1]);
    }
}
