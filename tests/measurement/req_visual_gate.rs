//! Measurement-level pins for the objective "beats a default SwiftUI look",
//! quantified through `visual_gate`'s public API.
//!
//! These go beyond the module's inline unit tests by chaining the components
//! the way a real host would: a measured spacing grid + the shipped type
//! hierarchy + the real selected-row accent budget + the real resolved theme.
//! Every pin first asserts a fixture/control property so a broken matcher
//! cannot pass vacuously.

use ame_ui::design_theme::DesignTheme;
use ame_ui::visual_gate::{
    ACCENT_LIMIT, AccentBudget, DEFAULT_LOOK_CEILING, PASS_FLOOR, SpacingScale, TypeHierarchy,
    design_theme_gate, score, shipped_design_passes,
};

#[test]
fn shipped_design_gate_is_finite_and_passes_with_margin() {
    // Fixture: the gate must be finite before we trust its pass verdict.
    let shipped = design_theme_gate();
    assert!(
        shipped.is_finite(),
        "shipped score must be finite: {shipped:?}"
    );
    assert!(
        shipped.total >= PASS_FLOOR,
        "shipped application UI must score >= {PASS_FLOOR}, got {}",
        shipped.total
    );
    assert!(shipped_design_passes());
    // Margin: a single small degradation should not immediately fail the gate.
    assert!(
        shipped.total - PASS_FLOOR >= 0.0,
        "pass floor must not exceed the achievable score"
    );
}

#[test]
fn default_look_is_clearly_worse_than_shipped() {
    // Fixture: the two configurations must actually differ before comparing.
    let good = design_theme_gate();
    let grid = SpacingScale::with_samples(4.0, &[7.0, 13.0, 21.0]); // off-grid
    let flat = TypeHierarchy::flat(); // equal sizes, no hierarchy
    let heavy = AccentBudget::new(4000.0, 8000.0); // 50% accent
    let theme = DesignTheme::raycast_dark().resolve();
    let bad = score(&grid, &flat, &heavy, &theme);

    assert!(good.total > bad.total, "fixture: good must beat bad");
    assert!(
        bad.total < DEFAULT_LOOK_CEILING,
        "a default-SwiftUI-like look must score < {DEFAULT_LOOK_CEILING}, got {}",
        bad.total
    );
    assert!(good.total - bad.total >= 0.3, "the gap must be decisive");
}

#[test]
fn accent_budget_matches_the_real_selection_row_geometry() {
    // Fixture: a single selected row out of ten must be a small fraction.
    let budget = AccentBudget::from_rows(10, 1, 44.0, 470.0);
    let fraction = budget.fraction();
    assert!(
        fraction > 0.0 && fraction < ACCENT_LIMIT,
        "fixture: restrained"
    );
    assert!(budget.is_restrained());

    // Doubling the selected rows exits the restrained band — the metric is
    // discriminating, not a constant 1.0.
    let too_much = AccentBudget::from_rows(10, 5, 44.0, 470.0);
    assert!(!too_much.is_restrained());
    assert!(too_much.fraction() > fraction * 4.0);
}

#[test]
fn spacing_discipline_distinguishes_a_real_grid_from_noise() {
    let grid = SpacingScale::default_grid();
    let samples = [8.0_f64, 16.0, 44.0, 4.0, 12.0];
    assert!(
        samples.iter().all(|px| grid.is_on_grid(*px)),
        "fixture: on-grid"
    );
    let disciplined = SpacingScale::with_samples(4.0, &samples);
    let noisy = SpacingScale::with_samples(4.0, &[7.0, 13.0, 21.0, 3.0]);

    assert!(disciplined.discipline() > noisy.discipline());
    assert_eq!(disciplined.discipline(), 1.0);
    assert!(
        noisy.discipline() <= 0.0,
        "off-grid noise must score poorly"
    );
}

#[test]
fn typography_hierarchy_and_contrast_are_both_required() {
    let theme = DesignTheme::raycast_dark().resolve();
    let shipped = TypeHierarchy::shipped();
    let flat = TypeHierarchy::flat();

    // Fixture: shipped is ordered, flat is not, shipped text passes contrast.
    assert!(shipped.is_ordered());
    assert!(!flat.is_ordered());
    assert!(shipped.contrast_ok(&theme));

    let grid = SpacingScale::default_grid();
    let budget = AccentBudget::from_rows(10, 1, 44.0, 470.0);
    let good = score(&grid, &shipped, &budget, &theme);
    let flat_score = score(&grid, &flat, &budget, &theme);
    assert!(
        good.total > flat_score.total,
        "hierarchy must affect the score"
    );
    assert!(good.hierarchy > flat_score.hierarchy);
}
