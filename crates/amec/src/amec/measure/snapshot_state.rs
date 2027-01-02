//! Interactive state capture support (`--snapshot-state hover|focus|disabled`) for `amec measure`.

use std::time::Duration;

use ame_ui::testing::{HeadlessMeasurementReport, UiTestHarness};
use ame_ui::view::{ViewKind, ViewTree};
use ame_ui::widgets::FocusStateSnapshot;

const HOVER_SETTLE_MS: u64 = 120;
const FOCUS_SETTLE_MS: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapshotState {
    Hover,
    Focus,
    Disabled,
}

impl SnapshotState {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Hover => "hover",
            Self::Focus => "focus",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SnapshotStateSpec {
    pub(crate) state: SnapshotState,
    pub(crate) target_label: Option<String>,
}

pub(crate) fn parse(raw: &str) -> Result<SnapshotStateSpec, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--snapshot-state requires hover, focus, or disabled".into());
    }
    let (state_raw, label_raw) = match trimmed.split_once(':') {
        Some((s, l)) => (s.trim(), Some(l.trim())),
        None => (trimmed, None),
    };
    let state = match state_raw.to_ascii_lowercase().as_str() {
        "hover" => SnapshotState::Hover,
        "focus" => SnapshotState::Focus,
        "disabled" => SnapshotState::Disabled,
        other => {
            return Err(format!(
                "invalid --snapshot-state '{other}'; expected hover, focus, or disabled"
            ));
        }
    };
    let target_label = match label_raw {
        Some(l) if !l.is_empty() => Some(l.to_owned()),
        Some(_) => {
            return Err("--snapshot-state target label after ':' cannot be empty".into());
        }
        None => None,
    };
    Ok(SnapshotStateSpec {
        state,
        target_label,
    })
}

fn is_interactive_kind(kind: &str) -> bool {
    matches!(
        kind,
        "button"
            | "card"
            | "hit_area"
            | "tab"
            | "tab_item"
            | "text_field"
            | "checkbox"
            | "switch"
            | "select"
    )
}

pub(crate) fn is_disabled_kind(kind: &ViewKind) -> bool {
    matches!(
        kind,
        ViewKind::Button { disabled: true, .. }
            | ViewKind::Checkbox { disabled: true, .. }
            | ViewKind::Switch { disabled: true, .. }
            | ViewKind::TextField { disabled: true, .. }
            | ViewKind::Slider { disabled: true, .. }
            | ViewKind::Stepper { disabled: true, .. }
            | ViewKind::Knob { disabled: true, .. }
            | ViewKind::Timeline { disabled: true, .. }
            | ViewKind::Select { disabled: true, .. }
    )
}

fn node_matches_label(
    tree: &ViewTree,
    id: ame_ui::view::ViewId,
    label: Option<&str>,
    identity: &str,
    query: &str,
) -> bool {
    if label == Some(query) || identity == query {
        return true;
    }
    tree.node(id)
        .and_then(|n| n.accessibility.as_ref())
        .and_then(|a| a.name.as_deref())
        == Some(query)
}

pub(crate) fn select_target_center(
    tree: &ViewTree,
    report: &HeadlessMeasurementReport,
    target_label: Option<&str>,
) -> Option<(String, [f32; 2])> {
    report
        .nodes
        .iter()
        .filter(|n| is_interactive_kind(&n.kind))
        .filter(|n| match target_label {
            Some(query) => node_matches_label(
                tree,
                n.id,
                n.label.as_deref(),
                &format!("{:?}", n.identity),
                query,
            ),
            None => true,
        })
        .find_map(|n| {
            let g = n.geometry?;
            if g.bounds[2] <= 0.0 || g.bounds[3] <= 0.0 {
                return None;
            }
            let name = n
                .label
                .clone()
                .or_else(|| {
                    tree.node(n.id)
                        .and_then(|node| node.accessibility.as_ref())
                        .and_then(|a| a.name.clone())
                })
                .unwrap_or_else(|| format!("{:?}", n.identity));
            Some((name, g.center))
        })
}

pub(crate) struct SavedSnapshotState {
    saved_focus: Option<FocusStateSnapshot>,
    moved_pointer: bool,
    pub(crate) metadata: serde_json::Value,
}

pub(crate) fn apply<A: ame_ui::app::App>(
    harness: &mut UiTestHarness<A>,
    report: &HeadlessMeasurementReport,
    spec: &SnapshotStateSpec,
) -> SavedSnapshotState {
    match spec.state {
        SnapshotState::Hover => {
            if let Some((label, center)) =
                select_target_center(harness.tree(), report, spec.target_label.as_deref())
            {
                let applied = harness
                    .move_pointer(f64::from(center[0]), f64::from(center[1]))
                    .is_ok();
                let _ = harness.advance_time_by(Duration::from_millis(HOVER_SETTLE_MS));
                SavedSnapshotState {
                    saved_focus: None,
                    moved_pointer: applied,
                    metadata: serde_json::json!({
                        "state": spec.state.as_str(),
                        "applied": applied,
                        "target": label,
                        "center": center,
                        "note": if applied {
                            None
                        } else {
                            Some("pointer move to hover target failed")
                        },
                    }),
                }
            } else {
                SavedSnapshotState {
                    saved_focus: None,
                    moved_pointer: false,
                    metadata: serde_json::json!({
                        "state": spec.state.as_str(),
                        "applied": false,
                        "note": "no matching interactive node found to hover",
                    }),
                }
            }
        }
        SnapshotState::Focus => {
            let saved_focus = harness.snapshot_focus_state();
            if let Some((label, center)) =
                select_target_center(harness.tree(), report, spec.target_label.as_deref())
            {
                let applied = harness.focus_at(f64::from(center[0]), f64::from(center[1]));
                let _ = harness.advance_time_by(Duration::from_millis(FOCUS_SETTLE_MS));
                SavedSnapshotState {
                    saved_focus: Some(saved_focus),
                    moved_pointer: false,
                    metadata: serde_json::json!({
                        "state": spec.state.as_str(),
                        "applied": applied,
                        "target": label,
                        "center": center,
                        "note": if applied {
                            None
                        } else {
                            Some("target rejected keyboard focus")
                        },
                    }),
                }
            } else {
                SavedSnapshotState {
                    saved_focus: None,
                    moved_pointer: false,
                    metadata: serde_json::json!({
                        "state": spec.state.as_str(),
                        "applied": false,
                        "note": "no matching interactive node found to focus",
                    }),
                }
            }
        }
        SnapshotState::Disabled => {
            let disabled_count = report
                .nodes
                .iter()
                .filter(|n| {
                    let matches_label = match spec.target_label.as_deref() {
                        Some(query) => node_matches_label(
                            harness.tree(),
                            n.id,
                            n.label.as_deref(),
                            &format!("{:?}", n.identity),
                            query,
                        ),
                        None => true,
                    };
                    matches_label
                        && harness
                            .tree()
                            .node(n.id)
                            .is_some_and(|node| is_disabled_kind(&node.kind))
                })
                .count();
            SavedSnapshotState {
                saved_focus: None,
                moved_pointer: false,
                metadata: serde_json::json!({
                    "state": spec.state.as_str(),
                    "applied": disabled_count > 0,
                    "disabled_nodes": disabled_count,
                    "note": if disabled_count == 0 {
                        Some("no disabled nodes found in view")
                    } else {
                        None
                    },
                }),
            }
        }
    }
}

pub(crate) fn restore<A: ame_ui::app::App>(
    harness: &mut UiTestHarness<A>,
    saved: SavedSnapshotState,
) {
    if saved.moved_pointer {
        let _ = harness.move_pointer(-1000.0, -1000.0);
        let _ = harness.advance_time_by(Duration::from_millis(HOVER_SETTLE_MS));
    }
    if let Some(focus) = saved.saved_focus {
        let _ = harness.restore_focus_state(focus);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_supports_hover_focus_disabled_and_optional_label() {
        assert_eq!(
            parse("hover").unwrap(),
            SnapshotStateSpec {
                state: SnapshotState::Hover,
                target_label: None,
            }
        );
        assert_eq!(
            parse("Focus:Submit").unwrap(),
            SnapshotStateSpec {
                state: SnapshotState::Focus,
                target_label: Some("Submit".into()),
            }
        );
        assert_eq!(
            parse("disabled:Save Changes").unwrap(),
            SnapshotStateSpec {
                state: SnapshotState::Disabled,
                target_label: Some("Save Changes".into()),
            }
        );
        assert!(parse("").is_err());
        assert!(parse("pressed").is_err());
        assert!(parse("hover:").is_err());
    }
}
