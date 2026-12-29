//! Optical typography alignment helpers for mixed CJK/Latin runs and tabular numerals.
//!
//! Provides baseline offset and line-height adjustments for CJK/Latin mixing alongside
//! `tabular-nums` policies for live numeric readouts (timers, counters, percentages, KPIs).

/// Semantic role of a numeric text readout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NumericReadoutKind {
    Timer,
    Counter,
    ProgressPercent,
    KpiTile,
    InlineProse,
}

/// Script classification used for optical alignment between CJK and Latin glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptMix {
    LatinOnly,
    CjkOnly,
    Mixed,
}

/// Optical alignment metrics for a font size in logical pixels (dp).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalTextMetrics {
    pub font_size_dp: f32,
    pub line_height_dp: f32,
    /// Vertical baseline nudge applied to CJK glyphs relative to Latin glyphs (dp).
    pub cjk_baseline_offset_dp: f32,
    /// Whether `tabular-nums` (`tnum`) should be enabled to avoid horizontal jitter.
    pub tabular_nums: bool,
}

/// Returns `true` when `ch` falls in common CJK ideograph, kana, or Hangul Unicode blocks.
pub const fn is_cjk_char(ch: char) -> bool {
    let cp = ch as u32;
    (cp >= 0x3040 && cp <= 0x30FF) // Hiragana & Katakana
        || (cp >= 0x3400 && cp <= 0x4DBF) // CJK Extension A
        || (cp >= 0x4E00 && cp <= 0x9FFF) // CJK Unified Ideographs
        || (cp >= 0xAC00 && cp <= 0xD7AF) // Hangul Syllables
        || (cp >= 0xF900 && cp <= 0xFAFF) // CJK Compatibility Ideographs
        || (cp >= 0xFF00 && cp <= 0xFFEF) // Halfwidth & Fullwidth Forms
}

/// Classifies the script composition of `text`.
pub fn classify_script_mix(text: &str) -> ScriptMix {
    let mut has_cjk = false;
    let mut has_latin = false;
    for ch in text.chars() {
        if is_cjk_char(ch) {
            has_cjk = true;
        } else if ch.is_ascii_alphabetic() {
            has_latin = true;
        }
        if has_cjk && has_latin {
            return ScriptMix::Mixed;
        }
    }
    if has_cjk {
        ScriptMix::CjkOnly
    } else {
        ScriptMix::LatinOnly
    }
}

/// Default `tabular-nums` policy for a numeric readout role.
pub const fn should_use_tabular_nums(kind: NumericReadoutKind) -> bool {
    match kind {
        NumericReadoutKind::Timer
        | NumericReadoutKind::Counter
        | NumericReadoutKind::ProgressPercent
        | NumericReadoutKind::KpiTile => true,
        NumericReadoutKind::InlineProse => false,
    }
}

/// Computes optical line-height and CJK baseline alignment metrics for a given text run.
pub fn resolve_optical_metrics(
    text: &str,
    font_size_dp: f32,
    readout_kind: Option<NumericReadoutKind>,
) -> OpticalTextMetrics {
    let mix = classify_script_mix(text);
    let line_height_ratio = match mix {
        ScriptMix::LatinOnly => 1.35,
        ScriptMix::CjkOnly => 1.50,
        ScriptMix::Mixed => 1.48,
    };
    let cjk_baseline_offset_dp = match mix {
        ScriptMix::Mixed => -font_size_dp * 0.04,
        ScriptMix::LatinOnly | ScriptMix::CjkOnly => 0.0,
    };
    let tabular_nums = match readout_kind {
        Some(kind) => should_use_tabular_nums(kind),
        None => false,
    };

    OpticalTextMetrics {
        font_size_dp,
        line_height_dp: font_size_dp * line_height_ratio,
        cjk_baseline_offset_dp,
        tabular_nums,
    }
}

/// Estimates stable horizontal advance width in `dp` for a tabular numeric string.
pub fn estimate_tabular_width_dp(text: &str, font_size_dp: f32) -> f32 {
    let font_size_dp = if font_size_dp.is_finite() {
        font_size_dp.max(0.0)
    } else {
        0.0
    };
    let digit_advance = font_size_dp * 0.60;
    let punct_advance = font_size_dp * 0.30;
    let mut width = 0.0_f32;
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            width += digit_advance;
        } else if ch == ':' || ch == '.' || ch == ',' || ch == '%' {
            width += punct_advance;
        } else if ch.is_whitespace() {
            width += font_size_dp * 0.25;
        } else if is_cjk_char(ch) {
            width += font_size_dp;
        } else {
            width += font_size_dp * 0.52;
        }
    }
    width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_latin_cjk_and_mixed_runs() {
        assert_eq!(classify_script_mix("Settings"), ScriptMix::LatinOnly);
        assert_eq!(classify_script_mix("設定"), ScriptMix::CjkOnly);
        assert_eq!(classify_script_mix("FPS 表示"), ScriptMix::Mixed);
    }

    #[test]
    fn mixed_text_uses_balanced_line_height_and_baseline_offset() {
        let latin = resolve_optical_metrics("Hello", 16.0, None);
        let mixed = resolve_optical_metrics("Hello 世界", 16.0, None);
        assert!(mixed.line_height_dp > latin.line_height_dp);
        assert!(mixed.cjk_baseline_offset_dp < 0.0);
        assert_eq!(latin.cjk_baseline_offset_dp, 0.0);
    }

    #[test]
    fn tabular_nums_and_width_stability_for_readouts() {
        assert!(should_use_tabular_nums(NumericReadoutKind::Timer));
        assert!(should_use_tabular_nums(NumericReadoutKind::Counter));
        assert!(should_use_tabular_nums(NumericReadoutKind::ProgressPercent));
        assert!(should_use_tabular_nums(NumericReadoutKind::KpiTile));
        assert!(!should_use_tabular_nums(NumericReadoutKind::InlineProse));

        let w1 = estimate_tabular_width_dp("01:11", 16.0);
        let w2 = estimate_tabular_width_dp("88:88", 16.0);
        assert!((w1 - w2).abs() < f32::EPSILON);
    }
}
