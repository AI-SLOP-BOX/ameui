#![allow(unused_imports)]
use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[test]
fn palette_search_accepts_type_and_ime_as_measure_target() {
    let source = r#"
app PaletteProbe {
  window { title: "P" size: 400, 300 min_size: 300, 200 }
  action run_command;
  view {
CommandPalette(action: run_command, placeholder: "search commands") {
  Command("a", "Alpha")
  Command("b", "Beta")
}
  }
}
"#;
    let runtime = crate::lang::compile("palette_probe.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");

    // `amec measure --type "search commands=..."` resolves the palette
    // search row by placeholder (REQ-404).
    assert!(
        harness
            .type_text_in_field("search commands", "タイムライン")
            .expect("type dispatches"),
        "palette accepts supplied text"
    );
    let (_, query) = harness
        .renderer
        .focused_palette_query(&mut harness.state)
        .expect("palette focused with a query");
    assert_eq!(query, "タイムライン");

    // IME preedit + commit also route into the palette query.
    assert!(
        harness
            .ime_preedit("予定".to_owned(), Some((0, 2)))
            .expect("preedit dispatches")
    );
    assert!(harness.ime_commit("予定").expect("commit dispatches"));
    let (_, query) = harness
        .renderer
        .focused_palette_query(&mut harness.state)
        .expect("palette focused after commit");
    assert!(
        query.contains("予定"),
        "IME commit lands in palette query: {query}"
    );
}

#[test]
fn palette_query_is_ime_allowed_and_click_target() {
    use crate::widgets::{ime_allowed_for_focus, palette_label_matches};

    // Pure focus-routing helper: a palette owns IME just like a text field.
    assert!(ime_allowed_for_focus(false, false, true, false));
    assert!(ime_allowed_for_focus(true, false, false, false));
    assert!(!ime_allowed_for_focus(false, false, false, false));
    // Placeholder is the interactive label for `--click`.
    assert!(palette_label_matches(
        Some("Search commands…"),
        "Search commands…"
    ));
    assert!(!palette_label_matches(Some("Search commands…"), "other"));

    let source = r#"
app CpIme {
  window { title: "CpIme" size: 640, 480 min_size: 320, 240 }
  action run_cmd;
  view {
CommandPalette(action: run_cmd, placeholder: "Search commands...") {
  Command("cmd1", "日本語コマンド")
  Command("cmd2", "Other")
}
  }
}
"#;
    let runtime = crate::lang::compile("cp_ime.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");

    // `--click "Search commands..."` resolves the palette query row.
    let target = harness
        .find_interactive("Search commands...")
        .expect("palette placeholder is a click target");
    assert!(harness.click_interactive(target).expect("click dispatches"));

    // After typing, the palette owns IME (REQ-411).
    assert!(
        harness
            .type_text_in_field("Search commands...", "日本語")
            .expect("type dispatches")
    );
    assert!(
        harness.ime_allowed(),
        "palette query must allow IME after typing (REQ-411)"
    );
}
