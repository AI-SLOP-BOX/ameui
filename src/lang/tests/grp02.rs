use super::*;

#[test]
fn ame_breadcrumb_lowers_to_accessible_hstack_with_navigable_buttons() {
    let source = r#"
app BreadcrumbApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action navigate {}
  view {
    Breadcrumb(action: navigate) {
      Item("Home", target: "home")
      Item("Projects", target: "projects")
      Item("Acme")
    }
  }
}
"#;
    let runtime = compile("breadcrumb_app.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    fn walk<'a>(node: &'a crate::view::ViewNode, out: &mut Vec<&'a crate::view::ViewNode>) {
        out.push(node);
        for child in &node.children {
            walk(child, out);
        }
    }
    let mut nodes = Vec::new();
    walk(&tree.root, &mut nodes);
    // Navigable earlier items become small secondary buttons dispatching the
    // shared action with the target as the action value; the last is a Text.
    let button_values: Vec<&str> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            crate::view::ViewKind::Button {
                action_id,
                action_value,
                ..
            } if action_id.as_deref() == Some("navigate") => action_value.as_deref(),
            _ => None,
        })
        .collect();
    assert_eq!(button_values, vec!["home", "projects"]);
    let texts: Vec<&str> = nodes
        .iter()
        .filter_map(|node| match &node.kind {
            crate::view::ViewKind::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Acme"), "current page renders as text");
    // Wrapper carries the breadcrumb accessibility group role and name.
    let accessible = nodes.iter().find(|node| {
        matches!(
            node.accessibility.as_ref().and_then(|a| a.role),
            Some(crate::view::AccessibilityRole::Group)
        ) && node.accessibility.as_ref().and_then(|a| a.name.as_deref()) == Some("Breadcrumb")
    });
    assert!(accessible.is_some(), "breadcrumb group is accessible");
}

#[test]
fn ame_breadcrumb_rejects_missing_target_on_a_nav_item() {
    let source = r#"
app BreadcrumbApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  action navigate {}
  view {
    Breadcrumb(action: navigate) {
      Item("Home")
      Item("Acme")
    }
  }
}
"#;
    let error = compile("breadcrumb_bad.ame", source).unwrap_err();
    assert!(
        error
            .message
            .contains("every Breadcrumb item except the last"),
        "got: {}",
        error.message
    );
}

#[test]
fn table_fold_with_horizontal_scroll_and_frozen_columns_lowers() {
    // Fold pruning happens on the flat preorder index list; the scrollbar
    // just clips the cell row. Verify both features coexist.
    let source = r#"
app FoldScroll {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Root", depth: 0, has_children: true, expanded: false },
    { id: 2, name: "Child", depth: 1, has_children: false, expanded: true },
    { id: 3, name: "Sibling", depth: 0, has_children: false, expanded: true }
  ];
  action toggle_row;
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1,
          horizontal_scroll: 320, frozen_columns: 1,
          depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row) {
      Column(name, "Name", width: 160)
      Column(id, "Id", width: 80)
    }
  }
}
"#;
    let runtime = compile("fold_scroll.ame", source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(texts.iter().any(|t| t == "Root"));
    assert!(
        !texts.iter().any(|t| t == "Child"),
        "collapsed child hidden"
    );
    assert!(texts.iter().any(|t| t == "Sibling"));
}

#[test]
fn backup_history_runtime_example_renders_ledger_through_virtual_list() {
    use crate::backup::{BackupState, BackupTrigger};
    use crate::view::ViewKind;

    let source = include_str!("../../../examples/backup_history_runtime.ame");
    let mut runtime = compile("backup_history_runtime.ame", source).expect("valid app");

    // Host-side simulation: record two backups through the runtime ledger.
    let id1 = runtime.record_backup("Auto-save", 229_376, BackupTrigger::AutoSave);
    assert!(runtime.complete_backup(id1, BackupState::Completed, None));
    let id2 = runtime.record_backup("Manual snapshot", 512, BackupTrigger::Manual);
    // Leave id2 Pending so the example exercises a mixed-state list.

    // Push the ledger snapshot into the `backups` binding, the same pattern
    // a host would run after every action.
    let ledger = runtime.backup_history();
    let mut rows = Vec::with_capacity(ledger.len());
    for entry in &ledger {
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("id".to_owned(), Value::Int(entry.id as i64));
        fields.insert("label".to_owned(), Value::String(entry.label.clone()));
        fields.insert(
            "trigger".to_owned(),
            Value::String(format!("{:?}", entry.trigger).to_lowercase()),
        );
        fields.insert("size_bytes".to_owned(), Value::Int(entry.size_bytes as i64));
        fields.insert(
            "state".to_owned(),
            Value::String(format!("{:?}", entry.state).to_lowercase()),
        );
        fields.insert("selected".to_owned(), Value::Bool(false));
        rows.push(Value::Record(fields));
    }
    runtime
        .set_binding("backups", Value::List(rows))
        .expect("set_binding works");

    let tree = runtime.view_tree().expect("lowers to a tree");
    fn collect_texts(node: &crate::view::ViewNode, out: &mut Vec<String>) {
        if let ViewKind::Text(text) = &node.kind {
            out.push(text.clone());
        }
        for child in &node.children {
            collect_texts(child, out);
        }
    }
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(
        texts.iter().any(|t| t == "Auto-save"),
        "ledger paints completed rows"
    );
    assert!(
        texts.iter().any(|t| t == "Manual snapshot"),
        "ledger paints pending rows"
    );

    // Host clears the list; the rebuilt tree no longer paints the labels.
    runtime
        .set_binding("backups", Value::List(Vec::new()))
        .expect("clear binding works");
    let tree = runtime.view_tree().expect("lowers after clear");
    let mut texts = Vec::new();
    collect_texts(&tree.root, &mut texts);
    assert!(
        !texts.iter().any(|t| t == "Auto-save"),
        "cleared binding hides rows"
    );

    // Clean pending id2 so the test is order-independent.
    assert!(runtime.complete_backup(id2, BackupState::Failed, Some("aborted".to_owned())));
}

#[test]
fn set_expansion_updates_every_fold_row() {
    let source = r#"
app FoldAllApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  record FoldRow {
    id: Int;
    name: String;
    depth: Int;
    has_children: Bool;
    expanded: Bool;
  }
  bind rows: List<FoldRow> = [
    { id: 1, name: "Root", depth: 0, has_children: true, expanded: true },
    { id: 2, name: "Child", depth: 1, has_children: true, expanded: true },
    { id: 3, name: "Leaf", depth: 2, has_children: false, expanded: true },
    { id: 4, name: "TopLevel", depth: 0, has_children: false, expanded: true }
  ];
  action toggle_row;
  view {
    Table(rows, key: id, height: 200, row_height: 30, overscan: 1, depth: depth, has_children: has_children, expanded: expanded, fold_action: toggle_row) {
      Column(name, "Name")
    }
  }
}
"#;
    let mut runtime = compile("fold_all.ame", source).expect("valid app");
    let before = runtime.view_tree().expect("lowers");
    fn count_name_strings(node: &crate::view::ViewNode, out: &mut usize) {
        if let crate::view::ViewKind::Text(text) = &node.kind
            && text == "Leaf"
        {
            *out += 1;
        }
        for child in &node.children {
            count_name_strings(child, out);
        }
    }
    let mut leaf_count = 0;
    count_name_strings(&before.root, &mut leaf_count);
    assert_eq!(leaf_count, 1, "Leaf visible while expanded");

    let updated = runtime
        .set_expansion("rows", false)
        .expect("collapse works");
    assert_eq!(updated, 4);
    let collapsed = runtime.view_tree().expect("lowers after collapse");
    let mut leaf_count = 0;
    count_name_strings(&collapsed.root, &mut leaf_count);
    assert_eq!(leaf_count, 0, "collapse hides Leaf");

    let updated = runtime.set_expansion("rows", true).expect("expand works");
    assert_eq!(updated, 4);
    let expanded = runtime.view_tree().expect("lowers after expand");
    let mut leaf_count = 0;
    count_name_strings(&expanded.root, &mut leaf_count);
    assert_eq!(leaf_count, 1, "expand restores Leaf");
}

#[test]
fn backup_ledger_round_trip_and_failure_toast_opt_in() {
    use crate::backup::{BackupState, BackupTrigger};

    let source = r#"
app BackupApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view { Text("hi") }
}
"#;
    let mut runtime = compile("backup_ledger.ame", source).expect("valid app");
    let id = runtime.record_backup("snapshot 1", 1024, BackupTrigger::Manual);
    assert!(runtime.latest_backup().is_none());
    assert_eq!(runtime.backup_counts(), [1, 0, 0, 0]);
    assert!(runtime.complete_backup(id, BackupState::Completed, None));
    assert_eq!(runtime.backup_counts(), [0, 0, 1, 0]);
    let latest = runtime.latest_backup().expect("one success");
    assert_eq!(latest.label, "snapshot 1");
    // Failure without opt-in: no toast proposed.
    let id2 = runtime.record_backup("snapshot 2", 2048, BackupTrigger::AutoSave);
    assert!(runtime.complete_backup(id2, BackupState::Failed, Some("disk full".to_owned())));
    assert!(runtime.drain_toasts().is_empty());
    // Opt in and fail again: error toast proposed.
    runtime.set_backup_failure_notify(true);
    let id3 = runtime.record_backup("snapshot 3", 4096, BackupTrigger::AutoSave);
    assert!(runtime.complete_backup(id3, BackupState::Failed, Some("io".to_owned())));
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "Backup failed: io");
    assert_eq!(toasts[0].tone, crate::notification::ToastTone::Error);
    // Retention budget through the runtime.
    let evicted = runtime.prune_backup_budget(4096);
    assert!(!evicted.is_empty());
    assert!(
        runtime.prune_backup_budget(4096).is_empty()
            || runtime.prune_backup_budget(4096).len() <= runtime.backup_history().len()
    );
}

#[test]
fn search_registry_round_trip_through_runtime() {
    let source = r#"
app SearchApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  view { Text("hi") }
}
"#;
    let mut runtime = compile("search_app.ame", source).expect("valid app");
    let id = runtime.save_search("CI failures", "status:failed", "builds");
    let _ = runtime.save_search("Open issues", "status:open", "tickets");
    assert_eq!(runtime.saved_searches().len(), 2);
    assert_eq!(
        runtime.apply_saved_search(id).as_deref(),
        Some("status:failed")
    );
    assert_eq!(
        runtime.apply_saved_search(id).as_deref(),
        Some("status:failed")
    );
    let top = runtime.most_used_searches(1);
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].label, "CI failures");
    assert_eq!(top[0].usage, 2);
    assert!(runtime.rename_saved_search(id, "CI failures, last 7d"));
    assert!(runtime.requery_saved_search(id, "status:failed AND created:>7d"));
    assert_eq!(
        runtime.apply_saved_search(id).as_deref(),
        Some("status:failed AND created:>7d")
    );
    assert!(runtime.remove_saved_search(id));
    assert_eq!(runtime.saved_searches().len(), 1);
    runtime.clear_saved_searches();
    assert_eq!(runtime.saved_searches().len(), 0);
}

#[test]
fn ame_toast_cancel_action_flows_from_dsl_to_drain() {
    let source = r#"
app ToastCancelApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  state count: Int = 9223372036854775807;
  action increment {}
  action bump { count = count + 1; }
  action abort_save {}
  view {
    Button("Bump", action: bump).toast(on_failure: "Bump failed", retry: increment, cancel: abort_save)
  }
}
"#;
    let mut runtime = compile("toast_cancel.ame", source).expect("valid app");
    assert!(runtime.invoke_action("bump").is_err());
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Bump failed");
    assert_eq!(drained[0].retry_action.as_deref(), Some("increment"));
    assert_eq!(drained[0].cancel_action.as_deref(), Some("abort_save"));
}

#[test]
fn file_dialog_completion_chains_save_file_into_file_write() {
    use crate::lang::specs::FileDialogCompletion;

    let tmp = std::env::temp_dir().join(format!("ame_write_chain_test_{}.txt", std::process::id()));

    let source = r#"
app ChainSaveApp {
  window { title: "T" size: 320, 200 min_size: 200, 120 }
  bind note: String? = null;
  bind content: String? = null;
  bind note_status: Bool? = null;
  action save_note {
    file_dialog: save_file;
    bind: note;
    file_write: { path: note, from: content, status: note_status }
  }
  view { Text("ok") }
}
"#;
    let mut runtime = compile("chain_save_app.ame", source).expect("valid app");
    runtime
        .set_binding(
            "content",
            Value::Optional(Some(Box::new(Value::String("hello from disk".to_owned())))),
        )
        .expect("content set");
    runtime.handle_file_dialog_completion(FileDialogCompletion {
        binding: "note".into(),
        path: Some(tmp.to_string_lossy().into_owned()),
        launched_by: Some("save_note".into()),
    });
    assert_eq!(
        std::fs::read_to_string(&tmp).expect("file written"),
        "hello from disk"
    );
    assert_eq!(
        runtime.state("note_status"),
        Some(&Value::Optional(Some(Box::new(Value::Bool(true))))),
        "save chain reports success through the status binding"
    );
    std::fs::remove_file(&tmp).ok();
}

#[test]
fn ame_toast_retry_action_flows_from_dsl_to_drain() {
    // A failing local action proposes its on_failure toast carrying the
    // retry action declared on the Button's `.toast(...)` modifier.
    let source = r#"
app ToastRetryApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  state count: Int = 9223372036854775807;
  action increment {}
  action bump { count = count + 1; }
  view {
    Button("Bump", action: bump).toast(on_failure: "Bump failed", retry: increment)
  }
}
"#;
    let mut runtime = compile("toast_retry.ame", source).expect("valid app");
    assert!(runtime.invoke_action("bump").is_err());
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Bump failed");
    assert_eq!(drained[0].tone, crate::notification::ToastTone::Error);
    assert_eq!(
        drained[0].retry_action.as_deref(),
        Some("increment"),
        "failure toast carries the declared retry action"
    );
}

#[test]
fn file_dialog_completion_chains_same_action_file_read() {
    use crate::lang::specs::FileDialogCompletion;

    let source = r#"
app ChainApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  bind picked: String? = null;
  bind content: String? = null;
  action open_and_read {
    file_dialog: pick_file;
    bind: picked;
    file_read: { path: picked, into: content }
  }
  view { Text("ok") }
}
"#;
    let tmp = std::env::temp_dir().join(format!("ame_chain_test_{}.txt", std::process::id()));
    std::fs::write(&tmp, "hello from disk").expect("temp file");

    let mut runtime = compile("chain_app.ame", source).expect("valid app");
    runtime.handle_file_dialog_completion(FileDialogCompletion {
        binding: "picked".into(),
        path: Some(tmp.to_string_lossy().into_owned()),
        launched_by: Some("open_and_read".into()),
    });
    assert_eq!(
        runtime.state("content"),
        Some(&Value::Optional(Some(Box::new(Value::String(
            "hello from disk".to_owned()
        )))))
    );
    // Cancellation (path = None) resolves the read as null.
    std::fs::remove_file(&tmp).ok();
    runtime.handle_file_dialog_completion(FileDialogCompletion {
        binding: "picked".into(),
        path: None,
        launched_by: Some("open_and_read".into()),
    });
    assert_eq!(
        runtime.state("content"),
        Some(&Value::Optional(None)),
        "cancelled dialog reads as null"
    );
}

#[test]
fn desktop_file_read_error_message_raises_error_toast() {
    use crate::app::App as _;
    use crate::lang::specs::FILE_READ_ERROR_PREFIX;

    let source = r#"
app ReadErrorApp {
  window { title: "T" size: 640, 480 min_size: 400, 300 }
  bind content: String? = null;
  view { Text("ok") }
}
"#;
    let mut runtime = compile("read_error_app.ame", source).expect("valid app");
    let payload = serde_json::to_string(&serde_json::json!({
        "message": "file_read `/nope` rejected: file too large"
    }))
    .unwrap();
    runtime.on_event(&crate::event::AmeEvent::AppMessage(format!(
        "{FILE_READ_ERROR_PREFIX}{payload}"
    )));
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "file_read `/nope` rejected: file too large");
    assert_eq!(toasts[0].tone, crate::notification::ToastTone::Error);
    // Previous binding value is preserved on failure.
    assert_eq!(runtime.state("content"), Some(&Value::Optional(None)));
}

#[test]
fn ame_toast_priority_flows_from_dsl_to_drain() {
    let source = r#"
app ToastPriorityApp {
  window { title: "Toast" size: 640, 480 min_size: 400, 300 }
  state saved: Bool = false;
  action save { saved = true; }
  view {
    Button("Save", action: save).toast(on_success: "Critical save", priority: critical)
  }
}
"#;
    let mut runtime = compile("toast_priority.ame", source).expect("valid app");
    runtime.invoke_action("save").expect("save resolves");
    let drained = runtime.drain_toasts();
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].message, "Critical save");
    assert_eq!(
        drained[0].priority,
        crate::notification::ToastPriority::Critical
    );
    assert_eq!(drained[0].tone, crate::notification::ToastTone::Success);
}

#[test]
fn deeply_nested_widget_tree_lowers_on_amec_sized_worker_stack() {
    // REQ-367 reproduction: a 126-level nested .ame source under the parser's
    // 128-level limit. The amec worker thread carries 256 MiB which lowers it
    // successfully; here the Rust unit-test worker is reproduced explicitly.
    let mut parts = vec![
        "app DeepNest {".to_owned(),
        "  window { title: \"Deep\" size: 640, 480 min_size: 400, 300 }".to_owned(),
        "  view {".to_owned(),
    ];
    for i in 0..126 {
        parts.push(format!("    {}VStack(spacing: 1) {{", "  ".repeat(i)));
    }
    parts.push("    ".repeat(127) + "Text(\"bottom\")");
    for i in (0..126).rev() {
        parts.push("    ".repeat(i) + "}");
    }
    parts.push("  }".to_owned());
    parts.push("}".to_owned());
    let source = parts.join("\n");
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || -> Result<usize, crate::lang::Diagnostic> {
            let runtime = compile("deep_nest.ame", &source)?;
            let tree = runtime.view_tree()?;
            let mut depth = 0;
            let mut node = &tree.root;
            while !node.children.is_empty() {
                node = &node.children[0];
                depth += 1;
            }
            Ok(depth)
        })
        .expect("worker spawn");
    let depth = handle
        .join()
        .expect("worker joined")
        .expect("deep tree builds");
    assert!(depth >= 120, "expected deep tree, got {}", depth);
}

#[test]
fn ame_shortcut_dispatches_declared_shortcut_action() {
    let source = r#"
app ShortcutToggleApp {
  window { title: "ShortcutToggleApp" size: 400, 300 min_size: 320, 200 }
  state show_palette: Bool = true;
  action toggle_palette { show_palette = false; }
  shortcut Primary "Y" action toggle_palette;
  view {
    VStack(spacing: 8) {
      Caption("test")
    }
  }
}
"#;
    let mut runtime = compile("shortcut_toggle.ame", source).expect("compiles");
    let mut modifiers = crate::event::KeyModifiers::default();
    if cfg!(target_os = "macos") {
        modifiers.super_key = true;
    } else {
        modifiers.control = true;
    }
    let handled = crate::app::App::on_shortcut(&mut runtime, "y", modifiers);
    assert!(handled, "shortcut must fire");
    if cfg!(target_os = "macos") {
        modifiers.super_key = true;
    } else {
        modifiers.control = true;
    }
    let handled = crate::app::App::on_shortcut(&mut runtime, "y", modifiers);
    assert!(handled, "shortcut fires again");
}

#[test]
fn ame_task_toast_combines_loading_and_on_success_toast() {
    let source = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/examples/task_toast.ame"
    ))
    .expect("task_toast.ame exists");
    let mut runtime = compile("task_toast.ame", &source).expect("valid app");
    let tree = runtime.view_tree().expect("lowers to a tree");
    assert!(!tree.root.children.is_empty());
    let toasts = runtime.drain_toasts();
    assert!(
        toasts.is_empty(),
        "toast fires only on completion, not on parse"
    );
}

#[test]
fn ame_button_toast_fires_success_message() {
    let source = r#"
app ToastAction {
  window { title: "Toast" size: 640, 480 min_size: 400, 300 }
  state saved: Bool = false;
  action save { saved = true; }
  view {
    Button("Save", action: save).toast(on_success: "Project saved")
  }
}
"#;
    let mut runtime = compile("toast_action.ame", source).expect("valid app");
    runtime.invoke_action("save").expect("save action resolves");
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "Project saved");
    assert_eq!(toasts[0].tone, crate::notification::ToastTone::Success);

    // A second invocation proposes again (message string stable in debounce).
    runtime.invoke_action("save").expect("save resolves");
    // Within the 1 s collapse window, identical message collapses.
    let toasts = runtime.drain_toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, "Project saved");
}
#[test]
fn set_binding_fast_path_accepts_identical_values_and_still_rejects_bad_types() {
    let source = r#"
app FastBinding {
  window { title: "Fast" size: 640, 480 min_size: 400, 300 }
  bind progress: Int = 15;
  view { ProgressBar(progress) }
}
"#;
    let mut runtime = compile("fast_binding.ame", source).unwrap();
    runtime.set_binding("progress", Value::Int(64)).unwrap();
    // Identical value again: accepted without revalidating, same as before.
    runtime.set_binding("progress", Value::Int(64)).unwrap();
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 64 }
    ));
    // A changed value of the wrong type is still rejected with diagnostics.
    assert!(
        runtime
            .set_binding("progress", Value::String("nope".to_owned()))
            .is_err()
    );
    assert!(matches!(
        runtime.view_tree().unwrap().root.kind,
        crate::view::ViewKind::ProgressBar { value: 64 }
    ));
    // Unknown bindings are still rejected.
    assert!(runtime.set_binding("missing", Value::Int(1)).is_err());
}

#[test]
fn select_with_unmatched_initial_value_falls_back_to_first_option_and_notes() {
    let source = r#"
app RegionPicker {
  window { title: "Region" size: 640, 480 min_size: 400, 300 }
  bind region: String = "Atlantis";
  view {
    Select(region) {
      Option("jp", "Japan")
      Option("kr", "Korea")
    }
  }
}
"#;
    let runtime = compile("region_picker_fallback.ame", source)
        .expect("unmatched initial value must still compile");
    let tree = runtime
        .view_tree()
        .expect("unmatched initial Select value must still lower the view tree");
    fn find_select(node: &crate::view::ViewNode) -> Option<&crate::view::ViewNode> {
        if matches!(&node.kind, crate::view::ViewKind::Select { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_select)
    }
    let select = find_select(&tree.root).expect("select lowered with fallback");
    let crate::view::ViewKind::Select { selected, .. } = &select.kind else {
        panic!("expected Select node");
    };
    assert_eq!(selected, "jp", "first option id must be the fallback");
    let notes = runtime.take_lowering_notes();
    assert!(
        notes
            .iter()
            .any(|note| note.contains("Atlantis") && note.contains("fell back")),
        "fallback diagnostic must be drainable from the runtime; got {notes:?}"
    );
    // Draining again yields nothing until the next rebuild.
    assert!(runtime.take_lowering_notes().is_empty());
}
