//! Optical typography alignment tokens for mixed CJK/Latin copy and numeric readouts (`#616`).

/// OpenType feature tag for fixed-width tabular figures (`tnum`).
pub const TABULAR_NUMS_TAG: [u8; 4] = *b"tnum";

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
            latin_line_height: 1.35,
            cjk_line_height: 1.5,
            cjk_latin_baseline_shift_em: 0.04,
            tabular_nums_default: true,
        }
    }
}

impl OpticalTypography {
    /// Returns the optical line-height multiplier for `text`, choosing the roomier
    /// CJK metric when `text` contains Hiragana, Katakana, or CJK ideographs.
    pub fn line_height_for(&self, text: &str) -> f32 {
        if contains_cjk(text) {
            self.cjk_line_height
        } else {
            self.latin_line_height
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

/// Returns `true` if `text` contains common Japanese/CJK characters.
pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch as u32,
            0x3040..=0x30FF // Hiragana & Katakana
                | 0x3400..=0x4DBF // CJK Unified Ideographs Extension A
                | 0x4E00..=0x9FFF // CJK Unified Ideographs
                | 0xFF00..=0xFFEF // Fullwidth ASCII & punctuation
        )
    })
}

/// Returns `true` when `text` looks like a live numeric readout (timer, counter,
/// percentage, or formatted number) that benefits from `tabular-nums`.
pub fn is_numeric_readout(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let mut has_digit = false;
    let all_readout_chars = trimmed.chars().all(|ch| {
        if ch.is_ascii_digit() {
            has_digit = true;
            true
        } else {
            matches!(
                ch,
                '.' | ','
                    | ':'
                    | '%'
                    | '+'
                    | '-'
                    | '/'
                    | ' '
                    | 'm'
                    | 's'
                    | 'h'
                    | 'd'
                    | 'k'
                    | 'M'
                    | 'B'
                    | '$'
                    | '¥'
                    | '€'
            )
        }
    });
    has_digit && all_readout_chars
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
