//! CJK/Latin optical typography alignment and `tabular-nums` detection (#616).
//!
//! Pure, deterministic helpers that compute optical line-height, subtle
//! CJK/Latin vertical baseline compensation, and whether a text readout should
//! enable OpenType tabular lining numerals (`tnum` + `lnum`) to prevent
//! horizontal jitter during live updates (timers, counters, percentages, KPIs).

#![cfg_attr(target_arch = "wasm32", allow(dead_code))]
/// Script balance summary for a string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextScriptProfile {
    /// Predominantly Latin / ASCII / non-CJK text.
    Latin,
    /// Contains both CJK and Latin characters.
    MixedCjkLatin,
    /// Predominantly CJK ideographs or kana.
    Cjk,
}

/// Optical typography recommendation derived from text content and font size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct OpticalTypographySpec {
    pub(crate) script: TextScriptProfile,
    /// Recommended line-height multiplier for balanced vertical rhythm.
    pub(crate) line_height_multiplier: f32,
    /// Subtle vertical Y offset in logical pixels to optically center CJK/Latin
    /// glyphs against a shared baseline.
    pub(crate) baseline_offset_px: f32,
    /// Whether live numeric updates should enable `tnum` (tabular numerals).
    pub(crate) tabular_nums: bool,
}

impl OpticalTypographySpec {
    /// Computes the resolved line height in logical pixels, returning `0.0` for
    /// non-finite or non-positive font sizes.
    pub(crate) fn line_height_px(self, font_size_px: f32) -> f32 {
        if !font_size_px.is_finite() || font_size_px <= 0.0 {
            return 0.0;
        }
        font_size_px * self.line_height_multiplier
    }

    /// Forwards to [`open_type_features`] for this spec's `tabular_nums` flag.
    pub(crate) fn open_type_features(self) -> &'static [(&'static str, u16)] {
        open_type_features(self.tabular_nums)
    }
}

/// Returns `true` for common CJK Unified Ideographs, Hiragana, Katakana,
/// Hangul syllables, and fullwidth punctuation/forms.
pub(crate) fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F // CJK Symbols and Punctuation
            | 0x3040..=0x309F // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x3400..=0x4DBF // CJK Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFF00..=0xFFEF // Halfwidth and Fullwidth Forms
    )
}

/// Classifies the script balance of `text` for optical typography adjustments.
pub(crate) fn script_profile(text: &str) -> TextScriptProfile {
    let mut cjk = 0usize;
    let mut latin = 0usize;
    for ch in text.chars() {
        if is_cjk_char(ch) {
            cjk += 1;
        } else if ch.is_ascii_alphanumeric() {
            latin += 1;
        }
    }
    match (cjk, latin) {
        (0, _) => TextScriptProfile::Latin,
        (_, 0) => TextScriptProfile::Cjk,
        _ => TextScriptProfile::MixedCjkLatin,
    }
}

/// Computes an optical line-height multiplier for `script`.
pub(crate) const fn optical_line_height_multiplier(script: TextScriptProfile) -> f32 {
    match script {
        TextScriptProfile::Latin => 1.35,
        TextScriptProfile::MixedCjkLatin => 1.45,
        TextScriptProfile::Cjk => 1.50,
    }
}

/// Computes a subtle baseline compensation offset (in logical pixels) for
/// mixed CJK/Latin runs at `font_size_px`.
pub(crate) fn optical_baseline_offset_px(script: TextScriptProfile, font_size_px: f32) -> f32 {
    if !font_size_px.is_finite() {
        return 0.0;
    }
    let size = font_size_px.max(0.0);
    match script {
        TextScriptProfile::Latin => 0.0,
        // Slightly lower mixed/CJK runs so Latin cap-height and CJK em-box
        // share a visually centered axis inside buttons, pills, and rows.
        TextScriptProfile::MixedCjkLatin => (size * 0.04).clamp(0.0, 1.5),
        TextScriptProfile::Cjk => (size * 0.05).clamp(0.0, 2.0),
    }
}

/// Returns `true` when `text` looks like a numeric readout (timer, counter,
/// percentage, ratio, currency, or measurement) that benefits from `tabular-nums`.
pub(crate) fn looks_like_numeric_readout(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let mut digits = 0usize;
    let mut non_readout_alpha = 0usize;

    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            digits += 1;
        } else if ch.is_ascii_alphabetic() {
            non_readout_alpha += 1;
        } else if matches!(
            ch,
            ' ' | ':' | '.' | ',' | '%' | '/' | '-' | '+' | '$' | '€' | '£' | '¥' | '×' | '~'
        ) {
            continue;
        } else {
            return false;
        }
    }

    if digits == 0 {
        return false;
    }

    // Allow short unit suffixes such as "px", "ms", "GB", "FPS", "x", "h", "m", "s".
    non_readout_alpha <= 3
}

/// Returns the combined optical typography recommendation for `text`.
pub(crate) fn optical_typography_for(text: &str, font_size_px: f32) -> OpticalTypographySpec {
    let script = script_profile(text);
    OpticalTypographySpec {
        script,
        line_height_multiplier: optical_line_height_multiplier(script),
        baseline_offset_px: optical_baseline_offset_px(script, font_size_px),
        tabular_nums: looks_like_numeric_readout(text),
    }
}

/// OpenType feature settings (`tag`, `value`) for tabular lining numerals.
pub(crate) fn open_type_features(tabular_nums: bool) -> &'static [(&'static str, u16)] {
    if tabular_nums {
        &[("tnum", 1), ("lnum", 1)]
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_latin_cjk_and_mixed_scripts() {
        assert_eq!(script_profile("Settings"), TextScriptProfile::Latin);
        assert_eq!(script_profile("設定パネル"), TextScriptProfile::Cjk);
        assert_eq!(
            script_profile("設定 Settings"),
            TextScriptProfile::MixedCjkLatin
        );
    }

    #[test]
    fn computes_optical_line_height_and_baseline_offset() {
        let latin = optical_typography_for("Hello", 14.0);
        let mixed = optical_typography_for("出力 Output", 14.0);
        let cjk = optical_typography_for("出力", 14.0);

        assert_eq!(latin.baseline_offset_px, 0.0);
        assert!(mixed.line_height_multiplier > latin.line_height_multiplier);
        assert!(cjk.line_height_multiplier > mixed.line_height_multiplier);
        assert!(mixed.baseline_offset_px > 0.0 && mixed.baseline_offset_px <= 1.5);
        assert!(cjk.baseline_offset_px >= mixed.baseline_offset_px);
        assert_eq!(
            optical_baseline_offset_px(TextScriptProfile::Cjk, f32::NAN),
            0.0
        );
        assert!((cjk.line_height_px(14.0) - 21.0).abs() < 1e-5);
        assert_eq!(cjk.line_height_px(f32::NAN), 0.0);
        assert!(latin.open_type_features().is_empty());
        assert_eq!(
            optical_typography_for("99.5%", 14.0).open_type_features(),
            &[("tnum", 1), ("lnum", 1)]
        );
    }

    #[test]
    fn detects_numeric_readouts_for_tabular_nums() {
        for sample in [
            "01:23.45", "74.2%", "$1,240", "42 / 100", "+3.5x", "12.8 GB", "60 FPS", "¥980",
        ] {
            assert!(
                looks_like_numeric_readout(sample),
                "expected numeric readout for {sample:?}"
            );
        }

        for sample in ["", "Settings", "Version 2 released today", "新規作成"] {
            assert!(
                !looks_like_numeric_readout(sample),
                "expected non-numeric text for {sample:?}"
            );
        }
    }

    #[test]
    fn returns_tnum_and_lnum_features_when_enabled() {
        assert_eq!(open_type_features(true), &[("tnum", 1), ("lnum", 1)]);
        assert!(open_type_features(false).is_empty());
    }
}
