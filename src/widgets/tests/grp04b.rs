use super::*;

#[test]
fn command_palette_filter_ranks_prefixes_then_subsequences() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("a", "Export Render"),
        CommandEntry::new("b", "Save Project"),
        CommandEntry::new("c", "Open Recent"),
    ];
    // Empty queries without history keep declaration order.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &[]),
        vec![0, 1, 2]
    );
    // Prefix matches win over later substring matches.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "open", &[]),
        vec![2]
    );
    // Fuzzy subsequence matches still find the command.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "svprj", &[]),
        vec![1]
    );
    // Whitespace is trimmed, and misses return nothing.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "  save ", &[]),
        vec![1]
    );
    assert!(crate::widgets::palette_filter(&commands, "zzz", &[]).is_empty());
    // Hints match last.
    let hinted = [CommandEntry::new("a", "Render").with_hint("⌘R")];
    assert_eq!(crate::widgets::palette_filter(&hinted, "r", &[]), vec![0]);
}

#[test]
fn command_palette_filter_matches_category_after_label_and_hint_within_scope() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.save", "Save Project").with_category("File"),
        CommandEntry::new("nav.open", "Go To Symbol")
            .with_hint("Jump")
            .with_category("Navigation"),
        CommandEntry::new("file.nav_help", "Navigation Guide").with_category("Help"),
    ];
    // Case-insensitive category match includes commands whose label/hint don't match,
    // while ranking label and hint matches ahead of category-only matches.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "NAVIGATION", &[]),
        vec![2, 1]
    );
    // Scoped `id:` query still restricts category matches to the active scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "nav:navigation", &[]),
        vec![1]
    );
    assert!(crate::widgets::palette_filter(&commands, "file:navigation", &[]).contains(&2));
    assert!(!crate::widgets::palette_filter(&commands, "file:navigation", &[]).contains(&1));
}

#[test]
fn command_palette_autofocus_in_rust_and_ame() {
    use crate::view::{CommandEntry, CommandPaletteView, View};
    let make_tree = |autofocus: bool| {
        View::CommandPalette(
            CommandPaletteView::new([
                CommandEntry::new("file.save", "Save Project"),
                CommandEntry::new("file.open", "Open Recent"),
            ])
            .autofocus(autofocus),
        )
        .build()
        .expect("palette builds")
        .tree
    };
    let ctx = StateContext::default();
    let mut states = ctx.view_state_store();
    let viewport = Viewport {
        width: 480,
        height: 360,
    };

    // Default (autofocus: false) does not claim focus automatically.
    let mut renderer = WidgetRenderer::new();
    let no_auto = make_tree(false);
    renderer
        .draw(
            &mut Scene::new(),
            &no_auto,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draws");
    assert!(!renderer.palette_focused());

    // Opt-in autofocus claims focus on appearance without clearing on redraw.
    let auto_tree = make_tree(true);
    renderer
        .draw(
            &mut Scene::new(),
            &auto_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("draws");
    assert!(renderer.palette_focused());
    assert!(renderer.palette_append_text(&mut states, "op"));
    assert!(renderer.palette_update_preedit("あ"));
    assert!(renderer.palette_ime_cursor_geometry().is_some());
    assert!(renderer.palette_clear_preedit());
    let activated = renderer.commit_palette(&mut states);
    assert_eq!(activated.map(|(_, id)| id), Some("file.open".to_owned()));

    // Redraw keeps query and does not steal focus back after user blurs.
    assert!(renderer.blur_palette());
    assert!(!renderer.palette_focused());
    renderer
        .draw(
            &mut Scene::new(),
            &auto_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("redraws");
    assert!(!renderer.palette_focused());

    // Hiding then re-showing the palette re-arms autofocus.
    let empty = View::Text("hidden".to_owned()).build().unwrap().tree;
    renderer
        .draw(
            &mut Scene::new(),
            &empty,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("hidden draws");
    assert!(!renderer.palette_focused());
    renderer
        .draw(
            &mut Scene::new(),
            &auto_tree,
            viewport,
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("re-shown draws");
    assert!(renderer.palette_focused());

    // `.ame` lowering supports `autofocus: true`.
    let source = r#"
app PaletteFocusProbe {
  window { title: "Palette" size: 480, 320 min_size: 320, 200 }
  action run_cmd;
  view {
    CommandPalette(action: run_cmd, placeholder: "Type...", autofocus: true) {
      Command("one", "First")
    }
  }
}
"#;
    let runtime = crate::lang::compile("palette_focus.ame", source).expect("compiles");
    let ame_tree = runtime.view_tree().expect("lowers");
    match &ame_tree.root.kind {
        crate::view::ViewKind::CommandPalette {
            autofocus: true, ..
        } => {}
        other => panic!("expected autofocus CommandPalette, got {other:?}"),
    }
}

#[test]
fn command_palette_preview_text_follows_selected_row_hint() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.save", "Save Project").with_hint("Save the active project to disk"),
        CommandEntry::new("file.open", "Open Project…"),
        CommandEntry::new("git.commit", "Commit").with_hint("Stage every change and record it"),
    ];
    // Highlighted row with a hint paints preview text.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 0),
        Some("Save the active project to disk".to_owned()),
    );
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 2),
        Some("Stage every change and record it".to_owned()),
    );
    // Row without hint shows nothing — the preview stays empty even when other
    // commands have one.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 1),
        None
    );
    // Out-of-range selection does not panic.
    assert_eq!(
        crate::widgets::palette_preview_text(&commands, &[0, 1, 2], 99),
        Some("Stage every change and record it".to_owned()),
    );
    // Empty hint trimmed to None.
    let with_blank = [CommandEntry::new("x", "x").with_hint("   ")];
    assert_eq!(
        crate::widgets::palette_preview_text(&with_blank, &[0], 0),
        None
    );
}

#[test]
fn command_palette_filter_scopes_by_command_id_prefix() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("file.new", "New File"),
        CommandEntry::new("file.save", "Save"),
        CommandEntry::new("git.commit", "Commit"),
        CommandEntry::new("git.open_graph", "Open Graph"),
        CommandEntry::new("edit.paste", "Paste"),
        CommandEntry::new("plain", "Plain Command"),
    ];
    // `scope:` keeps only commands whose id carries that single-token scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file: ", &[]),
        vec![0, 1]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "git: ", &[]),
        vec![2, 3]
    );
    // The term after the colon is still ranked inside the scope.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "git: open", &[]),
        vec![3]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file: save", &[]),
        vec![1]
    );
    // A prefix that matches nothing falls back to ordinary substring matching
    // on the whole query, so `todo:` is not silently swallowed.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "zz: ", &[]),
        Vec::<usize>::new()
    );
    // A prefix with an unsupported shape falls back to ordinary matching too.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "fi: new", &[]),
        Vec::<usize>::new()
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "file:new", &[]),
        vec![0]
    );
    // Hints and subsequences still apply inside a scope.
    let scoped = [
        CommandEntry::new("git.open", "Open Graph").with_hint("Ctrl+G"),
        CommandEntry::new("other.thing", "Open Other").with_hint("G"),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&scoped, "git: G", &[]),
        vec![0]
    );
}

#[test]
fn command_palette_filter_empty_query_prefers_recent_commands() {
    use crate::view::CommandEntry;
    let commands = [
        CommandEntry::new("a", "Export Render"),
        CommandEntry::new("b", "Save Project"),
        CommandEntry::new("c", "Open Recent"),
    ];
    let recent = vec!["c".to_owned(), "a".to_owned()];
    // Recently used commands lead, the rest keep declaration order.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &recent),
        vec![2, 0, 1]
    );
    // Unknown and duplicate history ids are ignored.
    let noisy = vec![
        "gone".to_owned(),
        "b".to_owned(),
        "b".to_owned(),
        "c".to_owned(),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&commands, "", &noisy),
        vec![1, 2, 0]
    );
    // Typed queries keep pure fuzzy scoring, untouched by history.
    assert_eq!(
        crate::widgets::palette_filter(&commands, "open", &recent),
        vec![2]
    );
    assert_eq!(
        crate::widgets::palette_filter(&commands, "e", &recent),
        vec![0, 2, 1]
    );
}

#[test]
fn command_palette_typing_narrows_and_rows_commit() {
    let tree = View::CommandPalette(
        crate::view::CommandPaletteView::new([
            crate::view::CommandEntry::new("file.save", "Save Project").with_hint("⌘S"),
            crate::view::CommandEntry::new("file.open", "Open Project…"),
            crate::view::CommandEntry::new("render.export", "Export Render"),
        ])
        .action_id("palette.run"),
    )
    .frame(Some(480), Some(360))
    .build()
    .expect("palette builds")
    .tree;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    renderer
        .draw(
            &mut Scene::new(),
            &tree,
            Viewport {
                width: 600,
                height: 480,
            },
            &mut states,
            &Theme::light(),
            1.0,
        )
        .expect("palette draws");
    let bounds = renderer
        .palette_bounds
        .first()
        .cloned()
        .expect("palette registers bounds");
    let query_y = f64::from(bounds.y + 20.0);
    let first_row_y = f64::from(bounds.y + crate::widgets::PALETTE_QUERY_ROW_HEIGHT + 16.0);

    // The query row takes keyboard focus; typing narrows the ranked list.
    assert_eq!(
        renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), query_y),
        crate::widgets::PalettePointerOutcome::Focused(bounds.id),
        "the query row must own the click"
    );
    assert!(renderer.palette_append_text(&mut states, "ope"));
    assert_eq!(
        renderer
            .commit_palette(&mut states)
            .expect("a highlighted command exists")
            .1,
        "file.open",
        "the top-ranked match is highlighted first"
    );

    // Down moves through the remaining filtered rows: a broad query keeps
    // three matches, and the highlighted row advances in ranked order.
    assert!(renderer.clear_palette_query(&mut states));
    assert!(renderer.palette_append_text(&mut states, "o"));
    assert!(renderer.palette_move_selection(&mut states, 1));
    let (_, moved_to) = renderer
        .commit_palette(&mut states)
        .expect("the moved row commits");
    assert!(
        moved_to == "render.export" || moved_to == "file.save",
        "the second ranked row commits, got {moved_to}"
    );

    // Clicking a result row commits it directly.
    match renderer.palette_pointer_down(&mut states, f64::from(bounds.x + 40.0), first_row_y) {
        crate::widgets::PalettePointerOutcome::Activated(id, command_id) => {
            assert_eq!(command_id, "file.open");
            assert_eq!(id, bounds.id);
        }
        other => panic!("a row click must activate the command, got {other:?}"),
    }

    // Escape clears the query and restores the full list.
    assert!(renderer.clear_palette_query(&mut states));
    renderer.palette_append_text(&mut states, "zzz");
    assert!(
        renderer.commit_palette(&mut states).is_none(),
        "an unmatched query has nothing to commit"
    );
    assert!(renderer.clear_palette_query(&mut states));
    assert!(renderer.palette_append_text(&mut states, "save"));
    assert_eq!(
        renderer
            .commit_palette(&mut states)
            .expect("save matches again")
            .1,
        "file.save"
    );
}

#[test]
fn command_palette_uses_declared_placeholder_not_hardcoded_string() {
    use crate::widgets::palette_query_display_text;
    assert_eq!(
        palette_query_display_text("", "", Some("Find a command…")),
        "Find a command…",
        "empty query must show the declared placeholder (REQ-412)"
    );
    assert_eq!(
        palette_query_display_text("", "", None),
        "Search commands…",
        "palettes with no declared placeholder keep the default"
    );
    assert_eq!(
        palette_query_display_text("ope", "", Some("Find a command…")),
        "ope",
        "typed query must replace the placeholder"
    );
    assert_eq!(
        palette_query_display_text("", "あ", Some("Find a command…")),
        "あ",
        "IME preedit must replace the placeholder"
    );
}

#[test]
fn command_palette_key_badge_hint_is_not_duplicated_in_footer() {
    use crate::view::CommandEntry;
    use crate::widgets::{palette_hint_is_key_badge, palette_preview_text};

    // Key badges (drawn inline at the row right edge) must not also become a
    // footer preview — that is the ⌘B duplicate bug (REQ-413).
    assert!(palette_hint_is_key_badge("⌘B"));
    assert!(palette_hint_is_key_badge("⌘L"));
    assert!(palette_hint_is_key_badge("Ctrl+K"));
    assert!(!palette_hint_is_key_badge(
        "Save the active project to disk"
    ));

    let commands = [
        CommandEntry::new("c1", "Blur").with_hint("⌘B"),
        CommandEntry::new("c2", "Color").with_hint("⌘L"),
        CommandEntry::new("c3", "Save").with_hint("Save the active project to disk"),
    ];
    assert_eq!(
        palette_preview_text(&commands, &[0, 1, 2], 0),
        None,
        "⌘B must not be painted a second time in the footer (REQ-413)"
    );
    assert_eq!(palette_preview_text(&commands, &[0, 1, 2], 1), None);
    assert_eq!(
        palette_preview_text(&commands, &[0, 1, 2], 2),
        Some("Save the active project to disk".to_owned()),
        "descriptive hints still use the footer preview"
    );
}

#[test]
fn color_picker_sv_handle_stays_inside_field() {
    use crate::widgets::clamp_picker_cursor_position;
    // Field at (10, 20), 100x60, handle radius 5.
    let (x, y) = clamp_picker_cursor_position(10.0, 20.0, 10.0, 20.0, 100.0, 60.0, 5.0);
    assert!(
        x >= 15.0 && y >= 25.0,
        "handle center must inset by its radius at the top-left edge: ({x},{y}) (REQ-417)"
    );
    // Fully saturated / bright color sits on the top-right corner (#ff8a2a).
    let (x, y) = clamp_picker_cursor_position(110.0, 20.0, 10.0, 20.0, 100.0, 60.0, 5.0);
    assert!(
        x <= 105.0 && y >= 25.0,
        "top-right handle must stay inside the field: ({x},{y}) (REQ-417)"
    );
    // A mid-field color is unchanged.
    let (x, y) = clamp_picker_cursor_position(60.0, 50.0, 10.0, 20.0, 100.0, 60.0, 5.0);
    assert_eq!((x, y), (60.0, 50.0));
}

#[test]
fn text_area_viewport_snaps_to_whole_lines() {
    use crate::widgets::render::text::snap_text_viewport_to_lines;
    // A 80px-tall TextArea with 18px lines fits 4 whole lines; a slightly
    // smaller viewport fits 3 lines with no partial (half-cut) line.
    assert_eq!(snap_text_viewport_to_lines(80.0, 18.0), 72.0);
    assert_eq!(snap_text_viewport_to_lines(60.0, 18.0), 54.0);
    // Exactly whole lines stay unchanged; too-short keeps one full line.
    assert_eq!(snap_text_viewport_to_lines(72.0, 18.0), 72.0);
    assert_eq!(snap_text_viewport_to_lines(10.0, 18.0), 18.0);
}

#[test]
fn japanese_kinsoku_glues_prohibited_line_starts() {
    use crate::widgets::render::kinsoku::{KINSOKU_NO_LINE_START, kinsoku_bind};
    use std::borrow::Cow;

    // The exact characters from REQ-416 are prohibited line starts.
    for c in ['、', '。', '」', '）', '！', '？'] {
        assert!(
            KINSOKU_NO_LINE_START.contains(c),
            "{c} must be kinsoku-protected"
        );
    }
    // A prohibited char is preceded by a zero-width joiner, so UAX #14 cannot
    // break before it.
    let bound = kinsoku_bind("句読点、。」が行頭に来ない");
    assert!(matches!(bound, Cow::Owned(_)));
    let bound = bound.as_ref();
    for c in ['、', '。', '」'] {
        let idx = bound.find(c).expect("char present");
        let before = bound[..idx].chars().last().expect("has predecessor");
        assert_eq!(
            before, '\u{2060}',
            "{c} must be glued to its predecessor (REQ-416)"
        );
    }
    // An already-glued char is not double-inserted.
    let glued = "\u{2060}、";
    let bound = kinsoku_bind(glued);
    assert_eq!(bound.as_ref().matches('\u{2060}').count(), 1);
    // Text without prohibited chars is left untouched (borrowed, no copy).
    let plain = "日本語の折り返しテスト";
    assert!(matches!(kinsoku_bind(plain), Cow::Borrowed(_)));

    // Wrapped measurements with tracking or a family override must bind
    // kinsoku exactly like the paint path: with a one-glyph-wide box, "あ。"
    // stays on one line instead of leaving the punctuation alone on line two.
    let mut renderer = WidgetRenderer::new();
    let bound = kinsoku_bind("あ。");
    let (_, expected) = renderer.measure_text_spaced(bound.as_ref(), 16.0, 0.5, None, Some(18.0));
    let (_, tracked) = renderer.measure_text_spaced("あ。", 16.0, 0.5, None, Some(18.0));
    assert!(
        (tracked - expected).abs() < 0.5,
        "tracked wrapped measurement must bind kinsoku: {tracked} vs {expected}"
    );
    let (_, expected_override) = renderer.measure_text_spaced(
        bound.as_ref(),
        16.0,
        0.0,
        Some(crate::widgets::DEFAULT_UI_FONT_FAMILY),
        Some(18.0),
    );
    let (_, overridden) = renderer.measure_text_spaced(
        "あ。",
        16.0,
        0.0,
        Some(crate::widgets::DEFAULT_UI_FONT_FAMILY),
        Some(18.0),
    );
    assert!(
        (overridden - expected_override).abs() < 0.5,
        "family-override wrapped measurement must bind kinsoku: {overridden} vs {expected_override}"
    );
}

#[test]
fn curve_preset_pills_fit_widest_label() {
    use crate::widgets::curve_preset_pill_width;
    // 5 pills in a 320px plot with 8px gaps; widest label "Ease In-Out" ~48px.
    let w = curve_preset_pill_width(320.0, 5, 48.0, 8.0, 8.0);
    assert!(
        w >= 56.0,
        "pill must fit widest label + padding: {w} (REQ-422)"
    );
    assert!(
        5.0 * w + 4.0 * 8.0 <= 320.0 + 0.5,
        "pills must fit the plot: {w}"
    );
    // A very narrow plot still grows the pill enough to avoid clipping.
    let w = curve_preset_pill_width(180.0, 5, 48.0, 8.0, 8.0);
    assert!(
        w >= 56.0,
        "pill never clips the label even when crowded: {w}"
    );
}

#[test]
fn command_palette_fuzzy_scores_never_outrank_prefix_matches() {
    use crate::view::CommandEntry;
    let long_query = "a".repeat(500);
    let fuzzy_label = "-a".repeat(500);
    let commands = [
        CommandEntry::new("fuzzy", fuzzy_label),
        CommandEntry::new("prefix", long_query.clone()),
    ];
    assert_eq!(
        crate::widgets::palette_filter(&commands, &long_query, &[]),
        vec![1, 0]
    );
}
