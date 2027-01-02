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

/// Classifies the script balance of `text` for optical typography adjustments.
pub(crate) fn script_profile(text: &str) -> TextScriptProfile {
    use crate::theme::typography::is_cjk_char;
    let mut cjk = false;
    let mut latin = false;
    for ch in text.chars() {
        if is_cjk_char(ch) {
            cjk = true;
        } else if ch.is_ascii_alphanumeric() {
            latin = true;
        }
    }
    match (cjk, latin) {
        (false, _) => TextScriptProfile::Latin,
        (true, false) => TextScriptProfile::Cjk,
        (true, true) => TextScriptProfile::MixedCjkLatin,
    }
}

/// Computes an optical line-height multiplier for `script`.
pub(crate) const fn optical_line_height_multiplier(script: TextScriptProfile) -> f32 {
    match script {
        TextScriptProfile::Latin => crate::theme::typography::LATIN_LINE_HEIGHT,
        TextScriptProfile::MixedCjkLatin => crate::theme::typography::MIXED_LINE_HEIGHT,
        TextScriptProfile::Cjk => crate::theme::typography::CJK_LINE_HEIGHT,
    }
}

/// Computes a subtle baseline compensation offset (in logical pixels) for
/// mixed CJK/Latin runs at `font_size_px`.
pub(crate) fn optical_baseline_offset_px(script: TextScriptProfile, font_size_px: f32) -> f32 {
    if !font_size_px.is_finite() {
        return 0.0;
    }
    let size = font_size_px.max(0.0);
    let shift = size * crate::theme::typography::CJK_LATIN_BASELINE_SHIFT_EM;
    match script {
        TextScriptProfile::Latin => 0.0,
        // Slightly lower mixed/CJK runs so Latin cap-height and CJK em-box
        // share a visually centered axis inside buttons, pills, and rows.
        TextScriptProfile::MixedCjkLatin => shift.clamp(0.0, 1.5),
        TextScriptProfile::Cjk => shift.clamp(0.0, 2.0),
    }
}

/// Returns `true` when `text` looks like a numeric readout (timer, counter,
/// percentage, ratio, currency, or measurement) that benefits from `tabular-nums`.
pub(crate) fn looks_like_numeric_readout(text: &str) -> bool {
    crate::theme::is_numeric_readout(text)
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
        let latin = script_profile("Hello");
        let mixed = script_profile("出力 Output");
        let cjk = script_profile("出力");

        assert_eq!(optical_baseline_offset_px(latin, 14.0), 0.0);
        assert!(optical_line_height_multiplier(mixed) > optical_line_height_multiplier(latin));
        assert!(optical_line_height_multiplier(cjk) > optical_line_height_multiplier(mixed));
        let mixed_offset = optical_baseline_offset_px(mixed, 14.0);
        assert!(mixed_offset > 0.0 && mixed_offset <= 1.5);
        assert!(optical_baseline_offset_px(cjk, 14.0) >= mixed_offset);
        assert_eq!(optical_baseline_offset_px(cjk, f32::NAN), 0.0);
        assert!((14.0 * optical_line_height_multiplier(cjk) - 21.0).abs() < 1e-5);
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
}
