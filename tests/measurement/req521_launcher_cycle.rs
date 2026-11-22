//! REQ-521 pin: the full resident-launcher cycle in one headless test.
//!
//! Discriminating properties: standby drops *real* `Arc` handles (not counters),
//! show rebuilds an equivalent scene with fresh handles, every rapid key
//! updates both query and results against an independent reference, each filter
//! frame carries a 120fps budget and stays under it, Escape drops the handles
//! again, and the few-MB `BudgetGuard` both passes in-limit values and rejects
//! an over-limit binary.

use std::sync::Arc;

use ame_ui::{
    KeyModifiers,
    global_hotkey::{BudgetLimits, BudgetMeasurements, BudgetMetric, FocusState, HotkeyEvent},
    launcher_cycle::{Command, FRAME_BUDGET_MS, LauncherCycle, LauncherPhase, QueryKey},
    resident_lifecycle::{ResourceSnapshot, SceneSpec},
};

fn palette() -> Vec<Command> {
    vec![
        Command::new("settings", "Open Settings", ["prefs", "config"]),
        Command::new("files", "Open Files", ["finder"]),
        Command::new("quit", "Quit Launcher", ["exit"]),
    ]
}

fn show_event() -> HotkeyEvent {
    HotkeyEvent::new(
        "Space",
        KeyModifiers {
            super_key: true,
            shift: true,
            ..KeyModifiers::default()
        },
    )
}

/// Reference filter independent of `Command::matches`: an implementation that
/// drops keys, mis-handles Backspace or filters only once per burst diverges.
fn reference_ids(commands: &[Command], query: &str) -> Vec<String> {
    let needle = query.trim().to_lowercase();
    commands
        .iter()
        .filter(|command| {
            needle.is_empty()
                || command.title.to_lowercase().contains(&needle)
                || command
                    .keywords
                    .iter()
                    .any(|word| word.to_lowercase().contains(&needle))
        })
        .map(|command| command.id.clone())
        .collect()
}

#[test]
fn req521_full_cycle_standby_show_filter_escape_and_budget() {
    // -- 1. boot standby: the process is resident but holds no GPU handles ---
    let commands = palette();
    let mut launcher = LauncherCycle::new(SceneSpec::sample(), commands.clone());
    assert_eq!(launcher.phase(), LauncherPhase::Standby);
    assert_eq!(launcher.live_resource_count(), 0);
    let boot_witnesses = launcher.boot_witnesses();
    assert_eq!(boot_witnesses.len(), 4, "sample scene has four resources");
    assert!(
        boot_witnesses.iter().all(|w| w.upgrade().is_none()),
        "standby must drop the real resource allocations, not just counters"
    );
    // No window in standby: keys and Escape do nothing.
    assert!(launcher.press_key(QueryKey::character('o'), 5.0).is_none());
    assert!(!launcher.on_escape());
    assert_eq!(launcher.stats().escape_returns, 0);

    // -- 2. global hotkey restores an equivalent scene from standby ----------
    let activation = launcher
        .on_hotkey(&show_event(), FocusState::Unfocused)
        .expect("registered show chord fires while unfocused");
    assert!(
        activation.activate_window,
        "unfocused activation must ask the host to raise the window"
    );
    assert!(
        activation.restored,
        "standby -> show must rebuild resources"
    );
    assert_eq!(launcher.phase(), LauncherPhase::Shown);
    let baseline = launcher.resource_snapshot();
    assert_eq!(baseline.len(), 4);
    let shown_witnesses = launcher.shown_witnesses();
    assert!(shown_witnesses.iter().all(|w| Arc::strong_count(w) == 2));
    assert!(
        boot_witnesses.iter().all(|w| w.upgrade().is_none()),
        "show must not resurrect the boot handles"
    );
    assert_eq!(launcher.query(), "");
    assert_eq!(launcher.result_ids(), reference_ids(&commands, ""));
    assert_eq!(launcher.stats().show_activations, 1);

    // Wrong chord and duplicate activation must not change the cycle.
    assert!(
        launcher
            .on_hotkey(
                &HotkeyEvent::new("Space", KeyModifiers::default()),
                FocusState::Unfocused,
            )
            .is_none(),
        "modifier mismatch must not fire the show chord"
    );
    let duplicate = launcher
        .on_hotkey(&show_event(), FocusState::Focused)
        .expect("global delivery is focus-independent");
    assert!(!duplicate.restored);
    assert!(!duplicate.activate_window);
    assert_eq!(launcher.stats().show_activations, 1);

    // -- 3. rapid filter keys, one budgeted frame each at 120fps -------------
    let burst = [
        QueryKey::character('z'), // a wrong key: no matches
        QueryKey::backspace(),    // correction: back to the full palette
        QueryKey::character('o'),
        QueryKey::character('p'),
        QueryKey::character('e'),
        QueryKey::character('n'),
        QueryKey::character(' '),
        QueryKey::character('s'),
        QueryKey::character('e'),
        QueryKey::character('t'),
        QueryKey::character('t'),
        QueryKey::character('i'),
        QueryKey::character('n'),
        QueryKey::character('g'),
        QueryKey::character('s'),
    ];
    assert!((FRAME_BUDGET_MS - 1000.0 / 120.0).abs() < 1e-12);
    assert!(FRAME_BUDGET_MS < 10.0, "120fps, not a 60fps budget");

    let mut reference_query = String::new();
    for (index, key) in burst.iter().cloned().enumerate() {
        match key {
            QueryKey::Char(value) => reference_query.push(value),
            QueryKey::Backspace => {
                reference_query.pop();
            }
        }
        let frame_ms = 5.0 + (index % 5) as f64 * 0.6; // 5.0..=7.4ms, under 8.33ms
        assert!(frame_ms < FRAME_BUDGET_MS);
        let frame = launcher
            .press_key(key, frame_ms)
            .expect("shown launcher filters every rapid key");

        assert_eq!(
            frame.query, reference_query,
            "no key may be dropped/reordered"
        );
        assert_eq!(
            frame.result_ids,
            reference_ids(&commands, &reference_query),
            "query '{reference_query}' must filter the palette immediately"
        );
        assert_eq!(frame.hits + frame.misses, commands.len() as u64);
    }

    assert_eq!(launcher.query(), "open settings");
    assert_eq!(launcher.result_ids(), vec!["settings".to_owned()]);
    assert_eq!(launcher.stats().filter_keys, burst.len());
    assert_eq!(launcher.stats().filter_frames, burst.len());

    let report = launcher.filter_report();
    assert_eq!(report.frame_count(), burst.len());
    let expected_timings: Vec<f64> = (0..burst.len())
        .map(|index| 5.0 + (index % 5) as f64 * 0.6)
        .collect();
    assert_eq!(
        report.frame_timings(),
        expected_timings,
        "the report must carry the supplied timings, not just a pass flag"
    );
    assert_eq!(report.exceeded_budgets(), 0);
    assert!(report.all_within_budget());
    assert!(report.worst_frame_ms() < FRAME_BUDGET_MS);
    for record in &report.records {
        assert_eq!(
            record.frame_budget_ms,
            Some(FRAME_BUDGET_MS),
            "every filter frame must carry the 120fps budget"
        );
    }
    // Re-activating while shown must not wipe an in-progress filter.
    assert!(
        launcher
            .on_hotkey(&show_event(), FocusState::Focused)
            .is_some()
    );
    assert_eq!(launcher.query(), "open settings");

    // -- 4. Escape returns to standby and really releases the handles --------
    assert!(
        shown_witnesses.iter().all(|w| Arc::strong_count(w) == 2),
        "resources must still be live just before Escape"
    );
    assert!(launcher.on_escape());
    assert_eq!(launcher.phase(), LauncherPhase::Standby);
    assert_eq!(launcher.live_resource_count(), 0);
    assert_eq!(launcher.resource_snapshot(), ResourceSnapshot::default());
    assert!(
        shown_witnesses.iter().all(|w| Arc::strong_count(w) == 1),
        "Escape must drop the actual GPU resource handles"
    );
    assert!(boot_witnesses.iter().all(|w| w.upgrade().is_none()));
    assert_eq!(launcher.query(), "", "query cleared for the next show");
    assert!(launcher.result_ids().is_empty());
    assert_eq!(launcher.stats().escape_returns, 1);
    assert!(!launcher.on_escape(), "a second Escape is a no-op");
    assert_eq!(launcher.stats().escape_returns, 1);

    // -- 5. the cycle closes and repeats with fresh, equivalent resources ----
    assert!(
        launcher
            .on_hotkey(&show_event(), FocusState::Unfocused)
            .unwrap()
            .restored
    );
    assert_eq!(launcher.phase(), LauncherPhase::Shown);
    assert_eq!(
        launcher.resource_snapshot(),
        baseline,
        "equivalent scene restored"
    );
    let second_witnesses = launcher.shown_witnesses();
    assert!(second_witnesses.iter().all(|w| Arc::strong_count(w) == 2));
    assert!(
        shown_witnesses.iter().all(|w| Arc::strong_count(w) == 1),
        "re-show uses fresh handles, never the escaped ones"
    );
    assert!(launcher.on_escape());
    assert_eq!(launcher.phase(), LauncherPhase::Standby);
    assert!(second_witnesses.iter().all(|w| Arc::strong_count(w) == 1));
    assert_eq!(launcher.stats().show_activations, 2);
    assert_eq!(launcher.stats().escape_returns, 2);

    // -- 6. few-MB budget: within limits, and the guard really discriminates -
    let limits = BudgetLimits::minimal();
    assert!(
        limits.max_binary_bytes <= 8 * 1024 * 1024,
        "few-MB binary limit"
    );
    assert!(limits.max_idle_memory_bytes <= 12 * 1024 * 1024);
    assert!(limits.max_cold_start_ms <= 150);
    let measured = BudgetMeasurements {
        binary_bytes: 4 * 1024 * 1024 + 384 * 1024,
        idle_memory_bytes: 5 * 1024 * 1024 + 256 * 1024,
        cold_start_ms: 92,
    };
    assert!(measured.binary_bytes <= limits.max_binary_bytes);
    assert!(measured.idle_memory_bytes <= limits.max_idle_memory_bytes);
    assert!(measured.cold_start_ms <= limits.max_cold_start_ms);
    assert_eq!(launcher.budget_guard().limits(), limits);

    let report = launcher.evaluate_budget(measured);
    assert!(report.passed(), "{:?}", report.violations());
    assert!(report.violations().is_empty());

    let over = launcher.evaluate_budget(BudgetMeasurements {
        binary_bytes: limits.max_binary_bytes + 1,
        ..measured
    });
    assert!(
        !over.passed(),
        "a stub guard that always passes must fail here"
    );
    assert_eq!(over.violations()[0].metric, BudgetMetric::BinarySize);
    assert_eq!(over.violations()[0].measured, limits.max_binary_bytes + 1);
}
