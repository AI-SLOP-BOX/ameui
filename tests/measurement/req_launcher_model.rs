//! Pin for the pure launcher data/command model.
//!
//! Discriminating properties: a single query ranks exact > prefix > fuzzy
//! subsequence (tiers survive recency boosts); keyword aliases match on their
//! own lower tiers; boosting a recent id changes both the scored order and the
//! empty-query recents; the category filter and result cap apply to both paths;
//! and equal totals fall back to registration order. Scoring is a pure function
//! of the model, so every assertion is reproducible without a UI or a clock.

use ame_ui::launcher_model::{
    ActionKind, Command, DEFAULT_MAX_RESULTS, LauncherModel, SCORE_EXACT_TITLE,
    SCORE_EXACT_KEYWORD, SCORE_PREFIX_KEYWORD, SCORE_PREFIX_TITLE,
    SCORE_SUBSEQUENCE_TITLE, WEIGHT_LIMIT,
};

fn ids(results: &[ame_ui::launcher_model::RankedCommand]) -> Vec<&str> {
    results.iter().map(|ranked| ranked.id()).collect()
}

#[test]
fn exact_prefix_subsequence_ranking_is_strict_and_stable() {
    let model = LauncherModel::new(vec![
        Command::new("cph", "Copenhagen"),   // fuzzy subsequence: o..p..e..n
        Command::new("file", "Open File"),   // title prefix
        Command::new("exact", "open")        // exact title
            .category("System")
            .icon('⚙')
            .action(ActionKind::SystemSetting),
    ]);

    let results = model.search("open");
    assert_eq!(ids(&results), ["exact", "file", "cph"]);
    assert_eq!(results[0].score, SCORE_EXACT_TITLE);
    assert_eq!(results[1].score, SCORE_PREFIX_TITLE);
    assert!(
        results[2].score >= SCORE_SUBSEQUENCE_TITLE,
        "fuzzy hit must land in the subsequence tier, got {}",
        results[2].score
    );
    assert!(results[0].score > results[1].score);
    assert!(results[1].score > results[2].score);

    // All command fields survive ranking; the model is a data carrier too.
    assert_eq!(results[0].title(), "open");
    assert_eq!(results[0].command.category, "System");
    assert_eq!(results[0].command.icon, '⚙');
    assert_eq!(results[0].command.action, ActionKind::SystemSetting);

    // Case-insensitive and repeatable; no hidden mutation between searches.
    assert_eq!(ids(&model.search("OPEN")), ["exact", "file", "cph"]);
    assert_eq!(ids(&model.search("open")), ids(&results));
}

#[test]
fn keyword_aliases_match_on_their_own_lower_tiers() {
    let model = LauncherModel::new(vec![
        Command::new("helper", "Something").keyword("settings-extended"),
        Command::new("alias", "Preferences").keyword("settings"),
        Command::new("exact", "Settings"),
    ]);
    let results = model.search("settings");
    assert_eq!(ids(&results), ["exact", "alias", "helper"]);
    assert_eq!(results[1].score, SCORE_EXACT_KEYWORD);
    assert_eq!(results[2].score, SCORE_PREFIX_KEYWORD);
    // "Preferences" is not itself a subsequence of the query, so the alias is
    // the sole reason this command matched.
    assert!(!results[1].command.title.to_lowercase().contains("settings"));
}

#[test]
fn weight_and_registration_order_break_ties_within_a_tier() {
    let model = LauncherModel::new(vec![
        Command::new("low", "Open Low").weight(0),
        Command::new("high", "Open High").weight(1_000), // clamped to +32
        Command::new("tie1", "Open Tie").weight(0),
        Command::new("tie2", "Open Tie").weight(0),
    ]);
    let results = model.search("open");
    assert_eq!(ids(&results), ["high", "low", "tie1", "tie2"]);
    assert_eq!(results[0].score, SCORE_PREFIX_TITLE + WEIGHT_LIMIT);
    assert_eq!(results[1].score, results[2].score);
    assert_eq!(results[2].score, results[3].score);
}

#[test]
fn recent_boost_changes_scored_order_but_not_tiers() {
    let mut model = LauncherModel::new(vec![
        Command::new("files", "Open Files"),
        Command::new("settings", "Open Settings"),
        Command::new("exact", "open"),
    ]);

    // Equal prefix tiers tie on registration order initially.
    assert_eq!(ids(&model.search("open")), ["exact", "files", "settings"]);
    assert!(model.recent_ids().is_empty());

    assert!(model.boost_recent("settings"));
    assert_eq!(model.recent_ids(), ["settings"]);
    assert_eq!(ids(&model.search("open")), ["exact", "settings", "files"]);
    let boosted = model.search("open");
    assert!(
        boosted[1].score > boosted[2].score,
        "the boosted peer must outscore its unboosted peer"
    );
    // A recency boost cannot promote a prefix above an exact title match.
    assert_eq!(boosted[0].id(), "exact");

    // Empty query returns recents only, in recency order.
    assert_eq!(ids(&model.search("")), ["settings"]);
    assert_eq!(ids(&model.search("   ")), ["settings"]);

    // Re-boosting moves the id to the front of both recents and the search.
    assert!(model.boost_recent("files"));
    assert_eq!(model.recent_ids(), ["files", "settings"]);
    assert_eq!(ids(&model.search("open")), ["exact", "files", "settings"]);
    assert_eq!(ids(&model.search("")), ["files", "settings"]);

    // Unknown ids are ignored; a second boost of the same id is idempotent.
    assert!(!model.boost_recent("missing"));
    assert!(model.boost_recent("files"));
    assert_eq!(model.recent_ids(), ["files", "settings"]);
}

#[test]
fn category_filter_and_max_results_apply_to_both_search_paths() {
    let palette = vec![
        Command::new("a", "Open Alpha").category("Files"),
        Command::new("b", "Open Beta").category("System"),
        Command::new("c", "Open Gamma").category("Files"),
        Command::new("d", "Open Delta").category("Files"),
    ];
    let mut model = LauncherModel::new(palette.clone());
    assert_eq!(model.max_results(), DEFAULT_MAX_RESULTS);
    assert_eq!(ids(&model.search("open")), ["a", "b", "c", "d"]);

    model.set_category_filter("FILES"); // case-insensitive, stored lower-cased
    assert_eq!(model.category_filter(), Some("files"));
    assert_eq!(ids(&model.search("open")), ["a", "c", "d"]);

    model.set_max_results(2);
    assert_eq!(model.max_results(), 2);
    assert_eq!(ids(&model.search("open")), ["a", "c"]);

    model.clear_category_filter();
    assert_eq!(model.category_filter(), None);
    assert_eq!(ids(&model.search("open")), ["a", "b"]);

    assert_eq!(LauncherModel::with_max_results(palette, 2).max_results(), 2);
    let mut capped = LauncherModel::new(vec![
        Command::new("a", "Open Alpha").category("Files"),
        Command::new("b", "Open Beta").category("System"),
        Command::new("c", "Open Gamma").category("Files"),
        Command::new("d", "Open Delta").category("Files"),
    ]);
    assert_eq!(ids(&capped.search("")), Vec::<&str>::new());

    capped.set_category_filter("Files");
    assert!(capped.boost_recent("a"));
    assert!(capped.boost_recent("c")); // recents: c, a
    assert!(capped.boost_recent("b")); // System entry is filtered out below
    assert_eq!(ids(&capped.search("")), ["c", "a"]);
    capped.set_max_results(1);
    assert_eq!(ids(&capped.search("")), ["c"]);
    capped.clear_category_filter();
    assert_eq!(ids(&capped.search("")), ["b"]);
}
