//! Optical typography alignment tokens for mixed CJK/Latin copy and numeric readouts (`#616`).
//!
//! This is the single source of truth for script classification, optical
//! line-height multipliers, and numeric-readout detection. The renderer and
//! the public typography helpers delegate here so the metrics cannot drift.

/// OpenType feature tag for fixed-width tabular figures (`tnum`).
pub const TABULAR_NUMS_TAG: [u8; 4] = *b"tnum";

/// Optical line-height multipliers shared by every typography path.
pub const LATIN_LINE_HEIGHT: f32 = 1.35;
pub const MIXED_LINE_HEIGHT: f32 = 1.45;
pub const CJK_LINE_HEIGHT: f32 = 1.50;

/// Baseline shift in em shared by mixed CJK/Latin runs.
pub const CJK_LATIN_BASELINE_SHIFT_EM: f32 = 0.04;

/// Recommended typography settings for live numeric readouts (timers, counters,
/// percentages, KPI tiles) and mixed CJK/Latin UI labels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpticalTypography {
    /// Optical line-height multiplier for Latin-only body copy.
    pub latin_line_height: f32,
    /// Slightly roomier line-height multiplier for CJK or mixed CJK/Latin copy.
    pub cjk_line_height: f32,
    /// Baseline offset ratio (fraction of font size) to visually center Latin
    /// cap-height against CJK full-width ideographs.
    pub cjk_latin_baseline_shift_em: f32,
    /// Whether numeric readouts default to `tabular-nums` (`tnum`).
    pub tabular_nums_default: bool,
}

impl Default for OpticalTypography {
    fn default() -> Self {
        Self {
            latin_line_height: LATIN_LINE_HEIGHT,
            cjk_line_height: CJK_LINE_HEIGHT,
            cjk_latin_baseline_shift_em: CJK_LATIN_BASELINE_SHIFT_EM,
            tabular_nums_default: true,
        }
    }
}

impl OpticalTypography {
    /// Returns the optical line-height multiplier for `text`, choosing the
    /// mixed or CJK metric when `text` contains CJK characters.
    pub fn line_height_for(&self, text: &str) -> f32 {
        match line_height_multiplier_for(text) {
            CJK_LINE_HEIGHT => self.cjk_line_height,
            MIXED_LINE_HEIGHT => {
                self.cjk_line_height - (self.cjk_line_height - self.latin_line_height) / 3.0
            }
            _ => self.latin_line_height,
        }
    }

    /// Returns the baseline shift in logical pixels for a mixed CJK/Latin label.
    pub fn baseline_shift_px(&self, text: &str, font_size: f32) -> f32 {
        if contains_cjk(text) && text.chars().any(|c| c.is_ascii_alphanumeric()) {
            font_size * self.cjk_latin_baseline_shift_em
        } else {
            0.0
        }
    }
}

/// Returns `true` for CJK ideographs, kana, Hangul, and fullwidth forms.
pub const fn is_cjk_char(ch: char) -> bool {
    matches!(
        ch as u32,
        0x3000..=0x303F // CJK Symbols and Punctuation
            | 0x3040..=0x309F // Hiragana
            | 0x30A0..=0x30FF // Katakana
            | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
            | 0xFF00..=0xFFEF // Halfwidth & Fullwidth Forms
    )
}

/// Returns `true` if `text` contains common Japanese/CJK characters.
pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(is_cjk_char)
}

/// Returns the optical line-height multiplier for a text run: roomier for
/// CJK-only copy, between Latin and CJK for mixed runs, and the compact Latin
/// multiplier otherwise.
pub fn line_height_multiplier_for(text: &str) -> f32 {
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
        (false, _) => LATIN_LINE_HEIGHT,
        (true, false) => CJK_LINE_HEIGHT,
        (true, true) => MIXED_LINE_HEIGHT,
    }
}

/// Returns `true` when `text` looks like a live numeric readout (timer, counter,
/// percentage, or formatted number) that benefits from `tabular-nums`.
pub fn is_numeric_readout(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut digits = 0usize;
    let mut unit_letters = 0usize;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            digits += 1;
        } else if ch.is_ascii_alphabetic() {
            unit_letters += 1;
        } else if matches!(
            ch,
            ' ' | ':' | '.' | ',' | '%' | '/' | '-' | '+' | '$' | '€' | '£' | '¥' | '×' | '~'
        ) {
            continue;
        } else {
            return false;
        }
    }
    digits > 0 && unit_letters <= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_optical_line_height_and_baseline_shift_for_cjk_latin() {
        let typo = OpticalTypography::default();
        assert_eq!(typo.line_height_for("Settings"), 1.35);
        assert_eq!(typo.line_height_for("設定画面"), 1.5);
        assert_eq!(typo.baseline_shift_px("Settings", 14.0), 0.0);
        assert!((typo.baseline_shift_px("設定 API", 14.0) - 0.56).abs() < 1e-4);
    }

    #[test]
    fn detects_numeric_readouts_for_tabular_nums() {
        assert!(is_numeric_readout("12:34"));
        assert!(is_numeric_readout("98.5%"));
        assert!(is_numeric_readout("¥1,280"));
        assert!(is_numeric_readout("42 ms"));
        assert!(!is_numeric_readout("Save Changes"));
        assert!(!is_numeric_readout(""));
    }
}
