//! REQ-531 — tabular figures + cap-height vertical centering (pure slice).
//!
//! Two polish problems show up everywhere in file-manager-style UIs:
//!
//! 1. A size column (`24 B`, `38.7 KB`) or a date column jitters horizontally
//!    because proportional glyphs give `1` and `8` different advances. Enabling
//!    `tabular_numbers: true` on a `Text` / `Caption` should make every digit
//!    consume the *same* advance so equal-length numeric runs line up.
//! 2. An icon next to Japanese text in `HStack(align_items: center)` sits at the
//!    wrong height when the row is centred by whole line boxes: the visible mass
//!    of CJK text lives in its cap-height band, not in the ascent/descent box.
//!    Centring the icon on that cap band (and deriving baselines from the same
//!    font metrics) puts them on one optical line.
//!
//! This module holds only the deterministic, `std`-only arithmetic those two
//! behaviours need. [`TabularText`] is the digit-width normalization + column
//! format policy; [`VerticalAlign`] derives cap height from font metrics and
//! the baseline delta that aligns mixed-size runs. No `View`, paint, GPU, font
//! backend or `.ame` wiring lives here — hosts feed advances/metrics in.
//!
//! Residual (intentional): the real OpenType `tnum` feature binding and the
//! `tabular_numbers:` `.ame` attribute are renderer/parser work (the `tnum`
//! feature path already exists in `widgets/render/text.rs`); here we model the
//! *policy and arithmetic* only. Advances are caller-supplied, so an actual
//! font's tabular advance is measured by the host and passed in. Full-width
//! digits (`０`–`９`) are not normalized — only ASCII digits, matching the
//! size/date columns in scope.

#![forbid(unsafe_code)]

// ---- tabular figures -------------------------------------------------------

/// Policy mirror of `.ame` `tabular_numbers: true` on `Text` / `Caption`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabularText {
    pub tabular_numbers: bool,
}

impl TabularText {
    pub const fn new(tabular_numbers: bool) -> Self {
        Self { tabular_numbers }
    }

    /// Proportional digits (the `tabular_numbers: false` default).
    pub const fn proportional() -> Self {
        Self::new(false)
    }

    /// Tabular digits (the `tabular_numbers: true` attribute).
    pub const fn tabular() -> Self {
        Self::new(true)
    }

    /// Advance width of one glyph under this policy.
    ///
    /// With tabular numbers on, an ASCII digit uses `tabular_advance` (the
    /// font's fixed figure advance) instead of its natural, proportional
    /// advance. Non-digits and all glyphs under the proportional policy keep
    /// their natural advance. Non-finite or negative inputs fail closed to 0.
    pub fn advance(self, glyph: char, natural: f32, tabular_advance: f32) -> f32 {
        if !natural.is_finite() || natural < 0.0 {
            return 0.0;
        }
        if self.tabular_numbers && glyph.is_ascii_digit() {
            if tabular_advance.is_finite() && tabular_advance >= 0.0 {
                tabular_advance
            } else {
                0.0
            }
        } else {
            natural
        }
    }

    /// Total advance of a run, summing [`Self::advance`] over every glyph.
    ///
    /// `natural` supplies the proportional advance for each glyph; a tabular
    /// run ignores it for digits. A single non-finite natural advance for any
    /// glyph fails the whole measurement closed to 0.0.
    pub fn width(self, text: &str, natural: impl Fn(char) -> f32, tabular_advance: f32) -> f32 {
        let mut total = 0.0f32;
        for glyph in text.chars() {
            if self == Self::tabular()
                && glyph.is_ascii_digit()
                && tabular_advance.is_finite()
                && tabular_advance >= 0.0
            {
                total += tabular_advance;
                continue;
            }
            let nat = natural(glyph);
            if !nat.is_finite() {
                return 0.0;
            }
            total += self.advance(glyph, nat, tabular_advance);
        }
        if total.is_finite() { total } else { 0.0 }
    }

    /// Canonical key of a run: under the tabular policy every ASCII digit
    /// collapses to `0`, so `111` and `888` (or two size cells with the same
    /// shape) share one key for column grouping/dedup. Non-digits and the
    /// proportional policy leave the text untouched.
    pub fn canonical_key(self, text: &str) -> String {
        text.chars()
            .map(|glyph| {
                if self.tabular_numbers && glyph.is_ascii_digit() {
                    '0'
                } else {
                    glyph
                }
            })
            .collect()
    }

    /// Format a byte count for a size column: `24 B`, `38.7 KB`, and so on.
    ///
    /// Binary (1024) units; whole bytes carry no decimals, larger units carry
    /// one. The returned string's numeric part is a digit run whose advances
    /// are normalized at paint time by [`Self::width`] / [`Self::advance`].
    /// Non-finite or non-positive input fails closed to `"0 B"`.
    pub fn format_size(self, bytes: f64) -> String {
        const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
        if !bytes.is_finite() || bytes <= 0.0 {
            return "0 B".to_owned();
        }
        let mut value = bytes;
        let mut unit = UNITS[0];
        for &candidate in &UNITS[1..] {
            if value < 1024.0 {
                break;
            }
            value /= 1024.0;
            unit = candidate;
        }
        if unit == "B" {
            format!("{} B", value as u64)
        } else {
            format!("{value:.1} {unit}")
        }
    }

    /// Format a date/time column cell with fixed-width, zero-padded fields:
    /// `2026-11-22 09:41`. Fixed widths plus tabular digits stack the columns.
    pub fn format_datetime(
        self,
        year: i32,
        month: u32,
        day: u32,
        hour: u32,
        minute: u32,
    ) -> String {
        format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
    }
}

/// Semantic numeric readout categories for default `tabular-nums` selection (`#616`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NumericReadoutKind {
    Timer,
    Counter,
    ProgressPercent,
    KpiTile,
    BodyText,
}

impl NumericReadoutKind {
    /// Whether this readout should default to tabular figures to avoid horizontal jitter.
    pub const fn default_tabular(self) -> bool {
        !matches!(self, Self::BodyText)
    }
}

impl TabularText {
    /// Build a tabular/proportional policy matching a readout's default (`#616`).
    pub const fn for_readout(kind: NumericReadoutKind) -> Self {
        Self::new(kind.default_tabular())
    }

    /// Format a non-negative duration in seconds as `MM:SS` (hours fold into minutes).
    pub fn format_timer_mm_ss(self, total_seconds: u64) -> String {
        let minutes = total_seconds / 60;
        let seconds = total_seconds % 60;
        format!("{minutes:02}:{seconds:02}")
    }

    /// Format a finite ratio in `0.0..=1.0` as a clamped percentage string.
    pub fn format_percent(self, ratio: f64, decimals: usize) -> String {
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.0, 1.0) * 100.0
        } else {
            0.0
        };
        format!("{clamped:.decimals$}%")
    }

    /// Format a counter with at least `min_digits` zero-padded columns so live
    /// increments do not jitter horizontally (`#616`).
    pub fn format_counter(self, value: u64, min_digits: usize) -> String {
        format!("{value:0min_digits$}")
    }

    /// Format a finite KPI readout with fixed decimals and optional unit suffix.
    /// Non-finite values fail closed to `0` (`#616`).
    pub fn format_kpi(self, value: f64, decimals: usize, suffix: &str) -> String {
        let safe = if value.is_finite() { value } else { 0.0 };
        format!("{safe:.decimals$}{suffix}")
    }
}

/// Left-pad `text` with spaces to `width` character columns. The string-space
/// complement to tabular advances: right-aligning the formatted cell gives the
/// digits a shared right edge even when the runs differ in length.
pub fn right_align(text: &str, width: usize) -> String {
    let columns = text.chars().count();
    if columns >= width {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + (width - columns));
    for _ in 0..(width - columns) {
        out.push(' ');
    }
    out.push_str(text);
    out
}

// ---- cap-height vertical alignment ----------------------------------------

/// Font vertical metrics normalized to a 1.0 em square, as read from a font's
/// ascent / descent / cap-height tables.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FontVerticalMetrics {
    /// Distance from baseline to the top of the em box (em units).
    pub ascent: f32,
    /// Distance from baseline to the bottom of the em box (em units).
    pub descent: f32,
    /// Height of flat capitals / CJK ideographs above baseline (em units).
    pub cap_height: f32,
}

impl FontVerticalMetrics {
    pub const fn new(ascent: f32, descent: f32, cap_height: f32) -> Self {
        Self {
            ascent,
            descent,
            cap_height,
        }
    }

    /// Conventional Latin metrics: 0.8 em ascent, 0.2 em descent, 0.7 em caps.
    pub const fn latin() -> Self {
        Self::new(0.8, 0.2, 0.7)
    }

    /// CJK ideographs nearly fill the em box: 0.88 / 0.12 / 0.88 em.
    pub const fn japanese() -> Self {
        Self::new(0.88, 0.12, 0.88)
    }

    fn valid(self) -> bool {
        self.ascent.is_finite()
            && self.ascent > 0.0
            && self.descent.is_finite()
            && self.descent >= 0.0
            && self.cap_height.is_finite()
            && self.cap_height > 0.0
            && self.cap_height <= self.ascent
    }
}

/// Cap-height-based vertical alignment for one text run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalAlign {
    pub font_size: f32,
    pub metrics: FontVerticalMetrics,
}

impl VerticalAlign {
    pub const fn new(font_size: f32, metrics: FontVerticalMetrics) -> Self {
        Self { font_size, metrics }
    }

    fn valid(self) -> bool {
        self.font_size.is_finite() && self.font_size > 0.0 && self.metrics.valid()
    }

    /// Cap height in logical pixels: `font_size * cap_height` (em units).
    pub fn cap_height_px(self) -> f32 {
        if self.valid() {
            self.font_size * self.metrics.cap_height
        } else {
            0.0
        }
    }

    /// Baseline Y measured from the top of a line box of height `line_height`.
    ///
    /// The content area is `(ascent + descent) * font_size`; the remaining
    /// leading is split evenly above and below it. The baseline sits `ascent`
    /// of the em below the content-area top:
    ///
    /// ```text
    /// baseline = (line_height - content) / 2 + ascent * font_size
    /// ```
    pub fn baseline_offset(self, line_height: f32) -> f32 {
        if !self.valid() || !line_height.is_finite() || line_height < 0.0 {
            return 0.0;
        }
        let content = (self.metrics.ascent + self.metrics.descent) * self.font_size;
        let y = (line_height - content) * 0.5 + self.metrics.ascent * self.font_size;
        if y.is_finite() { y } else { 0.0 }
    }

    /// Centre of the cap-height band, measured from the line-box top. This is
    /// the optical centre of CJK text that an icon should meet.
    pub fn cap_center(self, line_height: f32) -> f32 {
        if !self.valid() || !line_height.is_finite() || line_height < 0.0 {
            return 0.0;
        }
        let y = self.baseline_offset(line_height) - self.cap_height_px() * 0.5;
        if y.is_finite() { y } else { 0.0 }
    }

    /// Offset to add to `other`'s top so its baseline lands on `self`'s
    /// baseline when both runs sit on one row (each measured from its own
    /// line-box top). Applying it makes `baseline_offset` identical for both.
    pub fn baseline_delta(
        self,
        line_height_self: f32,
        other: VerticalAlign,
        line_height_other: f32,
    ) -> f32 {
        let delta =
            self.baseline_offset(line_height_self) - other.baseline_offset(line_height_other);
        if delta.is_finite() { delta } else { 0.0 }
    }

    /// Y offset for an icon of height `icon_height` so its geometric centre
    /// meets this text's cap-band centre instead of the whole line-box centre.
    pub fn icon_top_for_cap_center(self, line_height: f32, icon_height: f32) -> f32 {
        if !self.valid()
            || !line_height.is_finite()
            || line_height < 0.0
            || !icon_height.is_finite()
            || icon_height < 0.0
        {
            return 0.0;
        }
        let top = self.cap_center(line_height) - icon_height * 0.5;
        if top.is_finite() { top } else { 0.0 }
    }

    /// How far cap-centring moves an icon relative to naive line-box centring.
    /// Zero would mean the two strategies coincide and the correction is moot.
    pub fn cap_center_delta(self, line_height: f32, icon_height: f32) -> f32 {
        if !self.valid()
            || !line_height.is_finite()
            || line_height < 0.0
            || !icon_height.is_finite()
            || icon_height < 0.0
        {
            return 0.0;
        }
        let cap_top = self.icon_top_for_cap_center(line_height, icon_height);
        let box_top = (line_height - icon_height) * 0.5;
        let delta = cap_top - box_top;
        if delta.is_finite() { delta } else { 0.0 }
    }

    /// Convenience baseline delta aligning a Japanese CJK run to a Latin run
    /// sharing the same `font_size` and `line_height` (`#616`).
    pub fn cjk_latin_baseline_shift(font_size: f32, line_height: f32) -> f32 {
        let font_size = if font_size.is_finite() {
            font_size.max(0.0)
        } else {
            0.0
        };
        let line_height = if line_height.is_finite() {
            line_height.max(0.0)
        } else {
            0.0
        };
        let latin = Self::new(font_size, FontVerticalMetrics::latin());
        let japanese = Self::new(font_size, FontVerticalMetrics::japanese());
        latin.baseline_delta(line_height, japanese, line_height)
    }

    /// Optical cap-centre delta between a Latin run and a Japanese CJK run
    /// sharing the same `font_size` and `line_height` (`#616`).
    pub fn cjk_latin_optical_center_shift(font_size: f32, line_height: f32) -> f32 {
        let latin = Self::new(font_size, FontVerticalMetrics::latin());
        let japanese = Self::new(font_size, FontVerticalMetrics::japanese());
        let delta = latin.cap_center(line_height) - japanese.cap_center(line_height);
        if delta.is_finite() { delta } else { 0.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= 1e-4,
            "expected {expected}, got {actual}"
        );
    }

    /// A deliberately proportional advance model: `1` is narrow, `8` wide.
    /// This makes the fixture discriminating — without normalization, equal
    /// digit counts produce different widths.
    fn proportional_advance(glyph: char) -> f32 {
        match glyph {
            '1' => 0.5,
            '8' => 0.62,
            '.' => 0.3,
            _ => 0.6,
        }
    }

    /// PIN (REQ-531): with `tabular_numbers: false` the fixture's `111` and
    /// `888` runs differ in width; with `true` both equal three fixed advances.
    /// Removing the per-digit normalization lets the proportional gap through
    /// and this assertion fails.
    #[test]
    fn pin_equal_digit_widths() {
        let tabular_advance = 0.6f32;
        let wide = proportional_advance('8');
        let narrow = proportional_advance('1');
        let raw_gap = (wide - narrow) * 3.0;
        assert!(raw_gap > 0.1, "fixture must be discriminating: {raw_gap}");

        let proportional = TabularText::proportional();
        let p_ones = proportional.width("111", proportional_advance, tabular_advance);
        let p_eights = proportional.width("888", proportional_advance, tabular_advance);
        assert!((p_eights - p_ones).abs() > 0.1, "{p_ones} vs {p_eights}");

        let tabular = TabularText::tabular();
        let t_ones = tabular.width("111", proportional_advance, tabular_advance);
        let t_eights = tabular.width("888", proportional_advance, tabular_advance);
        assert_close(t_ones, 3.0 * tabular_advance);
        assert_close(t_eights, t_ones);
        assert_close(t_ones - t_eights, 0.0);

        // A mixed date-like run: every digit still uses the fixed advance,
        // punctuation keeps its natural advance.
        let mixed = tabular.width("2026-11", proportional_advance, tabular_advance);
        assert_close(mixed, 6.0 * tabular_advance + proportional_advance('-'));
    }

    /// PIN (REQ-531): canonical keys collapse equal-shape numeric runs only
    /// under the tabular policy, so size/date cells can be grouped and aligned.
    #[test]
    fn pin_canonical_key_and_format() {
        let tabular = TabularText::tabular();
        assert_eq!(tabular.canonical_key("111"), "000");
        assert_eq!(tabular.canonical_key("888"), "000");
        assert_eq!(tabular.canonical_key("38.7 KB"), "00.0 KB");
        assert_eq!(TabularText::proportional().canonical_key("888"), "888");

        assert_eq!(tabular.format_size(24.0), "24 B");
        assert_eq!(tabular.format_size(1024.0 * 38.7), "38.7 KB");
        assert_eq!(tabular.format_size(f64::NAN), "0 B");
        assert_eq!(
            tabular.format_datetime(2026, 11, 22, 9, 41),
            "2026-11-22 09:41"
        );
        assert_eq!(right_align("24 B", 7), "   24 B");
        assert_eq!(right_align("38.7 KB", 7), "38.7 KB");
    }

    /// PIN (REQ-531): applying `baseline_delta` to a smaller Japanese run lands
    /// its baseline exactly on the larger run's baseline. The cap band is
    /// derived from the same metrics, so the correction is metric-based, not a
    /// magic constant.
    #[test]
    fn pin_aligned_baselines() {
        let lhf = 1.35f32;
        let large = VerticalAlign::new(20.0, FontVerticalMetrics::japanese());
        let small = VerticalAlign::new(14.0, FontVerticalMetrics::japanese());
        let h_large = large.font_size * lhf;
        let h_small = small.font_size * lhf;

        let delta = large.baseline_delta(h_large, small, h_small);
        assert_close(
            small.baseline_offset(h_small) + delta,
            large.baseline_offset(h_large),
        );

        // Cap height scales with font size and is derived from the metric.
        assert_close(large.cap_height_px(), 20.0 * 0.88);
        assert_close(small.cap_height_px(), 14.0 * 0.88);
    }

    /// PIN (REQ-531): centring an icon on the cap band differs from centring
    /// it on the whole line box. That non-zero delta is the whole point of the
    /// feature; if it collapsed to zero the icon would keep drifting.
    #[test]
    fn pin_icon_cap_center_is_discriminating() {
        let text = VerticalAlign::new(20.0, FontVerticalMetrics::japanese());
        let line_height = text.font_size * 1.35;
        let icon_height = 20.0f32;

        let cap_top = text.icon_top_for_cap_center(line_height, icon_height);
        let box_top = (line_height - icon_height) * 0.5;
        assert!(
            (cap_top - box_top).abs() > 0.5,
            "cap-centring must differ from box-centring: {cap_top} vs {box_top}"
        );
        assert_close(
            text.cap_center_delta(line_height, icon_height),
            cap_top - box_top,
        );

        // The icon's geometric centre coincides with the text cap-band centre.
        assert_close(cap_top + icon_height * 0.5, text.cap_center(line_height));
    }

    /// PIN (REQ-531): hostile or nonsensical metrics fail closed to 0.0 and
    /// never leak a non-finite offset into layout.
    #[test]
    fn pin_finite_safe() {
        let bad = VerticalAlign::new(f32::NAN, FontVerticalMetrics::japanese());
        assert_eq!(bad.cap_height_px(), 0.0);
        assert_eq!(bad.baseline_offset(20.0), 0.0);
        assert_eq!(bad.cap_center(20.0), 0.0);
        assert_eq!(bad.baseline_delta(20.0, bad, 20.0), 0.0);
        assert_eq!(bad.icon_top_for_cap_center(20.0, 10.0), 0.0);
        assert_eq!(bad.cap_center_delta(20.0, 10.0), 0.0);

        let good = VerticalAlign::new(16.0, FontVerticalMetrics::latin());
        assert_eq!(good.baseline_offset(f32::INFINITY), 0.0);
        assert_eq!(good.icon_top_for_cap_center(20.0, f32::NAN), 0.0);
        // Cap height cannot exceed ascent in a valid font.
        let impossible = VerticalAlign::new(16.0, FontVerticalMetrics::new(0.7, 0.2, 0.9));
        assert_eq!(impossible.cap_height_px(), 0.0);

        let t = TabularText::tabular();
        assert_eq!(t.width("111", proportional_advance, f32::NAN), 0.0);
        assert_eq!(t.advance('8', f32::NAN, 0.6), 0.0);
        assert_eq!(t.advance('8', 0.6, -1.0), 0.0);
    }

    #[test]
    fn readout_defaults_and_formatters_prevent_jitter() {
        assert!(TabularText::for_readout(NumericReadoutKind::Timer).tabular_numbers);
        assert!(TabularText::for_readout(NumericReadoutKind::Counter).tabular_numbers);
        assert!(TabularText::for_readout(NumericReadoutKind::ProgressPercent).tabular_numbers);
        assert!(TabularText::for_readout(NumericReadoutKind::KpiTile).tabular_numbers);
        assert!(!TabularText::for_readout(NumericReadoutKind::BodyText).tabular_numbers);

        let tabular = TabularText::for_readout(NumericReadoutKind::Timer);
        assert_eq!(tabular.format_timer_mm_ss(185), "03:05");
        assert_eq!(tabular.format_percent(0.425, 1), "42.5%");
        assert_eq!(tabular.format_percent(f64::NAN, 0), "0%");
        assert_eq!(tabular.format_percent(1.5, 0), "100%");

        let shift = VerticalAlign::cjk_latin_baseline_shift(16.0, 24.0);
        let latin = VerticalAlign::new(16.0, FontVerticalMetrics::latin());
        let japanese = VerticalAlign::new(16.0, FontVerticalMetrics::japanese());
        assert_close(shift, latin.baseline_delta(24.0, japanese, 24.0));

        let optical = VerticalAlign::cjk_latin_optical_center_shift(16.0, 24.0);
        assert_close(optical, latin.cap_center(24.0) - japanese.cap_center(24.0));

        assert_eq!(
            TabularText::for_readout(NumericReadoutKind::Counter).format_counter(7, 4),
            "0007"
        );
        assert_eq!(
            TabularText::for_readout(NumericReadoutKind::KpiTile).format_kpi(98.4, 1, "%"),
            "98.4%"
        );
        assert_eq!(
            TabularText::for_readout(NumericReadoutKind::KpiTile).format_kpi(f64::NAN, 1, "%"),
            "0.0%"
        );
    }
}

#[cfg(test)]
mod invalid_advance_tests {
    use super::*;

    #[test]
    fn non_finite_natural_fails_closed_and_tabular_digits_ignore_natural() {
        let proportional = TabularText::proportional();
        assert_eq!(
            proportional.width("ab", |c| if c == 'a' { f32::NAN } else { 8.0 }, 8.0),
            0.0
        );
        let tabular = TabularText::tabular();
        assert_eq!(tabular.width("1", |_| f32::NAN, 8.0), 8.0);
    }
}
