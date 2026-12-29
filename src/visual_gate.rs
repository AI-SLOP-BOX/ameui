//! Pure, deterministic VISUAL QUALITY GATE for application UI / filer surfaces.
//!
//! The claim "this application UI beats a default SwiftUI look" is easy to
//! assert and hard to measure. This slice turns that claim into four
//! independent, numeric dimensions — spacing-grid discipline, type-hierarchy
//! separation, accent restraint and measured text contrast — and folds them
//! into one weighted [`VisualScore`]. Everything is arithmetic over
//! caller-supplied numbers and the real [`crate::design_theme::ResolvedTheme`]
//! tokens; there is no paint, no screenshot, no clock, no I/O and no global
//! state.
//!
//! The reference point is a "default SwiftUI-like" configuration: off-grid
//! paddings, a flat type hierarchy and an accent that floods the surface. The
//! shipped application UI is assembled in [`design_theme_gate`] from the real
//! `raycast_dark` preset; its score is pinned at >= 0.9.
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! [`score`] and [`design_theme_gate`] are a *design-intent* gate: they
//! quantify the decisions that go into the look (grid, hierarchy, accent
//! budget, WCAG contrast) from tokens and caller measurements. The [`rendered`]
//! helpers apply the same score to a real rendered RGBA frame: they sample
//! contrast and accent coverage from actual pixels
//! ([`measure_region_contrast`], [`measure_accent_budget`],
//! [`score_measured_contrast`]). Spacing and hierarchy still come from the
//! caller's measured layout geometry / declared sizes; font metrics and
//! multi-OS rendering differences are not modeled here.

use crate::design_theme::{DesignTheme, MIN_TEXT_CONTRAST, ResolvedTheme};
use crate::oklch::{MIN_CONTRAST, contrast_ratio};

mod rendered;
pub use rendered::{
    PixelRegion, measure_accent_budget, measure_region_contrast, region_mean_rgb,
    score_measured_contrast,
};

// ---- shared constants -----------------------------------------------------

/// Row height used by the shipped application UI's result list (logical pixels).
/// It is deliberately a multiple of the 4 px spacing grid.
pub const ROW_HEIGHT: f64 = 44.0;
/// Panel width used for the shipped accent-area estimate (logical pixels).
pub const PANEL_WIDTH: f64 = 470.0;
/// Number of result rows the reference palette shows at once.
pub const REFERENCE_ROWS: u32 = 10;
/// Number of selected/highlighted rows in the reference palette.
pub const REFERENCE_SELECTED_ROWS: u32 = 1;

/// Upper bound on the fraction of the panel surface an accent may occupy
/// (Kagari's restrained orange / our single purple selection pill).
pub const ACCENT_LIMIT: f64 = 0.12;
/// Score at or below which a configuration is called "default-looking".
pub const DEFAULT_LOOK_CEILING: f64 = 0.6;
/// Score at or above which a configuration passes the shipped gate.
pub const PASS_FLOOR: f64 = 0.9;

/// Contribution of each dimension to [`VisualScore::total`] (sums to 1.0).
pub const SPACING_WEIGHT: f64 = 0.2;
pub const HIERARCHY_WEIGHT: f64 = 0.3;
pub const ACCENT_WEIGHT: f64 = 0.2;
pub const CONTRAST_WEIGHT: f64 = 0.3;

/// Inclusive band for `caption / title` that reads as a deliberate hierarchy.
pub const CAPTION_RATIO_MIN: f64 = 0.6;
pub const CAPTION_RATIO_MAX: f64 = 0.9;

// ---- small finite-safe helpers -------------------------------------------

fn clamp_unit(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn clamp_i32(v: f64) -> i32 {
    if v >= i32::MAX as f64 {
        i32::MAX
    } else if v <= i32::MIN as f64 {
        i32::MIN
    } else {
        v as i32
    }
}

fn nonneg(v: f64) -> f64 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

// ---- 1. spacing grid ------------------------------------------------------

/// A disciplined spacing quantum plus the paddings/gaps measured against it.
///
/// `base` is the grid in logical pixels (4 in the shipped application UI). `samples`
/// are the concrete paddings a reviewer cares about; grid discipline is the
/// fraction of them that land on the grid. An empty sample set means "no
/// off-grid evidence" and earns full credit. All helpers are finite-safe:
/// NaN/infinite inputs never become NaN/infinite outputs.
#[derive(Clone, Debug, PartialEq)]
pub struct SpacingScale {
    pub base: f64,
    pub samples: Vec<f64>,
}

impl Default for SpacingScale {
    fn default() -> Self {
        Self::default_grid()
    }
}

impl SpacingScale {
    /// Scale with `base` but no measured samples.
    pub const fn new(base: f64) -> Self {
        Self {
            base,
            samples: Vec::new(),
        }
    }

    /// The shipped 4 px grid with no measured samples.
    pub const fn default_grid() -> Self {
        Self::new(4.0)
    }

    /// Scale with a set of measured paddings/gaps.
    pub fn with_samples(base: f64, samples: &[f64]) -> Self {
        Self {
            base,
            samples: samples.to_vec(),
        }
    }

    /// Sanitized integer quantum: finite, positive, at least 1.
    fn base_i32(&self) -> i32 {
        if self.base.is_finite() && self.base >= 1.0 {
            clamp_i32(self.base.round()).max(1)
        } else {
            4
        }
    }

    /// Number of grid steps `px` is closest to (finite-safe).
    pub fn steps(&self, px: f64) -> i32 {
        if !px.is_finite() {
            return 0;
        }
        clamp_i32((px / self.base_i32() as f64).round())
    }

    /// Nearest on-grid pixel value for `px`, returned as an integer.
    pub fn snap(&self, px: f64) -> i32 {
        self.steps(px).saturating_mul(self.base_i32())
    }

    /// Whether `px` already sits on the grid (within float tolerance).
    pub fn is_on_grid(&self, px: f64) -> bool {
        if !px.is_finite() {
            return false;
        }
        let q = px / self.base_i32() as f64;
        (q - q.round()).abs() <= 1e-9
    }

    /// Fraction of measured samples that are on-grid, in `0..=1`.
    pub fn discipline(&self) -> f64 {
        if self.samples.is_empty() {
            return 1.0;
        }
        let hits = self.samples.iter().filter(|&&v| self.is_on_grid(v)).count();
        clamp_unit(hits as f64 / self.samples.len() as f64)
    }
}

// ---- 2. type hierarchy ----------------------------------------------------

/// Font sizes (logical points) that make up the application UI's reading order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypeHierarchy {
    pub title: f64,
    pub body: f64,
    pub caption: f64,
    pub line_height: f64,
}

impl TypeHierarchy {
    /// The shipped three-step ladder used by the gate.
    pub const fn shipped() -> Self {
        Self {
            title: 15.0,
            body: 14.0,
            caption: 12.0,
            line_height: 20.0,
        }
    }

    /// A deliberately flat, default-looking ladder.
    pub const fn flat() -> Self {
        Self {
            title: 14.0,
            body: 14.0,
            caption: 14.0,
            line_height: 20.0,
        }
    }

    /// Strict descending order `title > body > caption`. Equal sizes degrade.
    pub fn is_ordered(&self) -> bool {
        self.title.is_finite()
            && self.body.is_finite()
            && self.caption.is_finite()
            && self.title > self.body
            && self.body > self.caption
    }

    /// `caption / title`; `0.0` when the ratio is undefined or non-finite.
    pub fn caption_ratio(&self) -> f64 {
        if !self.title.is_finite() || self.title <= 0.0 || !self.caption.is_finite() {
            return 0.0;
        }
        let r = self.caption / self.title;
        if r.is_finite() { r } else { 0.0 }
    }

    /// Both primary and muted text clear the real WCAG AA floor.
    pub fn contrast_ok(&self, theme: &ResolvedTheme) -> bool {
        theme.text_contrast() >= MIN_TEXT_CONTRAST && theme.muted_contrast() >= MIN_TEXT_CONTRAST
    }

    /// How much of the strict ordering is present (`0..=1`).
    fn ordering_component(&self) -> f64 {
        if !self.title.is_finite() || !self.body.is_finite() || !self.caption.is_finite() {
            return 0.0;
        }
        let hi = if self.title > self.body { 1.0 } else { 0.0 };
        let lo = if self.body > self.caption { 1.0 } else { 0.0 };
        0.5 * hi + 0.5 * lo
    }

    /// Trapezoid over the caption-ratio band (`0..=1`).
    fn ratio_component(&self) -> f64 {
        let r = self.caption_ratio();
        if !r.is_finite() {
            return 0.0;
        }
        if (CAPTION_RATIO_MIN..=CAPTION_RATIO_MAX).contains(&r) {
            1.0
        } else {
            let distance = if r < CAPTION_RATIO_MIN {
                CAPTION_RATIO_MIN - r
            } else {
                r - CAPTION_RATIO_MAX
            };
            clamp_unit(1.0 - distance / CAPTION_RATIO_MIN)
        }
    }

    /// Combined hierarchy component (`0..=1`); a flat ladder scores zero.
    fn component(&self) -> f64 {
        clamp_unit(self.ordering_component() * self.ratio_component())
    }
}

// ---- 3. accent budget -----------------------------------------------------

/// Accent-painted area versus the total panel surface, in logical px².
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AccentBudget {
    pub accent_area_px: f64,
    pub total_area_px: f64,
}

impl AccentBudget {
    pub const fn new(accent_area_px: f64, total_area_px: f64) -> Self {
        Self {
            accent_area_px,
            total_area_px,
        }
    }

    /// Build from a measured panel: `rows * row_height * panel_width` total and
    /// `selected_rows * row_height * panel_width` painted with the accent.
    pub fn from_rows(rows: u32, selected_rows: u32, row_height: f64, panel_width: f64) -> Self {
        let row_area = nonneg(row_height) * nonneg(panel_width);
        Self {
            accent_area_px: (selected_rows as f64) * row_area,
            total_area_px: (rows as f64) * row_area,
        }
    }

    /// Raw numbers usable as a fraction: finite, non-negative accent, positive
    /// total. Invalid input fails closed (never "restrained by accident").
    fn valid(&self) -> bool {
        self.accent_area_px.is_finite()
            && self.total_area_px.is_finite()
            && self.accent_area_px >= 0.0
            && self.total_area_px > 0.0
    }

    pub fn fraction(&self) -> f64 {
        if !self.valid() {
            return 0.0;
        }
        (self.accent_area_px / self.total_area_px).clamp(0.0, 1.0)
    }

    /// Accent occupies at most [`ACCENT_LIMIT`] of the surface.
    pub fn is_restrained(&self) -> bool {
        self.valid() && self.fraction() <= ACCENT_LIMIT
    }

    /// Full credit inside the budget, linear decay to zero at half the panel.
    fn component(&self) -> f64 {
        if !self.valid() {
            return 0.0;
        }
        let f = self.fraction();
        if f <= ACCENT_LIMIT {
            1.0
        } else {
            clamp_unit(1.0 - (f - ACCENT_LIMIT) / (0.5 - ACCENT_LIMIT))
        }
    }
}

// ---- 4. composite score ---------------------------------------------------

/// The four measured dimensions and their weighted total.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VisualScore {
    pub spacing: f64,
    pub hierarchy: f64,
    pub accent: f64,
    pub contrast: f64,
    pub total: f64,
}

impl VisualScore {
    /// All fields finite and inside `0..=1`.
    pub fn is_finite(&self) -> bool {
        [
            self.spacing,
            self.hierarchy,
            self.accent,
            self.contrast,
            self.total,
        ]
        .iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    }

    /// Whether the score clears the shipped gate's floor.
    pub fn passes(&self) -> bool {
        self.passes_floor(PASS_FLOOR)
    }

    pub fn passes_floor(&self, floor: f64) -> bool {
        self.is_finite() && floor.is_finite() && self.total >= floor
    }
}

/// Worst of primary/muted contrast, normalized over `1.0 .. 4.5` (`0..=1`).
/// Measured with the shared [`crate::oklch::contrast_ratio`] helper on the
/// resolved tokens — the same number the theme reports via `text_contrast`.
fn contrast_component_from_ratio(worst: f64) -> f64 {
    if !worst.is_finite() {
        0.0
    } else if worst >= MIN_CONTRAST {
        1.0
    } else {
        clamp_unit((worst - 1.0) / (MIN_CONTRAST - 1.0))
    }
}

fn theme_contrast_ratio(theme: &ResolvedTheme) -> f64 {
    let text = contrast_ratio(theme.panel.rgb(), theme.text.rgb());
    let muted = contrast_ratio(theme.panel.rgb(), theme.muted_text.rgb());
    if !text.is_finite() || !muted.is_finite() {
        return 0.0;
    }
    text.min(muted)
}

fn contrast_component(theme: &ResolvedTheme) -> f64 {
    contrast_component_from_ratio(theme_contrast_ratio(theme))
}

/// Fold the four dimensions into a weighted, two-decimal score.
///
/// Weights are `0.2 / 0.3 / 0.2 / 0.3` for spacing / hierarchy / accent /
/// contrast. Each component is clamped to `0..=1` and any non-finite input
/// collapses to a zero component, so the total is always finite.
pub fn score(
    scale: &SpacingScale,
    typ: &TypeHierarchy,
    budget: &AccentBudget,
    theme: &ResolvedTheme,
) -> VisualScore {
    score_with_contrast(scale, typ, budget, theme_contrast_ratio(theme))
}

/// Same weighted score, with a caller-supplied WCAG contrast ratio — for
/// example one measured from an actual rendered frame by
/// [`measure_region_contrast`].
fn score_with_contrast(
    scale: &SpacingScale,
    typ: &TypeHierarchy,
    budget: &AccentBudget,
    measured_contrast: f64,
) -> VisualScore {
    let spacing = clamp_unit(scale.discipline());
    let hierarchy = clamp_unit(typ.component());
    let accent = clamp_unit(budget.component());
    let contrast = contrast_component_from_ratio(measured_contrast);
    let raw = SPACING_WEIGHT * spacing
        + HIERARCHY_WEIGHT * hierarchy
        + ACCENT_WEIGHT * accent
        + CONTRAST_WEIGHT * contrast;
    let total = if raw.is_finite() {
        (raw.clamp(0.0, 1.0) * 100.0).round() / 100.0
    } else {
        0.0
    };
    VisualScore {
        spacing,
        hierarchy,
        accent,
        contrast,
        total,
    }
}

// ---- 5. shipped application-UI gate --------------------------------------

/// Assemble the shipped configuration and score it against the real
/// `raycast_dark` theme. A 44 px row grid, a 15/14/12 type ladder, one selected
/// row out of ten on a 470 px panel, and the preset's measured WCAG contrast.
pub fn design_theme_gate() -> VisualScore {
    let theme = DesignTheme::raycast_dark().resolve();
    let scale = SpacingScale::with_samples(4.0, &[8.0, 16.0, ROW_HEIGHT]);
    let typ = TypeHierarchy::shipped();
    let budget = AccentBudget::from_rows(
        REFERENCE_ROWS,
        REFERENCE_SELECTED_ROWS,
        ROW_HEIGHT,
        PANEL_WIDTH,
    );
    score(&scale, &typ, &budget, &theme)
}

/// Convenience: does the shipped application UI clear the gate?
pub fn shipped_design_passes() -> bool {
    design_theme_gate().passes()
}

// ---- pins -----------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::design_theme::Rgba;

    // -- spacing (4 pins) ---------------------------------------------------

    #[test]
    fn spacing_snap_rounds_14px_to_16px_grid() {
        let s = SpacingScale::default_grid();
        // Fixture control: matcher is a 4 px grid and 14 is genuinely off-grid.
        assert_eq!(s.base, 4.0);
        assert!(14.0_f64.is_finite());
        assert!(!s.is_on_grid(14.0));
        assert_eq!(s.snap(14.0), 16);
    }

    #[test]
    fn pin_spacing_on_grid_members() {
        let s = SpacingScale::default_grid();
        // Fixture control: the base divides every claimed member exactly.
        assert_eq!(s.base, 4.0);
        for px in [0.0, 4.0, 8.0, ROW_HEIGHT] {
            assert_eq!(px % s.base, 0.0, "fixture {px} must be on-grid");
        }
        for px in [0.0, 4.0, 8.0, ROW_HEIGHT] {
            assert!(s.is_on_grid(px), "{px} should be on-grid");
        }
    }

    #[test]
    fn pin_spacing_seven_is_off_grid() {
        let s = SpacingScale::default_grid();
        // Fixture control: 7 is finite and not a multiple of 4.
        assert_eq!(s.base, 4.0);
        assert!(7.0_f64.is_finite());
        assert_ne!(7.0 % 4.0, 0.0);
        assert!(!s.is_on_grid(7.0));
    }

    #[test]
    fn pin_spacing_steps_and_negative_finite_safe() {
        let s = SpacingScale::default_grid();
        // Fixture control: 44 is exactly 11 steps of 4; -7 is finite/negative.
        assert_eq!(s.steps(ROW_HEIGHT), 11);
        assert!((-7.0_f64).is_finite() && -7.0 < 0.0);
        assert_eq!(s.steps(44.0), 11);
        assert_eq!(s.steps(-7.0), -2);
        assert_eq!(s.snap(-7.0), -8);
        assert!(s.is_on_grid(-8.0));
        // Hostile values never reach paint as NaN/infinity.
        assert_eq!(s.snap(f64::NAN), 0);
        assert_eq!(s.steps(f64::INFINITY), 0);
        assert!(!s.is_on_grid(f64::NAN));
        assert!(!s.is_on_grid(f64::NEG_INFINITY));
    }

    // -- hierarchy (4 pins) -------------------------------------------------

    #[test]
    fn pin_hierarchy_is_ordered() {
        let t = TypeHierarchy::shipped();
        // Fixture control: the three sizes are finite and strictly descending.
        assert!([t.title, t.body, t.caption].iter().all(|v| v.is_finite()));
        assert!(t.title > t.body && t.body > t.caption);
        assert!(t.is_ordered());
    }

    #[test]
    fn pin_hierarchy_degrades_when_equal() {
        let good = TypeHierarchy::shipped();
        let flat = TypeHierarchy::flat();
        // Fixture control: the flat ladder really does have equal sizes.
        assert_eq!((flat.title, flat.body, flat.caption), (14.0, 14.0, 14.0));
        assert!(!flat.is_ordered());
        assert!(flat.component() < good.component());
        assert_eq!(flat.component(), 0.0);
    }

    #[test]
    fn pin_hierarchy_caption_ratio_in_band() {
        let t = TypeHierarchy::shipped();
        // Fixture control: 12/15 is 0.8, inside the declared [0.6, 0.9] band.
        assert_eq!((t.caption, t.title), (12.0, 15.0));
        assert_eq!(t.caption / t.title, 0.8);
        let r = t.caption_ratio();
        assert!(r.is_finite());
        assert!((CAPTION_RATIO_MIN..=CAPTION_RATIO_MAX).contains(&r));
    }

    #[test]
    fn pin_hierarchy_contrast_uses_real_theme() {
        let theme = DesignTheme::raycast_dark().resolve();
        let t = TypeHierarchy::shipped();
        // Fixture control: the real preset's measured contrast clears 4.5.
        assert_eq!(theme.name, "raycast_dark");
        assert!(theme.text_contrast() >= MIN_TEXT_CONTRAST);
        assert!(theme.muted_contrast() >= MIN_TEXT_CONTRAST);
        assert!(t.contrast_ok(&theme));

        let unreadable = DesignTheme {
            text: Rgba::new(0.09, 0.09, 0.11, 1.0),
            muted_text: Rgba::new(0.09, 0.09, 0.11, 1.0),
            ..DesignTheme::raycast_dark()
        }
        .resolve();
        assert!(!t.contrast_ok(&unreadable));
    }

    // -- accent (4 pins) ----------------------------------------------------

    #[test]
    fn pin_accent_restrained_900_of_8000() {
        let b = AccentBudget::new(900.0, 8000.0);
        // Fixture control: both areas finite and accent smaller than total.
        assert!(b.valid());
        assert!(b.accent_area_px < b.total_area_px);
        assert_eq!(b.fraction(), 0.1125);
        assert!(b.fraction() <= ACCENT_LIMIT);
        assert!(b.is_restrained());
        assert_eq!(b.component(), 1.0);
    }

    #[test]
    fn pin_accent_2000_of_8000_is_heavy() {
        let b = AccentBudget::new(2000.0, 8000.0);
        // Fixture control: 0.25 really is above the 0.12 budget.
        assert!(b.valid());
        assert_eq!(b.fraction(), 0.25);
        assert!(b.fraction() > ACCENT_LIMIT);
        assert!(!b.is_restrained());
        assert!(b.component() < 1.0);
    }

    #[test]
    fn pin_accent_zero_nan_and_hostile_safe() {
        // Fixture control: NaN is not finite, so it must not pass as "safe".
        assert!(!f64::NAN.is_finite());
        for bad in [
            AccentBudget::new(0.0, 0.0),
            AccentBudget::new(f64::NAN, 8000.0),
            AccentBudget::new(900.0, f64::INFINITY),
            AccentBudget::new(-5.0, 8000.0),
        ] {
            assert!(!bad.valid());
            assert!(!bad.is_restrained());
            assert_eq!(bad.fraction(), 0.0);
            assert_eq!(bad.component(), 0.0);
        }
        let zero = AccentBudget::new(0.0, 8000.0);
        assert!(zero.valid());
        assert!(zero.is_restrained());
    }

    #[test]
    fn pin_accent_from_rows_measurement() {
        // Fixture control: 10 * 44 * 470 really is 206800 px².
        assert_eq!(
            (REFERENCE_ROWS as f64 * ROW_HEIGHT * PANEL_WIDTH),
            206_800.0
        );
        let b = AccentBudget::from_rows(
            REFERENCE_ROWS,
            REFERENCE_SELECTED_ROWS,
            ROW_HEIGHT,
            PANEL_WIDTH,
        );
        assert_eq!(b.total_area_px, 206_800.0);
        assert_eq!(b.accent_area_px, 20_680.0);
        assert!((b.fraction() - 0.1).abs() < 1e-12);
        assert!(b.is_restrained());
    }

    // -- composite score (4 pins) ------------------------------------------

    fn good_inputs() -> (SpacingScale, TypeHierarchy, AccentBudget, ResolvedTheme) {
        (
            SpacingScale::with_samples(4.0, &[8.0, 16.0, ROW_HEIGHT]),
            TypeHierarchy::shipped(),
            AccentBudget::from_rows(10, 1, ROW_HEIGHT, PANEL_WIDTH),
            DesignTheme::raycast_dark().resolve(),
        )
    }

    #[test]
    fn pin_score_good_config_scores_high() {
        let (s, t, b, theme) = good_inputs();
        // Fixture control: each dimension is independently perfect first.
        assert_eq!(s.discipline(), 1.0);
        assert_eq!(t.component(), 1.0);
        assert_eq!(b.component(), 1.0);
        assert_eq!(contrast_component(&theme), 1.0);
        let v = score(&s, &t, &b, &theme);
        assert_eq!(
            (v.spacing, v.hierarchy, v.accent, v.contrast),
            (1.0, 1.0, 1.0, 1.0)
        );
        assert!(v.total >= PASS_FLOOR);
        assert_eq!(v.total, 1.0);
        assert!(v.passes());
    }

    #[test]
    fn pin_score_default_like_config_scores_low() {
        let theme = DesignTheme::raycast_dark().resolve();
        let flat = SpacingScale::with_samples(4.0, &[7.0, 15.0, 10.0]);
        let typ = TypeHierarchy::flat();
        let heavy = AccentBudget::new(4000.0, 8000.0);
        // Fixture control: this is genuinely off-grid, flat and heavy.
        assert_eq!(flat.discipline(), 0.0);
        assert!(!typ.is_ordered());
        assert!(!heavy.is_restrained());
        assert_eq!(heavy.fraction(), 0.5);
        let v = score(&flat, &typ, &heavy, &theme);
        assert!(v.total < DEFAULT_LOOK_CEILING);
        assert!(v.total < PASS_FLOOR);
        assert!(!v.passes());
    }

    #[test]
    fn pin_score_is_monotonic_in_each_component() {
        let theme = DesignTheme::raycast_dark().resolve();
        let base_scale = SpacingScale::with_samples(4.0, &[7.0]);
        let base_typ = TypeHierarchy::flat();
        let base_budget = AccentBudget::new(2000.0, 8000.0);
        // Fixture control: baseline is imperfect but finite and below 1.0.
        let base = score(&base_scale, &base_typ, &base_budget, &theme);
        assert!(base.is_finite());
        assert!(base.total < 1.0);
        assert_eq!(base.spacing, 0.0);
        assert_eq!(base.hierarchy, 0.0);

        let better_spacing = SpacingScale::with_samples(4.0, &[8.0]);
        assert!(score(&better_spacing, &base_typ, &base_budget, &theme).total > base.total);
        assert!(
            score(&base_scale, &TypeHierarchy::shipped(), &base_budget, &theme).total > base.total
        );
        assert!(
            score(
                &base_scale,
                &base_typ,
                &AccentBudget::new(900.0, 8000.0),
                &theme
            )
            .total
                > base.total
        );
    }

    #[test]
    fn pin_score_finite_safe_on_hostile_inputs() {
        // Fixture control: hostile values really are non-finite.
        assert!(f64::NAN.is_nan() && f64::INFINITY.is_infinite());
        let theme = DesignTheme::raycast_dark().resolve();
        let hostile = score(
            &SpacingScale::with_samples(f64::NAN, &[f64::NAN, f64::INFINITY]),
            &TypeHierarchy {
                title: f64::NAN,
                body: f64::INFINITY,
                caption: f64::NAN,
                line_height: 0.0,
            },
            &AccentBudget::new(f64::NAN, f64::INFINITY),
            &theme,
        );
        assert!(hostile.is_finite());
        assert_eq!(hostile.total, 0.3); // only the real theme's contrast survives
        assert!(!hostile.passes());
    }

    // -- shipped application UI (1 pin) -------------------------------------

    #[test]
    fn pin_shipped_design_gate_is_above_floor() {
        let theme = DesignTheme::raycast_dark().resolve();
        // Fixture control: the shipped ingredients are the real ones.
        assert_eq!(theme.name, "raycast_dark");
        assert!(theme.is_valid());
        assert_eq!(
            SpacingScale::default_grid().snap(ROW_HEIGHT as i32 as f64),
            ROW_HEIGHT as i32
        );
        assert_eq!(
            AccentBudget::from_rows(
                REFERENCE_ROWS,
                REFERENCE_SELECTED_ROWS,
                ROW_HEIGHT,
                PANEL_WIDTH
            )
            .fraction(),
            0.1
        );
        let v = design_theme_gate();
        assert!(v.is_finite());
        assert_eq!(
            (v.spacing, v.hierarchy, v.accent, v.contrast),
            (1.0, 1.0, 1.0, 1.0)
        );
        assert!(v.total >= PASS_FLOOR);
        assert_eq!(v.total, 1.0);
        assert!(shipped_design_passes());
    }
}
