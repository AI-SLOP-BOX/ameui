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
