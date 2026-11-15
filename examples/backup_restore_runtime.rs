//! Demonstrates the restore-execution pattern against `ame_ui::backup::BackupHistory`:
//! the host renders the ledger with `set_binding`, and a row's `Restore` button
//! dispatches `restore_entry` with the row key in the event's stable target
//! path. The host resolves the row, takes a `Prerestore` safety snapshot, and
//! completes it — the ledger then shows the restore was run with a safety net.

use ame_ui::{
    app::{self, App, WindowConfig},
    backup::BackupTrigger,
    event::AmeEvent,
    lang::{AmeRuntime, Value, compile},
    view::{NodePath, NodePathSegment, ViewTree},
};

struct BackupRestoreApp {
    ui: AmeRuntime,
}

impl BackupRestoreApp {
    fn new() -> Self {
        Self {
            ui: compile(
                "backup_restore_runtime.ame",
                include_str!("backup_restore_runtime.ame"),
            )
            .expect("backup_restore_runtime.ame compiles"),
        }
    }

    /// Push the current ledger into the `backups` binding as host-owned rows.
    fn refresh_rows(&mut self) {
        let rows = self
            .ui
            .backup_history()
            .into_iter()
            .map(|snapshot| {
                Value::Record(
                    [
                        ("id".to_string(), Value::Int(snapshot.id as i64)),
                        ("label".to_string(), Value::String(snapshot.label.clone())),
                        (
                            "trigger".to_string(),
                            Value::String(format!("{:?}", snapshot.trigger).to_lowercase()),
                        ),
                        (
                            "size_bytes".to_string(),
                            Value::Int(snapshot.size_bytes as i64),
                        ),
                        (
                            "state".to_string(),
                            Value::String(format!("{:?}", snapshot.state).to_lowercase()),
                        ),
                    ]
                    .into_iter()
                    .collect(),
                )
            })
            .collect::<Vec<_>>();
        if let Err(error) = self.ui.set_binding("backups", Value::List(rows)) {
            eprintln!("could not push backups binding: {error}");
        }
    }

    fn seed_history(&mut self) {
        // Three rows, three states: a completed restore target, an in-flight
        // row the host should reject, and a failed row.
        let completed = self
            .ui
            .record_backup("Auto-save", 229_376, BackupTrigger::AutoSave);
        let _ = self
            .ui
            .complete_backup(completed, ame_ui::backup::BackupState::Completed, None);

        let _pending = self
            .ui
            .record_backup("Manual snapshot", 512, BackupTrigger::Manual);

        let failed = self
            .ui
            .record_backup("Nightly mirror", 1_048_576, BackupTrigger::Scheduled);
        let _ = self.ui.complete_backup(
            failed,
            ame_ui::backup::BackupState::Failed,
            Some("disk full".to_owned()),
        );
        self.refresh_rows();
    }

    /// Row-scoped restore flow: keyed off the stable target path emitted by the
    /// `ForEach` row's `Restore` button.
    fn restore_from_row(&mut self, path: &NodePath) {
        let key = path.segments.iter().find_map(|segment| match segment {
            NodePathSegment::Key(key) => Some(key),
            _ => None,
        });
        let Some(key) = key else {
            self.set_note("restore: could not resolve the selected backup", "failed");
            return;
        };
        let key_text = match key {
            ame_ui::view::StableKey::Integer(value) => value.to_string(),
            ame_ui::view::StableKey::Unsigned(value) => value.to_string(),
            ame_ui::view::StableKey::String(value) => value.clone(),
        };
        let Ok(target_id) = key_text.parse::<u64>() else {
            self.set_note("restore: row key is not a backup id", "failed");
            return;
        };
        let Some(target) = self
            .ui
            .backup_history()
            .into_iter()
            .find(|snapshot| snapshot.id == target_id)
        else {
            self.set_note(
                "restore: snapshot was pruned by the budget policy",
                "failed",
            );
            return;
        };
        if target.is_in_flight() {
            self.set_note(
                &format!("restore: `{}` is still in flight", target.label),
                "failed",
            );
            return;
        }
        if !matches!(target.state, ame_ui::backup::BackupState::Completed) {
            self.set_note(
                &format!(
                    "restore: `{}` did not complete; pick a completed backup",
                    target.label
                ),
                "failed",
            );
            return;
        }
        // Safety net: always take a pre-restore snapshot before overwriting.
        let safety = self.ui.record_backup(
            "Pre-restore safety",
            target.size_bytes,
            BackupTrigger::PreRestore,
        );
        let _ = self
            .ui
            .complete_backup(safety, ame_ui::backup::BackupState::Completed, None);
        self.set_note(
            &format!(
                "restore: restored `{}` ({:.0} KiB) with a pre-restore safety snapshot",
                target.label,
                target.size_bytes as f64 / 1024.0
            ),
            "restored",
        );
        self.refresh_rows();
    }

    fn set_note(&mut self, note: &str, status: &str) {
        let _ = self
            .ui
            .set_binding("result_note", Value::String(note.to_owned()));
        let _ = self
            .ui
            .set_binding("restore_status", Value::String(status.to_owned()));
    }
}

impl App for BackupRestoreApp {
    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.ui.view_tree().ok()
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::ActionInvoked {
                action_id, value, ..
            } if action_id == "restore_entry" && value.is_none() => {
                // `ActionInvoked.target` is the node id in the current tree;
                // walking the tree yields the stable row path for that row.
                if let Some(path) = self.row_path_for_target(event) {
                    self.restore_from_row(&path);
                }
            }
            _ => {}
        }
    }
}

impl BackupRestoreApp {
    /// Walk the current view tree for the button node whose id is `target` and
    /// whose action is `restore_entry`; return its stable identity path.
    fn row_path_for_target(&self, event: &AmeEvent) -> Option<NodePath> {
        let AmeEvent::ActionInvoked { target, .. } = event else {
            return None;
        };
        let tree = self.ui.view_tree().ok()?;
        fn walk(
            node: &ame_ui::view::ViewNode,
            target: ame_ui::view::ViewId,
            out: &mut Option<NodePath>,
        ) {
            if out.is_some() {
                return;
            }
            if node.id == target {
                *out = Some(node.identity.clone());
                return;
            }
            for child in &node.children {
                walk(child, target, out);
            }
        }
        let mut found = None;
        walk(&tree.root, *target, &mut found);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::{NodePathSegment, StableKey};

    fn keyed_path(key: i64) -> NodePath {
        NodePath {
            segments: vec![
                NodePathSegment::Slot(0),
                NodePathSegment::Key(StableKey::Integer(key)),
                NodePathSegment::Slot(0),
            ],
        }
    }

    #[test]
    fn seed_then_restore_a_completed_snapshot_with_a_prerestore_safety_net() {
        let mut app = BackupRestoreApp::new();
        app.seed_history();

        let completed_id = app
            .ui
            .backup_history()
            .into_iter()
            .find(|s| s.label == "Auto-save")
            .expect("the completed Auto-save snapshot exists")
            .id;

        // Restore the completed snapshot by row path.
        app.restore_from_row(&keyed_path(completed_id as i64));
        assert_eq!(
            app.ui.state("restore_status"),
            Some(&Value::String("restored".to_owned()))
        );
        let note = match app.ui.state("result_note") {
            Some(Value::String(note)) => note.clone(),
            other => panic!("restore_status binding missing: {other:?}"),
        };
        assert!(
            note.contains("Auto-save"),
            "note mentions the target: {note}"
        );
        // The pre-restore safety snapshot is now part of the ledger.
        assert!(
            app.ui
                .backup_history()
                .iter()
                .any(|snapshot| snapshot.trigger == BackupTrigger::PreRestore
                    && snapshot.label == "Pre-restore safety"),
            "prerestore safety snapshot recorded: {:?}",
            app.ui.backup_history()
        );
    }

    #[test]
    fn restore_button_drives_the_host_flow_through_on_event() {
        let mut app = BackupRestoreApp::new();
        app.seed_history();
        let target = {
            let tree = app.ui.view_tree().expect("tree builds");
            fn walk(
                node: &ame_ui::view::ViewNode,
                out: &mut Option<ame_ui::view::ViewId>,
                action: &str,
            ) {
                if out.is_some() {
                    return;
                }
                if tree_button_action_id(node) == Some(action) {
                    *out = Some(node.id);
                    return;
                }
                for child in &node.children {
                    walk(child, out, action);
                }
            }
            let mut found = None;
            walk(&tree.root, &mut found, "restore_entry");
            found.expect("restore button is painted in the current tree")
        };
        let event = AmeEvent::ActionInvoked {
            target,
            action_id: "restore_entry".to_owned(),
            value: None,
        };
        App::on_event(&mut app, &event);
        // A keyed target path resolves to the Auto-save row regardless of paint order.
        assert_eq!(
            app.ui.state("restore_status"),
            Some(&Value::String("restored".to_owned()))
        );
        fn tree_button_action_id(node: &ame_ui::view::ViewNode) -> Option<&str> {
            match &node.kind {
                ame_ui::view::ViewKind::Button { action_id, .. } => action_id.as_deref(),
                _ => None,
            }
        }
    }

    #[test]
    fn restoring_an_inflight_snapshot_is_rejected() {
        let mut app = BackupRestoreApp::new();
        app.seed_history();
        let pending_id = app
            .ui
            .backup_history()
            .into_iter()
            .find(|s| s.label == "Manual snapshot")
            .expect("the pending Manual snapshot exists")
            .id;
        app.restore_from_row(&keyed_path(pending_id as i64));
        assert_eq!(
            app.ui.state("restore_status"),
            Some(&Value::String("failed".to_owned()))
        );
        assert!(
            !app.ui
                .backup_history()
                .iter()
                .any(|snapshot| snapshot.trigger == BackupTrigger::PreRestore)
        );
    }

    #[test]
    fn restoring_a_failed_snapshot_is_rejected() {
        let mut app = BackupRestoreApp::new();
        app.seed_history();
        let failed_id = app
            .ui
            .backup_history()
            .into_iter()
            .find(|s| s.label == "Nightly mirror")
            .expect("the failed Nightly snapshot exists")
            .id;
        app.restore_from_row(&keyed_path(failed_id as i64));
        assert_eq!(
            app.ui.state("restore_status"),
            Some(&Value::String("failed".to_owned()))
        );
        assert!(
            !app.ui
                .backup_history()
                .iter()
                .any(|snapshot| snapshot.trigger == BackupTrigger::PreRestore)
        );
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = BackupRestoreApp::new();
    app.seed_history();
    app::run(app)?;
    Ok(())
}
