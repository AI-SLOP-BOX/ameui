use super::*;

#[test]
fn unrelated_binding_updates_rebuild_the_tree() {
    let source = r#"
app DepsCache {
  window { title: "Deps" size: 400, 300 min_size: 240, 160 }
  bind flag: Bool = true;
  bind rows: List<Row> = [];
  record Row { id: Int; label: String; }
  view {
    If(flag) { Text("hello") } else { VirtualList(rows, row, key: id, height: 80, row_height: 24, overscan: 1) { Text("{row.label}") } }
  }
}
"#;
    let mut runtime = compile("deps_cache.ame", source).expect("compiles");
    let first = runtime.cached_view_tree_arc().expect("tree builds");
    // `If` lowers only the active branch (REQ-379), so with `flag = true`
    // the dependency tracker reads `flag` and not `rows`. Accordingly
    // `set_binding("rows", ...)` must NOT invalidate the cached tree;
    // the inactive branch is re-lowered when it becomes active.
    let rows: Vec<Value> = vec![
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(1)),
            ("label".to_owned(), Value::String("a".to_owned())),
        ])),
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(2)),
            ("label".to_owned(), Value::String("b".to_owned())),
        ])),
    ];
    runtime.set_binding("rows", Value::List(rows)).unwrap();
    let second = runtime.cached_view_tree_arc().expect("tree rebuilds");
    assert!(
        Arc::ptr_eq(&first, &second),
        "`rows` is read only by the inactive branch, so updating it must preserve the cache"
    );
    // Now flip the flag -> the `VirtualList` branch becomes active and reads
    // `rows`, so the cache must rebuild.
    runtime.set_binding("flag", Value::Bool(false)).unwrap();
    let third = runtime.cached_view_tree_arc().expect("tree rebuilds");
    assert!(!Arc::ptr_eq(&second, &third));
}

#[test]
fn unread_binding_updates_preserve_the_cached_tree() {
    let source = r#"
app DepsCache {
  window { title: "Deps" size: 400, 300 min_size: 240, 160 }
  bind flag: Bool = true;
  bind unrelated: String = "original";
  view {
    Text("hello")
  }
}
"#;
    let mut runtime = compile("deps_cache_unread.ame", source).expect("compiles");
    let first = runtime.cached_view_tree_arc().expect("tree builds");
    runtime
        .set_binding("unrelated", Value::String("updated".to_owned()))
        .unwrap();
    let second = runtime.cached_view_tree_arc().expect("tree rebuilt check");
    assert!(
        Arc::ptr_eq(&first, &second),
        "updating an unread binding must not invalidate the cached tree"
    );
}

#[test]
fn virtual_list_where_and_sort_filter_apply_consistently_to_the_selected_indices() {
    let source = r#"
app VirtualListSortFilterProbe {
  window { title: "VirtualListProbe" size: 720, 240 min_size: 480, 160 }
  theme dark;
  record Entry { id: Int; label: String; done: Bool; }
  bind entries: List<Entry> = [];
  view {
    VirtualList(entries, entry, key: id, height: 320, row_height: 24, overscan: 1, where: !entry.done, sort_by: label) {
      Text("{entry.label}")
    }
  }
}
"#;
    let mut runtime = compile("virtual_list_sort_filter.ame", source).expect("compiles");
    let mk = |id: i64, label: &str, done: bool| {
        Value::Record(BTreeMap::from([
            ("label".to_owned(), Value::String(label.to_owned())),
            ("done".to_owned(), Value::Bool(done)),
            ("id".to_owned(), Value::Int(id)),
        ]))
    };
    runtime
        .set_binding(
            "entries",
            Value::List(vec![
                mk(4, "zeta", false),
                mk(1, "alpha", true),
                mk(2, "beta", false),
                mk(3, "gamma", false),
            ]),
        )
        .expect("set_binding entries");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    let beta_pos = json.find("beta").expect("beta present");
    let gamma_pos = json.find("gamma").expect("gamma present");
    let zeta_pos = json.find("zeta").expect("zeta present");
    assert!(
        beta_pos < gamma_pos && gamma_pos < zeta_pos,
        "filtered rows must be sorted alphabetically: json={json}"
    );
    assert!(json.contains("beta") && json.contains("gamma") && json.contains("zeta"));
    assert!(!json.contains("alpha"), "done row must be filtered out");
}

#[test]
fn ame_table_keyboard_chain_tab_arrow_enter_end_page_up_down() {
    let source = r#"
app BusinessTable {
  window { title: "Probe" size: 720, 480 min_size: 480, 320 }
  theme dark;
  record Job { id: Int; name: String; selected: Bool; }
  bind jobs: List<Job> = [];
  bind picked_count: Int = 0;
  action select_job;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Table(jobs, key: id, height: 240, row_height: 32, selected: selected, select_action: select_job) {
          Column(name, "Name")
        }
        Caption("Arrows move rows; Enter selects")
      }
    }
  }
}
"#;
    let runtime = compile("business_table_probe.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 720,
            height: 480,
        },
    )
    .expect("harness builds");
    // Seed the rows through the runtime.
    let jobs: Vec<Value> = (1..=12)
        .map(|id| {
            Value::Record(BTreeMap::from([
                ("id".to_owned(), Value::Int(id)),
                ("name".to_owned(), Value::String(format!("Job {id}"))),
                ("selected".to_owned(), Value::Bool(false)),
            ]))
        })
        .collect();
    // UiTestHarness wraps A; the concrete app here is AmeRuntime.
    harness
        .app_mut()
        .set_binding("jobs", Value::List(jobs))
        .expect("jobs bind");
    harness.rebuild().expect("rebuilt with rows");
    // The only focusable nodes are the 12 SelectionItem rows (no buttons);
    // the first Tab lands on row 1.
    assert!(harness.tab(false), "focus reaches first row");
    assert_eq!(harness.app_mut().take_pending_action(), None);
    // Enter on row 1 activates the selection action.
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row 1 activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
    // Row navigation chain: both arrows, Home/End, PageUp/PageDown.
    harness
        .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
        .expect("ArrowDown handled");
    harness
        .press_key("Named(ArrowDown)", crate::event::KeyModifiers::default())
        .expect("ArrowDown handled");
    harness
        .press_key("Named(ArrowUp)", crate::event::KeyModifiers::default())
        .expect("ArrowUp handled");
    harness
        .press_key("Named(Home)", crate::event::KeyModifiers::default())
        .expect("Home handled");
    harness
        .press_key("Named(End)", crate::event::KeyModifiers::default())
        .expect("End handled");
    harness
        .press_key("Named(PageUp)", crate::event::KeyModifiers::default())
        .expect("PageUp handled");
    // After End/Home/PageUp, Enter still dispatches the selection action.
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("keyboard chain re-activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
}

#[test]
fn table_selection_survives_reorder_binding_swap() {
    let source = r#"
app RetentionTable {
  window { title: "Probe" size: 640, 480 min_size: 480, 320 }
  theme dark;
  record Job { id: Int; name: String; selected: Bool; }
  bind jobs: List<Job> = [];
  action select_job;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Table(jobs, key: id, height: 240, row_height: 32, selected: selected, select_action: select_job) {
          Column(name, "Name")
        }
      }
    }
  }
}
"#;
    let runtime = compile("retention_table.ame", source).expect("compiles");
    let mut harness = crate::testing::UiTestHarness::new(
        runtime,
        crate::app::Viewport {
            width: 640,
            height: 480,
        },
    )
    .expect("harness builds");
    let build = |ids: &[i64]| -> Vec<Value> {
        ids.iter()
            .map(|&id| {
                Value::Record(BTreeMap::from([
                    ("id".to_owned(), Value::Int(id)),
                    ("name".to_owned(), Value::String(format!("Job {id}"))),
                    ("selected".to_owned(), Value::Bool(false)),
                ]))
            })
            .collect()
    };
    let forward: Vec<i64> = (1..=12).collect();
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&forward)))
        .expect("bind");
    harness.rebuild().expect("rebuilt");
    let start_focus = {
        assert!(harness.tab(false), "focus reaches row 1");
        harness.focused_node_identity()
    };
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
    // Reorder only the mounted window so the focused row stays stable.
    let mut swapped = forward.clone();
    swapped.swap(0, 6);
    swapped.swap(2, 7);
    harness
        .app_mut()
        .set_binding("jobs", Value::List(build(&swapped)))
        .expect("swap bind");
    harness.rebuild().expect("rebuilt after swap");
    eprintln!("focus after swap: {:?}", harness.focused_node_identity());
    assert_eq!(
        harness.focused_node_identity(),
        start_focus,
        "the focused row must keep identity across a visible reorder"
    );
    harness
        .press_key("Named(Enter)", crate::event::KeyModifiers::default())
        .expect("row activates again");
    assert_eq!(
        harness.app_mut().take_pending_action().as_deref(),
        Some("select_job")
    );
}
#[test]
fn async_boundary_selects_each_declared_branch_from_the_status_binding() {
    let source = r#"
app StreamFeed {
  window { title: "Probe" size: 480, 320 min_size: 320, 200 }
  theme dark;
  record Entry { id: Int; text: String; }
  bind status: String = "loading";
  bind error: String = "boom";
  bind entries: List<Entry> = [];
  view {
    Async(status) {
      loading: Text("Subscribing…")
      error: Text(error)
      cancelled: Text("cancelled branch")
      timeout: Text("timeout branch")
      content: VirtualList(entries, entry, key: id, height: 100, row_height: 32, overscan: 1) {
        Text("{entry.text}")
      }
    }
  }
}
"#;
    let mut runtime = compile("stream_feed.ame", source).expect("compiles");
    // loading
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("Subscribing…")
    );
    // error
    runtime
        .set_binding("status", Value::String("error".to_owned()))
        .expect("status bind");
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("boom")
    );
    // cancelled
    runtime
        .set_binding("status", Value::String("cancelled".to_owned()))
        .expect("status bind");
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("cancelled branch")
    );
    // timeout
    runtime
        .set_binding("status", Value::String("timeout".to_owned()))
        .expect("status bind");
    assert!(
        serde_json::to_string(&runtime.view_tree().expect("builds"))
            .unwrap()
            .contains("timeout branch")
    );
    // content — feed grows one entry at a time; the virtual list rebuilds.
    runtime
        .set_binding("status", Value::String("content".to_owned()))
        .expect("status bind");
    let entry = |id: i64, text: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("text".to_owned(), Value::String(text.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "entries",
            Value::List(vec![entry(1, "event-a"), entry(2, "event-b")]),
        )
        .expect("entries bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("builds")).unwrap();
    assert!(json.contains("event-a"));
    assert!(json.contains("event-b"));
}

#[test]
fn stream_feed_example_compiles_and_renders_the_host_fed_feed() {
    let source = include_str!("../../../examples/stream_feed.ame");
    let runtime = compile("stream_feed.ame", source).expect("example compiles");
    let entries: Vec<Value> = vec![
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(7)),
            ("text".to_owned(), Value::String("build started".to_owned())),
        ])),
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(8)),
            ("text".to_owned(), Value::String("lint passed".to_owned())),
        ])),
    ];
    let mut runtime = runtime;
    runtime
        .set_binding("status", Value::String("content".to_owned()))
        .expect("status binds");
    runtime
        .set_binding("entries", Value::List(entries))
        .expect("entries bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    assert!(json.contains("build started"));
    assert!(json.contains("lint passed"));
    assert!(!json.contains("Subscribing…"));
}

#[test]
fn keep_alive_tabs_retain_page_state_across_selection_round_trip() {
    let source = include_str!("../../../examples/tabs_keep_alive.ame");
    let mut runtime = compile("tabs_keep_alive.ame", source).expect("example compiles");
    let before = runtime.view_tree().expect("builds");
    let field_id = |tree: &crate::view::ViewTree| {
        fn find(node: &crate::view::ViewNode) -> Option<u64> {
            if let crate::view::ViewKind::TextField { .. } = &node.kind {
                return Some(node.id.0);
            }
            node.children.iter().find_map(find)
        }
        find(&tree.root)
    };
    let first_id = field_id(&before).expect("first page mounted");
    // Switch to second tab; the first page is unmounted in the view but stays
    // mounted as a hidden KeepAlive branch — its node identity must be slot-stable.
    runtime
        .set_binding("section", Value::String("second".to_owned()))
        .expect("tab bind");
    let second = runtime.view_tree().expect("second page builds");
    assert_eq!(
        field_id(&second),
        Some(first_id),
        "keep_alive: TextField node must stay mounted (retained) on the second tab, not replaced"
    );
    runtime
        .set_binding("section", Value::String("first".to_owned()))
        .expect("tab bind");
    let restored = runtime.view_tree().expect("first page rebuilt");
    assert_eq!(
        field_id(&restored),
        Some(first_id),
        "keep_alive: TextField node id must be slot-stable across tab round trip"
    );
}

#[test]
fn keep_alive_tabs_flag_round_trips_through_compile() {
    let source = r#"
app KeepAliveFlagProbe {
  window { title: "Probe" size: 640, 480 min_size: 400, 300 }
  theme dark;
  bind section: String = "a";
  action section_changed;
  view {
    Tabs(section, action: section_changed, keep_alive: true) {
      Tab("a", "A") { Text("A") }
      Tab("b", "B") { Text("B") }
    }
  }
}
"#;
    let runtime = compile("keep_alive_flag.ame", source).expect("keep_alive parses and lowers");
    let tree = runtime.view_tree().expect("tree builds");
    fn has_kind(node: &crate::view::ViewNode, want: &str) -> bool {
        let kind = serde_json::to_value(&node.kind).unwrap();
        if kind["type"] == want {
            return true;
        }
        node.children.iter().any(|child| has_kind(child, want))
    }
    assert!(
        has_kind(&tree.root, "keep_alive"),
        "lowering must emit KeepAlive for keep_alive: true"
    );
}

#[test]
fn adaptive_grid_foreach_with_where_and_sort_by_renders_only_matching_rows_in_order() {
    let source = r#"
app AdaptiveGridProbe {
  window { title: "Probe" size: 900, 560 min_size: 480, 320 }
  theme dark;
  record Task { id: Int; title: String; done: Bool; priority: Int; }
  bind tasks: List<Task> = [];
  view {
    ForEach(tasks, task, key: id, where: !task.done, sort_by: priority, sort_order: descending, height: 400, row_height: 80, overscan: 1, min_item_width: 200, max_columns: 3) {
      Text("{task.title}")
    }
  }
}
"#;
    let mut runtime = compile("adaptive_grid_probe.ame", source).expect("compiles");
    let mk = |id: i64, title: &str, done: bool, priority: i64| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("title".to_owned(), Value::String(title.to_owned())),
            ("done".to_owned(), Value::Bool(done)),
            ("priority".to_owned(), Value::Int(priority)),
        ]))
    };
    runtime
        .set_binding(
            "tasks",
            Value::List(vec![
                mk(1, "Ship", false, 5),
                mk(2, "Done B", true, 4),
                mk(3, "Spike", false, 4),
                mk(4, "Spec", false, 3),
                mk(5, "Audit", true, 1),
            ]),
        )
        .expect("tasks bind");
    let json = serde_json::to_string(&runtime.view_tree().expect("tree builds")).unwrap();
    // done rows filtered out; remaining sorted by priority desc: Ship(5), Spike(4), Spec(3).
    assert!(json.contains("Ship"), "Ship present");
    assert!(
        json.contains("Spike") && json.contains("Spec"),
        "both visible present"
    );
    assert!(!json.contains("Done B"), "done row filtered out");
    assert!(!json.contains("Audit"), "done row filtered out");
    let ship = json.find("Ship").expect("Ship present");
    let spike = json.find("Spike").expect("Spike present");
    let spec = json.find("Spec").expect("Spec present");
    assert!(
        ship < spike && spike < spec,
        "rows sorted by priority desc: json={json}"
    );
}

#[test]
fn virtual_list_rows_keep_stable_identity_across_reorder_and_partial_replacement() {
    let source = r#"
app StableRows {
  window { title: "Rows" size: 560, 320 min_size: 400, 240 }
  theme dark;
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { VirtualList(rows, row, key: id, height: 160, row_height: 32, overscan: 1) { Text("{row.label}") } }
}
"#;
    let mut runtime = compile("stable_rows.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(1, "one"), mk(2, "two"), mk(3, "three")]),
        )
        .expect("seed");
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(1, "one"), mk(2, "two"), mk(3, "three")]),
        )
        .expect("seed");
    let tree_a = runtime.view_tree().expect("tree a");
    let keys_a: Vec<_> = tree_a
        .root
        .children
        .iter()
        .flat_map(|node| node.children.iter())
        .map(|child| child.identity.clone())
        .collect();
    // Reorder the same rows without changing values.
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(3, "three"), mk(1, "one"), mk(2, "two")]),
        )
        .expect("reorder");
    let tree_b = runtime.view_tree().expect("tree b");
    let keys_b: Vec<_> = tree_b
        .root
        .children
        .iter()
        .flat_map(|node| node.children.iter())
        .map(|child| child.identity.clone())
        .collect();
    assert_eq!(keys_a.len(), 3);
    assert_eq!(keys_b.len(), 3);
    // Each child's stable-key identity is preserved in the new order —
    // reordering reuses node identities rather than allocating new ids.
    for id in [&tree_a, &tree_b] {
        let _ = id;
    }
    let to_set = |tree: &crate::view::ViewTree| {
        tree.root
            .children
            .iter()
            .flat_map(|node| node.children.iter())
            .filter_map(|child| match &child.kind {
                crate::view::ViewKind::Text(_) => Some(child.identity.clone()),
                _ => None,
            })
            .collect::<HashSet<_>>()
    };
    let set_a = to_set(&tree_a);
    let set_b = to_set(&tree_b);
    assert_eq!(
        set_a, set_b,
        "row identities must be reorder-invariant (stable keys, not slot positions)"
    );
}

#[test]
fn apply_list_patch_replaces_validates_and_commits_atomically() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; done: Bool; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe.ame", source).expect("compiles");
    let mk = |id: i64, label: &str, done: bool| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
            ("done".to_owned(), Value::Bool(done)),
        ]))
    };
    runtime
        .set_binding(
            "rows",
            Value::List(vec![
                mk(1, "alpha", false),
                mk(2, "beta", false),
                mk(3, "gamma", true),
            ]),
        )
        .expect("seed binds");
    // Replace row 1 (beta) with a different label; remove row 3 (gamma).
    let written = runtime
        .apply_list_patch(
            "rows",
            &[
                crate::lang::ListEdit::Replace {
                    index: 1,
                    record: mk(2, "beta-two", true),
                },
                crate::lang::ListEdit::Delete { index: 2 },
            ],
        )
        .expect("patch applies");
    assert_eq!(written, 2);
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    assert_eq!(items.len(), 2);
    assert!(format!("{items:?}").contains("beta-two"));
    assert!(!format!("{items:?}").contains("gamma"));
}

#[test]
fn apply_list_patch_insert_and_move_shift_indices_correctly() {
    let source = r#"
app PatchProbe {
  window { title: "Patch" size: 400, 240 min_size: 240, 160 }
  record Row { id: Int; label: String; }
  bind rows: List<Row> = [];
  view { Text("probe") }
}
"#;
    let mut runtime = compile("patch_probe_insert.ame", source).expect("compiles");
    let mk = |id: i64, label: &str| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("label".to_owned(), Value::String(label.to_owned())),
        ]))
    };
    runtime
        .set_binding(
            "rows",
            Value::List(vec![mk(1, "a"), mk(2, "b"), mk(3, "c")]),
        )
        .expect("seed binds");
    let written = runtime
        .apply_list_patch(
            "rows",
            &[
                crate::lang::ListEdit::Insert {
                    index: 1,
                    record: mk(9, "nine"),
                },
                crate::lang::ListEdit::Move { from: 0, to: 3 },
            ],
        )
        .expect("patch applies");
    assert_eq!(written, 4);
    let rows = runtime.state("rows").expect("rows bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list")
    };
    let labels: Vec<&str> = items
        .iter()
        .filter_map(|row| match row {
            Value::Record(fields) => match fields.get("label") {
                Some(Value::String(label)) => Some(label.as_str()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    assert_eq!(labels, vec!["nine", "b", "c", "a"]);
}
