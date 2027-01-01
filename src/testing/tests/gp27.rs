use super::*;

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

#[test]
fn command_palette_exposes_query_and_rows_in_report_and_a11y() {
    use crate::view::{CommandEntry, CommandPaletteView, View};

    for (placeholder, label_a, label_b, cat, hint) in [
        (
            "コマンド・エフェクト・レイヤーを検索…",
            "ブラーを追加",
            "書き出し",
            "エフェクト",
            "Ctrl+E",
        ),
        (
            "Search commands, effects, layers…",
            "Add Blur",
            "Export",
            "Effects",
            "Ctrl+E",
        ),
    ] {
        let mut harness = UiTestHarness::from_view_factory(
            move || View::Frame {
                width: Some(360),
                height: Some(312),
                animation: None,
                child: Box::new(View::CommandPalette(
                    CommandPaletteView::new([
                        CommandEntry::new("fx.blur", label_a)
                            .with_category(cat)
                            .with_hint(hint),
                        CommandEntry::new("file.export", label_b).with_disabled(true),
                    ])
                    .action_id("run_cmd")
                    .placeholder(placeholder),
                )),
            },
            crate::app::Viewport {
                width: 640,
                height: 480,
            },
            1.0,
        )
        .expect("harness builds");

        let report = harness.measurement_report().expect("report builds");
        let palette = report
            .nodes
            .iter()
            .find(|n| n.kind == "command_palette")
            .expect("palette node exists");
        let pb = palette.geometry.expect("palette geometry").bounds;

        let query = report
            .nodes
            .iter()
            .find(|n| n.kind == "command_palette_query")
            .expect("palette query node exists");
        assert_eq!(query.label.as_deref(), Some(placeholder));
        let qb = query.geometry.expect("query geometry").bounds;
        assert!(qb[0] >= pb[0] - 0.5 && qb[1] >= pb[1] - 0.5);
        assert!(qb[0] + qb[2] <= pb[0] + pb[2] + 0.5 && qb[1] + qb[3] <= pb[1] + pb[3] + 0.5);

        let items: Vec<_> = report
            .nodes
            .iter()
            .filter(|n| n.kind == "command_palette_item")
            .collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].label.as_deref(), Some(label_a));
        let a11y_0 = items[0].accessibility_name.as_deref().unwrap_or("");
        assert!(a11y_0.contains(label_a) && a11y_0.contains(cat) && a11y_0.contains(hint));
        assert_eq!(items[1].label.as_deref(), Some(label_b));
        for item in &items {
            let rb = item.geometry.expect("row geometry").bounds;
            assert!(rb[0] >= pb[0] - 0.5 && rb[1] >= pb[1] - 0.5);
            assert!(rb[0] + rb[2] <= pb[0] + pb[2] + 0.5 && rb[1] + rb[3] <= pb[1] + pb[3] + 0.5);
        }

        let a11y = harness.audit_accessibility();
        assert!(
            a11y.nodes
                .iter()
                .any(|n| n.role == "TextInput" && n.label.as_deref() == Some(placeholder)),
            "a11y audit must include palette query TextInput: {a11y:?}"
        );
        assert!(
            a11y.nodes
                .iter()
                .any(|n| n.role == "ListItem"
                    && n.label.as_deref().is_some_and(|l| l.contains(label_a))),
            "a11y audit must include palette row ListItem: {a11y:?}"
        );
        assert_eq!(a11y.unlabeled_interactive_count, 0);
    }
}

#[test]
fn ime_commit_reports_false_when_palette_rejects_control_only_text() {
    let source = r#"
app PaletteImeReject {
  window { title: "P" size: 400, 300 min_size: 300, 200 }
  action run_command;
  view {
    CommandPalette(action: run_command, placeholder: "search commands") {
      Command("a", "Alpha")
    }
  }
}
"#;
    let runtime = crate::lang::compile("palette_ime_reject.ame", source).expect("compiles");
    let mut harness = UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 400,
            height: 300,
        },
    )
    .expect("harness builds");
    assert!(
        harness
            .type_text_in_field("search commands", "abc")
            .expect("type dispatches")
    );
    assert!(
        !harness.ime_commit("\u{0000}").expect("commit dispatches"),
        "control-only text must not report a successful palette commit"
    );
}
