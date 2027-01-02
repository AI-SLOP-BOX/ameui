use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FocusOrderExpectation {
    pub(crate) forward: Vec<String>,
    pub(crate) reverse: Option<Vec<String>>,
}

type NodeLookup =
    HashMap<ame_ui::view::NodePath, (Option<String>, Option<String>, String, Option<[f32; 4]>)>;

#[derive(Clone, Debug)]
struct FocusVisit {
    identity: ame_ui::view::NodePath,
    label: Option<String>,
    accessibility_name: Option<String>,
    kind: String,
    bounds: Option<[f32; 4]>,
    enabled: bool,
    visible: bool,
    display_label: String,
}

pub(crate) fn parse_focus_order_list(raw: &str) -> Vec<String> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    raw.split(',')
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty())
        .collect()
}

fn node_is_enabled(kind: &ame_ui::view::ViewKind) -> bool {
    match kind {
        ame_ui::view::ViewKind::Button { disabled, .. }
        | ame_ui::view::ViewKind::Checkbox { disabled, .. }
        | ame_ui::view::ViewKind::Switch { disabled, .. }
        | ame_ui::view::ViewKind::TextField { disabled, .. }
        | ame_ui::view::ViewKind::Slider { disabled, .. }
        | ame_ui::view::ViewKind::Stepper { disabled, .. }
        | ame_ui::view::ViewKind::Knob { disabled, .. }
        | ame_ui::view::ViewKind::Timeline { disabled, .. }
        | ame_ui::view::ViewKind::Select { disabled, .. } => !*disabled,
        _ => true,
    }
}

fn find_node_by_identity<'a>(
    node: &'a ame_ui::view::ViewNode,
    identity: &ame_ui::view::NodePath,
) -> Option<&'a ame_ui::view::ViewNode> {
    if &node.identity == identity {
        return Some(node);
    }
    for child in &node.children {
        if let Some(found) = find_node_by_identity(child, identity) {
            return Some(found);
        }
    }
    None
}

fn describe_focused_node(
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    identity: &ame_ui::view::NodePath,
    nodes_by_identity: &NodeLookup,
) -> FocusVisit {
    let measured = nodes_by_identity.get(identity);
    let view_node = find_node_by_identity(&harness.tree().root, identity);
    let label = measured.and_then(|(label, _, _, _)| label.clone());
    let accessibility_name = measured.and_then(|(_, a11y, _, _)| a11y.clone());
    let kind = measured
        .map(|(_, _, kind, _)| kind.clone())
        .unwrap_or_else(|| "Unknown".to_owned());
    let bounds = measured.and_then(|(_, _, _, bounds)| *bounds);
    let enabled = view_node.is_none_or(|node| node_is_enabled(&node.kind));
    let visible = bounds.is_some_and(|[_, _, w, h]| w > 0.0 && h > 0.0)
        && view_node.is_none_or(|node| harness.is_focusable(node.id));
    let display_label = label
        .clone()
        .or_else(|| accessibility_name.clone())
        .unwrap_or_else(|| kind.clone());
    FocusVisit {
        identity: identity.clone(),
        label,
        accessibility_name,
        kind,
        bounds,
        enabled,
        visible,
        display_label,
    }
}

struct WalkResult {
    visits: Vec<FocusVisit>,
    wraps: bool,
    disabled_or_hidden_included: bool,
}

fn walk_focus_ring(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    reverse: bool,
    initial_focused: Option<&ame_ui::view::NodePath>,
) -> Result<WalkResult, String> {
    const MAX_STEPS: usize = 256;
    let report = harness
        .measurement_report()
        .map_err(|error| error.to_string())?;
    let nodes_by_identity = report
        .nodes
        .iter()
        .map(|node| {
            (
                node.identity.clone(),
                (
                    node.label.clone(),
                    node.accessibility_name.clone(),
                    node.kind.clone(),
                    node.visual_bounds
                        .or_else(|| node.geometry.as_ref().map(|g| g.bounds)),
                ),
            )
        })
        .collect::<HashMap<_, _>>();

    let mut visits = Vec::new();
    let mut seen = HashSet::new();
    let mut wraps = false;
    let mut disabled_or_hidden_included = false;

    for _ in 0..MAX_STEPS {
        let moved = harness
            .tab_and_rebuild(reverse)
            .map_err(|error| error.to_string())?;
        if !moved {
            break;
        }
        let Some(focused) = harness.focused_node_identity() else {
            break;
        };

        if let Some(init_id) = initial_focused {
            let visit = describe_focused_node(harness, &focused, &nodes_by_identity);
            if !visit.enabled || !visit.visible {
                disabled_or_hidden_included = true;
            }
            if &focused == init_id {
                visits.push(visit);
                wraps = true;
                break;
            }
            if !seen.insert(focused.clone()) {
                break;
            }
            visits.push(visit);
        } else {
            if let Some(first) = visits.first()
                && first.identity == focused
            {
                wraps = true;
                break;
            }
            if !seen.insert(focused.clone()) {
                break;
            }
            let visit = describe_focused_node(harness, &focused, &nodes_by_identity);
            if !visit.enabled || !visit.visible {
                disabled_or_hidden_included = true;
            }
            visits.push(visit);
        }
    }

    Ok(WalkResult {
        visits,
        wraps,
        disabled_or_hidden_included,
    })
}

#[derive(Serialize)]
struct FocusOrderVisitReport<'a> {
    index: usize,
    label: Option<&'a str>,
    accessibility_name: Option<&'a str>,
    display_label: &'a str,
    kind: &'a str,
    identity: &'a ame_ui::view::NodePath,
    bounds: Option<[f32; 4]>,
    enabled: bool,
    visible: bool,
}

#[derive(Serialize)]
struct FocusOrderComparison {
    direction: &'static str,
    expected: Vec<String>,
    actual: Vec<String>,
    passed: bool,
    mismatch_index: Option<usize>,
    expected_at_mismatch: Option<String>,
    actual_at_mismatch: Option<String>,
}

#[derive(Serialize)]
struct FocusOrderReport<'a> {
    initial_focus: Option<&'a ame_ui::view::NodePath>,
    focus_trap_active: bool,
    focus_trap_scope: Option<&'a ame_ui::view::NodePath>,
    forward: Vec<FocusOrderVisitReport<'a>>,
    reverse: Vec<FocusOrderVisitReport<'a>>,
    forward_labels: &'a [String],
    reverse_labels: &'a [String],
    forward_wraps: bool,
    reverse_wraps: bool,
    disabled_or_hidden_included: bool,
    expectations: Vec<FocusOrderComparison>,
    passed: bool,
}

fn compare_order(
    direction: &'static str,
    expected: &[String],
    actual: &[String],
) -> (FocusOrderComparison, bool) {
    let min_len = expected.len().min(actual.len());
    let mut mismatch_index = None;
    for idx in 0..min_len {
        if expected[idx] != actual[idx] {
            mismatch_index = Some(idx);
            break;
        }
    }
    if mismatch_index.is_none() && expected.len() != actual.len() {
        mismatch_index = Some(min_len);
    }
    let passed = mismatch_index.is_none();
    let expected_at_mismatch = mismatch_index.and_then(|idx| expected.get(idx).cloned());
    let actual_at_mismatch = mismatch_index.and_then(|idx| actual.get(idx).cloned());
    (
        FocusOrderComparison {
            direction,
            expected: expected.to_vec(),
            actual: actual.to_vec(),
            passed,
            mismatch_index,
            expected_at_mismatch,
            actual_at_mismatch,
        },
        passed,
    )
}

fn visit_to_report(index: usize, visit: &FocusVisit) -> FocusOrderVisitReport<'_> {
    FocusOrderVisitReport {
        index,
        label: visit.label.as_deref(),
        accessibility_name: visit.accessibility_name.as_deref(),
        display_label: &visit.display_label,
        kind: &visit.kind,
        identity: &visit.identity,
        bounds: visit.bounds,
        enabled: visit.enabled,
        visible: visit.visible,
    }
}

pub(crate) fn probe_focus_order(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    expectations: &[FocusOrderExpectation],
) -> Result<(serde_json::Value, bool), String> {
    let initial_snapshot = harness.snapshot_focus_state();
    let initial_focused = harness.focused_node_identity();
    let focus_trap_scope = harness.active_focus_trap_scope();

    let forward = walk_focus_ring(harness, false, initial_focused.as_ref())?;
    harness
        .restore_focus_state(initial_snapshot.clone())
        .map_err(|error| error.to_string())?;
    let reverse = walk_focus_ring(harness, true, initial_focused.as_ref())?;
    harness
        .restore_focus_state(initial_snapshot)
        .map_err(|error| error.to_string())?;

    let forward_labels: Vec<String> = forward
        .visits
        .iter()
        .map(|visit| visit.display_label.clone())
        .collect();
    let reverse_labels: Vec<String> = reverse
        .visits
        .iter()
        .map(|visit| visit.display_label.clone())
        .collect();

    let disabled_or_hidden_included =
        forward.disabled_or_hidden_included || reverse.disabled_or_hidden_included;

    let mut expectation_results = Vec::new();
    let mut all_passed = !disabled_or_hidden_included;

    for exp in expectations {
        let (fwd_json, fwd_ok) = compare_order("forward", &exp.forward, &forward_labels);
        all_passed &= fwd_ok;
        expectation_results.push(fwd_json);

        let expected_reverse = if let Some(explicit) = &exp.reverse {
            explicit.clone()
        } else if initial_focused.is_some() && exp.forward.len() > 1 {
            let mut rotated = exp.forward[..exp.forward.len() - 1]
                .iter()
                .rev()
                .cloned()
                .collect::<Vec<_>>();
            if let Some(last) = exp.forward.last() {
                rotated.push(last.clone());
            }
            rotated
        } else {
            exp.forward.iter().rev().cloned().collect()
        };
        let (rev_json, rev_ok) = compare_order("reverse", &expected_reverse, &reverse_labels);
        all_passed &= rev_ok;
        expectation_results.push(rev_json);
    }

    let report = FocusOrderReport {
        initial_focus: initial_focused.as_ref(),
        focus_trap_active: focus_trap_scope.is_some(),
        focus_trap_scope: focus_trap_scope.as_ref(),
        forward: forward
            .visits
            .iter()
            .enumerate()
            .map(|(i, v)| visit_to_report(i, v))
            .collect(),
        reverse: reverse
            .visits
            .iter()
            .enumerate()
            .map(|(i, v)| visit_to_report(i, v))
            .collect(),
        forward_labels: &forward_labels,
        reverse_labels: &reverse_labels,
        forward_wraps: forward.wraps,
        reverse_wraps: reverse.wraps,
        disabled_or_hidden_included,
        expectations: expectation_results,
        passed: all_passed,
    };
    let report = serde_json::to_value(&report).map_err(|error| error.to_string())?;

    Ok((report, all_passed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_collects_forward_and_reverse_and_excludes_disabled_and_hidden() {
        let source = r#"
app FocusOrderProbe {
  window { title: "Focus order probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind name: String = "";
  bind email: String = "";
  bind show_hidden: Bool = false;
  action submit;
  view {
    VStack(spacing: 8) {
      TextField(name, "Name")
      Button("DisabledBtn", action: submit, disabled: true)
      If(show_hidden) {
        Button("HiddenBtn", action: submit)
      }
      TextField(email, "Email")
      Button("Continue", action: submit)
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("focus_order_probe.ame", source).unwrap();
        let mut harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();

        let (probe, passed) = probe_focus_order(
            &mut harness,
            &[FocusOrderExpectation {
                forward: vec!["Name".into(), "Email".into(), "Continue".into()],
                reverse: None,
            }],
        )
        .unwrap();
        assert!(passed, "expected pass, got {probe}");
        assert_eq!(
            probe["forward_labels"],
            serde_json::json!(["Name", "Email", "Continue"])
        );
        assert_eq!(
            probe["reverse_labels"],
            serde_json::json!(["Continue", "Email", "Name"])
        );
        assert_eq!(probe["forward_wraps"], serde_json::json!(true));
        assert_eq!(probe["reverse_wraps"], serde_json::json!(true));
        assert_eq!(
            probe["disabled_or_hidden_included"],
            serde_json::json!(false)
        );
    }

    #[test]
    fn probe_reports_mismatch_index_and_actual_order() {
        let source = r#"
app FocusOrderMismatch {
  window { title: "Focus order mismatch" size: 640, 480 min_size: 320, 240 }
  bind name: String = "";
  bind email: String = "";
  action submit;
  view {
    VStack(spacing: 8) {
      TextField(name, "Name")
      TextField(email, "Email")
      Button("Continue", action: submit)
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("focus_order_mismatch.ame", source).unwrap();
        let mut harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();

        let (probe, passed) = probe_focus_order(
            &mut harness,
            &[FocusOrderExpectation {
                forward: vec!["Name".into(), "Wrong".into(), "Continue".into()],
                reverse: None,
            }],
        )
        .unwrap();
        assert!(!passed);
        assert_eq!(
            probe["expectations"][0]["mismatch_index"],
            serde_json::json!(1)
        );
        assert_eq!(
            probe["expectations"][0]["expected_at_mismatch"],
            serde_json::json!("Wrong")
        );
        assert_eq!(
            probe["expectations"][0]["actual_at_mismatch"],
            serde_json::json!("Email")
        );
    }

    #[test]
    fn probe_audits_dialog_focus_trap_and_restores_focus_on_close() {
        let source = r#"
app DialogFocusTrapProbe {
  window { title: "Dialog trap probe" size: 640, 480 min_size: 320, 240 }
  bind open: Bool = false;
  bind note: String = "";
  action open_dialog { open = true; }
  action close_dialog { open = false; }
  action noop;
  view {
    If(open) {
      Overlay(action: close_dialog) {
        VStack(spacing: 8) {
          Button("Open dialog", action: open_dialog)
          Button("Outside", action: noop)
        }
        VStack(spacing: 8) {
          TextField(note, "Dialog note")
          Button("Confirm", action: close_dialog)
        }
      }
    } else {
      VStack(spacing: 8) {
        Button("Open dialog", action: open_dialog)
        Button("Outside", action: noop)
      }
    }
  }
}
"#;
        let runtime = ame_ui::lang::compile("dialog_trap.ame", source).unwrap();
        let mut harness = ame_ui::testing::UiTestHarness::new(
            runtime,
            ame_ui::app::Viewport {
                width: 640,
                height: 480,
            },
        )
        .unwrap();

        // Focus "Open dialog" first via Tab, then open the dialog.
        assert!(harness.tab_and_rebuild(false).unwrap());
        let open_id = harness
            .focused_node_identity()
            .expect("focused Open dialog");

        let (before_probe, before_ok) = probe_focus_order(
            &mut harness,
            &[FocusOrderExpectation {
                forward: vec!["Outside".into(), "Open dialog".into()],
                reverse: None,
            }],
        )
        .unwrap();
        assert!(before_ok, "before_probe: {before_probe}");

        let open_btn = harness.find_button("Open dialog").unwrap();
        assert!(harness.click_interactive(open_btn).unwrap());

        let (trap_probe, trap_ok) = probe_focus_order(
            &mut harness,
            &[FocusOrderExpectation {
                forward: vec!["Dialog note".into(), "Confirm".into()],
                reverse: None,
            }],
        )
        .unwrap();
        assert!(trap_ok, "trap_probe: {trap_probe}");
        assert_eq!(trap_probe["focus_trap_active"], serde_json::json!(true));

        let confirm_btn = harness.find_button("Confirm").unwrap();
        assert!(harness.click_interactive(confirm_btn).unwrap());
        assert_eq!(
            harness.focused_node_identity(),
            Some(open_id),
            "closing dialog should restore focus to the opener"
        );
    }

    #[test]
    fn measure_cli_expect_focus_order_passes_and_fails_with_mismatch_details() {
        let dir = std::env::temp_dir().join(format!("amec-focus-order-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ame_path = dir.join("focus_order.ame");
        let source = r#"
app FocusOrderProbe {
  window { title: "Focus order probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind name: String = "";
  bind email: String = "";
  action submit;
  view {
    VStack(spacing: 8) {
      TextField(name, "Name")
      TextField(email, "Email")
      Button("Continue", action: submit)
    }
  }
}
"#;
        std::fs::write(&ame_path, source).unwrap();

        let runtime_ok = ame_ui::lang::compile("focus_order.ame", source).unwrap();
        let ok = crate::measure::run(
            ame_path.display().to_string(),
            source.to_owned(),
            runtime_ok,
            1.0,
            vec![
                "--probe-focus-order".into(),
                "--expect-focus-order".into(),
                "Name,Email,Continue".into(),
                "--output".into(),
                "quiet".into(),
            ],
        );
        assert!(ok.is_ok(), "expected CLI probe to pass: {ok:?}");

        let runtime_err = ame_ui::lang::compile("focus_order.ame", source).unwrap();
        let err = crate::measure::run(
            ame_path.display().to_string(),
            source.to_owned(),
            runtime_err,
            1.0,
            vec![
                "--expect-focus-order".into(),
                "Name,Wrong,Continue".into(),
                "--output".into(),
                "quiet".into(),
            ],
        )
        .unwrap_err();
        assert!(err.contains("mismatch_index=1"), "unexpected err: {err}");
        assert!(
            err.contains(r#"["Name","Email","Continue"]"#),
            "unexpected err: {err}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
