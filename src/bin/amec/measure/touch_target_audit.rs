#![allow(dead_code)]
use serde_json::{Value, json};

pub(crate) const INTERACTIVE_TOUCH_KINDS: &[&str] = &[
    "button",
    "checkbox",
    "switch",
    "slider",
    "text_field",
    "text_area",
    "select",
    "radio_button",
    "tab",
    "stepper",
    "menu_item",
    "command_palette",
    "color_picker",
    "font_picker",
    "pagination",
    "knob",
    "selection_item",
];

pub(crate) struct TouchTargetEntry<'a> {
    pub(crate) id: u64,
    pub(crate) kind: &'a str,
    pub(crate) label: Option<&'a str>,
    pub(crate) bounds: Option<[f32; 4]>,
}

/// Expands a `[x, y, width, height]` rectangle by `[left, top, right, bottom]` hit slop.
pub(crate) fn expanded_hit_rect(bounds: [f32; 4], hit_slop: [f32; 4]) -> [f32; 4] {
    let [x, y, w, h] = bounds;
    let [left, top, right, bottom] = hit_slop;
    let left = left.max(0.0);
    let top = top.max(0.0);
    let right = right.max(0.0);
    let bottom = bottom.max(0.0);
    [x - left, y - top, w + left + right, h + top + bottom]
}

/// Intersects `bounds` with a `clip` rectangle (`[x, y, width, height]`), returning `None` if empty.
pub(crate) fn clip_rect(bounds: [f32; 4], clip: [f32; 4]) -> Option<[f32; 4]> {
    let left = bounds[0].max(clip[0]);
    let top = bounds[1].max(clip[1]);
    let right = (bounds[0] + bounds[2]).min(clip[0] + clip[2]);
    let bottom = (bounds[1] + bounds[3]).min(clip[1] + clip[3]);
    let width = right - left;
    let height = bottom - top;
    (width > 0.0 && height > 0.0).then_some([left, top, width, height])
}

/// Returns `true` when two `[x, y, width, height]` rectangles have positive overlapping area.
pub(crate) fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    clip_rect(a, b).is_some()
}

/// Expands `bounds` by `hit_slop` and optionally intersects with `clip`.
pub(crate) fn resolve_effective_bounds(
    bounds: [f32; 4],
    hit_slop: [f32; 4],
    clip: Option<[f32; 4]>,
) -> Option<[f32; 4]> {
    if bounds[2] <= 0.0 || bounds[3] <= 0.0 {
        return None;
    }
    let expanded = expanded_hit_rect(bounds, hit_slop);
    match clip {
        Some(clip) => clip_rect(expanded, clip),
        None => Some(expanded),
    }
}

pub(crate) struct EffectiveTouchTarget<'a> {
    pub(crate) id: u64,
    pub(crate) kind: &'a str,
    pub(crate) label: Option<&'a str>,
    pub(crate) bounds: [f32; 4],
    pub(crate) hit_slop: [f32; 4],
    pub(crate) clip: Option<[f32; 4]>,
    pub(crate) state: TouchTargetState,
}

/// Audits effective hit geometry after applying hit slop and container clipping.
pub(crate) fn evaluate_effective_touch_targets<'a>(
    targets: impl IntoIterator<Item = EffectiveTouchTarget<'a>>,
    min_dp: f32,
) -> (bool, Value) {
    let mut clipped_out_count = 0usize;
    let mut resolved = Vec::new();
    for target in targets {
        if !INTERACTIVE_TOUCH_KINDS.contains(&target.kind) {
            continue;
        }
        let bounds = match target.state {
            TouchTargetState::Active => {
                match resolve_effective_bounds(target.bounds, target.hit_slop, target.clip) {
                    Some(rect) => Some(rect),
                    None => {
                        clipped_out_count += 1;
                        continue;
                    }
                }
            }
            TouchTargetState::Hidden | TouchTargetState::Disabled => Some(target.bounds),
        };
        resolved.push((target.id, target.kind, target.label, bounds, target.state));
    }
    let active_entries: Vec<TouchTargetEntry<'_>> = resolved
        .iter()
        .filter(|(_, _, _, _, state)| *state == TouchTargetState::Active)
        .map(|(id, kind, label, bounds, _)| TouchTargetEntry {
            id: *id,
            kind,
            label: *label,
            bounds: *bounds,
        })
        .collect();
    let overlaps = find_overlapping_targets(&active_entries);
    let (size_passed, mut report) = evaluate_touch_targets_with_state(
        resolved.iter().map(
            |(id, kind, label, bounds, state)| StatefulTouchTargetEntry {
                entry: TouchTargetEntry {
                    id: *id,
                    kind,
                    label: *label,
                    bounds: *bounds,
                },
                state: *state,
            },
        ),
        min_dp,
    );
    let passed = size_passed && overlaps.is_empty();
    if let Some(obj) = report.as_object_mut() {
        obj.insert("clipped_out_count".to_owned(), json!(clipped_out_count));
        obj.insert("overlap_count".to_owned(), json!(overlaps.len()));
        obj.insert("overlap_pairs".to_owned(), json!(overlaps));
        obj.insert("passed".to_owned(), json!(passed));
    }
    (passed, report)
}

/// Returns ID pairs of active interactive touch targets whose positive-area bounds overlap.
pub(crate) fn find_overlapping_targets(entries: &[TouchTargetEntry<'_>]) -> Vec<(u64, u64)> {
    let mut overlaps = Vec::new();
    for (i, a) in entries.iter().enumerate() {
        if !INTERACTIVE_TOUCH_KINDS.contains(&a.kind) {
            continue;
        }
        let Some(ba) = a.bounds.filter(|b| b[2] > 0.0 && b[3] > 0.0) else {
            continue;
        };
        for b in &entries[i + 1..] {
            if !INTERACTIVE_TOUCH_KINDS.contains(&b.kind) {
                continue;
            }
            let Some(bb) = b.bounds.filter(|r| r[2] > 0.0 && r[3] > 0.0) else {
                continue;
            };
            if rects_overlap(ba, bb) {
                overlaps.push((a.id, b.id));
            }
        }
    }
    overlaps
}

/// Visibility/interactivity status for separating skipped targets in audit reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TouchTargetState {
    Active,
    Hidden,
    Disabled,
}

pub(crate) struct StatefulTouchTargetEntry<'a> {
    pub(crate) entry: TouchTargetEntry<'a>,
    pub(crate) state: TouchTargetState,
}

pub(crate) fn evaluate_touch_targets_with_state<'a>(
    entries: impl IntoIterator<Item = StatefulTouchTargetEntry<'a>>,
    min_dp: f32,
) -> (bool, Value) {
    let mut hidden_count = 0usize;
    let mut disabled_count = 0usize;
    let mut active = Vec::new();
    for item in entries {
        if !INTERACTIVE_TOUCH_KINDS.contains(&item.entry.kind) {
            continue;
        }
        match item.state {
            TouchTargetState::Active => active.push(item.entry),
            TouchTargetState::Hidden => hidden_count += 1,
            TouchTargetState::Disabled => disabled_count += 1,
        }
    }
    let (passed, mut report) = evaluate_touch_targets(active, min_dp);
    if let Some(obj) = report.as_object_mut() {
        obj.insert("hidden_count".to_owned(), json!(hidden_count));
        obj.insert("disabled_count".to_owned(), json!(disabled_count));
    }
    (passed, report)
}

pub(crate) fn evaluate_touch_targets<'a>(
    entries: impl IntoIterator<Item = TouchTargetEntry<'a>>,
    min_dp: f32,
) -> (bool, Value) {
    let min_dp = if min_dp.is_finite() && min_dp > 0.0 {
        min_dp
    } else {
        44.0
    };
    let mut checked_count = 0usize;
    let mut missing_geometry = 0usize;
    let mut small = Vec::new();
    for entry in entries {
        if !INTERACTIVE_TOUCH_KINDS.contains(&entry.kind) {
            continue;
        }
        let Some(b) = entry.bounds.filter(|b| b[2] > 0.0 && b[3] > 0.0) else {
            missing_geometry += 1;
            continue;
        };
        checked_count += 1;
        if b[2] < min_dp || b[3] < min_dp {
            small.push(json!({
                "id": entry.id,
                "kind": entry.kind,
                "label": entry.label,
                "width": b[2],
                "height": b[3],
            }));
        }
    }
    let passed = small.is_empty();
    let report = json!({
        "kind": "touch_targets",
        "min_dp": min_dp,
        "checked_count": checked_count,
        "missing_geometry": missing_geometry,
        "small_touch_targets": small.len(),
        "details": small,
        "passed": passed,
    });
    (passed, report)
}

/// High-level summary counts extracted from a touch target audit JSON report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AuditTargetSummary {
    pub(crate) checked_count: usize,
    pub(crate) small_count: usize,
    pub(crate) overlap_count: usize,
    pub(crate) clipped_out_count: usize,
    pub(crate) hidden_count: usize,
    pub(crate) disabled_count: usize,
}

impl AuditTargetSummary {
    pub(crate) const fn has_critical_failures(self) -> bool {
        self.small_count > 0 || self.overlap_count > 0
    }
}

pub(crate) fn summarize_touch_target_report(report: &Value) -> AuditTargetSummary {
    let read = |key: &str| report.get(key).and_then(Value::as_u64).unwrap_or(0) as usize;
    AuditTargetSummary {
        checked_count: read("checked_count"),
        small_count: read("small_touch_targets"),
        overlap_count: read("overlap_count"),
        clipped_out_count: read("clipped_out_count"),
        hidden_count: read("hidden_count"),
        disabled_count: read("disabled_count"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_small_interactive_targets_and_ignores_non_interactive_nodes() {
        let entries = [
            TouchTargetEntry {
                id: 1,
                kind: "button",
                label: Some("Tiny"),
                bounds: Some([0.0, 0.0, 32.0, 44.0]),
            },
            TouchTargetEntry {
                id: 2,
                kind: "text",
                label: Some("Label"),
                bounds: Some([0.0, 0.0, 12.0, 12.0]),
            },
            TouchTargetEntry {
                id: 3,
                kind: "checkbox",
                label: Some("Missing"),
                bounds: None,
            },
            TouchTargetEntry {
                id: 4,
                kind: "switch",
                label: Some("Ok"),
                bounds: Some([0.0, 0.0, 48.0, 44.0]),
            },
        ];
        let (passed, report) = evaluate_touch_targets(entries, 44.0);
        assert!(!passed);
        assert_eq!(report["checked_count"], 2);
        assert_eq!(report["missing_geometry"], 1);
        assert_eq!(report["small_touch_targets"], 1);
        assert_eq!(report["details"][0]["id"], 1);
        assert_eq!(report["passed"], false);
    }

    #[test]
    fn respects_custom_min_dp_and_falls_back_on_invalid_values() {
        let entries = [TouchTargetEntry {
            id: 7,
            kind: "button",
            label: Some("Compact"),
            bounds: Some([0.0, 0.0, 40.0, 40.0]),
        }];
        let (passed_custom, report_custom) = evaluate_touch_targets(entries, 36.0);
        assert!(passed_custom);
        assert_eq!(report_custom["min_dp"], 36.0);

        let entries_invalid = [TouchTargetEntry {
            id: 7,
            kind: "button",
            label: Some("Compact"),
            bounds: Some([0.0, 0.0, 40.0, 40.0]),
        }];
        let (passed_invalid, report_invalid) = evaluate_touch_targets(entries_invalid, f32::NAN);
        assert!(!passed_invalid);
        assert_eq!(report_invalid["min_dp"], 44.0);
    }

    #[test]
    fn computes_hit_slop_clipping_and_overlap() {
        let expanded = expanded_hit_rect([10.0, 10.0, 24.0, 24.0], [10.0, 10.0, 10.0, 10.0]);
        assert_eq!(expanded, [0.0, 0.0, 44.0, 44.0]);

        let clipped = clip_rect(expanded, [5.0, 0.0, 30.0, 40.0]);
        assert_eq!(clipped, Some([5.0, 0.0, 30.0, 40.0]));
        assert_eq!(clip_rect(expanded, [50.0, 50.0, 10.0, 10.0]), None);

        assert!(rects_overlap(
            [0.0, 0.0, 44.0, 44.0],
            [43.0, 0.0, 44.0, 44.0]
        ));
        assert!(!rects_overlap(
            [0.0, 0.0, 44.0, 44.0],
            [44.0, 0.0, 44.0, 44.0]
        ));
    }

    #[test]
    fn separates_hidden_and_disabled_targets_from_active_failures() {
        let entries = [
            StatefulTouchTargetEntry {
                entry: TouchTargetEntry {
                    id: 1,
                    kind: "button",
                    label: Some("Hidden Tiny"),
                    bounds: Some([0.0, 0.0, 10.0, 10.0]),
                },
                state: TouchTargetState::Hidden,
            },
            StatefulTouchTargetEntry {
                entry: TouchTargetEntry {
                    id: 2,
                    kind: "button",
                    label: Some("Disabled Tiny"),
                    bounds: Some([0.0, 0.0, 12.0, 12.0]),
                },
                state: TouchTargetState::Disabled,
            },
            StatefulTouchTargetEntry {
                entry: TouchTargetEntry {
                    id: 3,
                    kind: "tab",
                    label: Some("Active Ok"),
                    bounds: Some([0.0, 0.0, 48.0, 48.0]),
                },
                state: TouchTargetState::Active,
            },
        ];
        let (passed, report) = evaluate_touch_targets_with_state(entries, 44.0);
        assert!(passed);
        assert_eq!(report["checked_count"], 1);
        assert_eq!(report["hidden_count"], 1);
        assert_eq!(report["disabled_count"], 1);
        assert_eq!(report["small_touch_targets"], 0);
    }

    #[test]
    fn detects_overlapping_adjacent_touch_targets() {
        let entries = [
            TouchTargetEntry {
                id: 1,
                kind: "button",
                label: Some("A"),
                bounds: Some([0.0, 0.0, 44.0, 44.0]),
            },
            TouchTargetEntry {
                id: 2,
                kind: "button",
                label: Some("B"),
                bounds: Some([40.0, 0.0, 44.0, 44.0]),
            },
            TouchTargetEntry {
                id: 3,
                kind: "button",
                label: Some("C"),
                bounds: Some([84.0, 0.0, 44.0, 44.0]),
            },
            TouchTargetEntry {
                id: 4,
                kind: "text",
                label: Some("Ignored"),
                bounds: Some([0.0, 0.0, 44.0, 44.0]),
            },
        ];
        assert_eq!(find_overlapping_targets(&entries), vec![(1, 2)]);
    }

    #[test]
    fn audits_effective_bounds_with_hit_slop_clipping_and_overlaps() {
        let targets = [
            EffectiveTouchTarget {
                id: 1,
                kind: "button",
                label: Some("Slop OK"),
                bounds: [10.0, 10.0, 24.0, 24.0],
                hit_slop: [10.0, 10.0, 10.0, 10.0],
                clip: None,
                state: TouchTargetState::Active,
            },
            EffectiveTouchTarget {
                id: 2,
                kind: "tab",
                label: Some("Clipped Out"),
                bounds: [100.0, 0.0, 44.0, 44.0],
                hit_slop: [0.0, 0.0, 0.0, 0.0],
                clip: Some([0.0, 0.0, 80.0, 80.0]),
                state: TouchTargetState::Active,
            },
        ];
        let (passed, report) = evaluate_effective_touch_targets(targets, 44.0);
        assert!(passed);
        assert_eq!(report["checked_count"], 1);
        assert_eq!(report["clipped_out_count"], 1);
        assert_eq!(report["overlap_count"], 0);
        let summary = summarize_touch_target_report(&report);
        assert_eq!(summary.checked_count, 1);
        assert_eq!(summary.clipped_out_count, 1);
        assert!(!summary.has_critical_failures());
    }
}

impl AuditTargetSummary {
    /// Total number of actionable failures (small, overlapping, or clipped-out targets).
    pub(crate) const fn total_failures(self) -> usize {
        self.small_count + self.overlap_count + self.clipped_out_count
    }

    /// Returns true when no actionable touch target failures were recorded.
    pub(crate) const fn is_clean(self) -> bool {
        self.total_failures() == 0
    }
}

#[cfg(test)]
mod audit_summary_helpers_tests {
    use super::*;

    #[test]
    fn audit_summary_total_failures_and_is_clean() {
        let clean = AuditTargetSummary {
            checked_count: 3,
            small_count: 0,
            overlap_count: 0,
            clipped_out_count: 0,
            hidden_count: 1,
            disabled_count: 1,
        };
        assert!(clean.is_clean());
        assert_eq!(clean.total_failures(), 0);

        let failing = AuditTargetSummary {
            small_count: 1,
            overlap_count: 2,
            ..clean
        };
        assert!(!failing.is_clean());
        assert_eq!(failing.total_failures(), 3);
    }
}

impl AuditTargetSummary {
    /// Ratio of total failures to checked targets (`0.0` when none were checked).
    pub(crate) fn failure_rate(self) -> f32 {
        if self.checked_count == 0 {
            return 0.0;
        }
        self.total_failures() as f32 / self.checked_count as f32
    }
}

#[cfg(test)]
mod failure_rate_tests {
    use super::*;

    #[test]
    fn failure_rate_handles_zero_checked_and_ratios() {
        let empty = AuditTargetSummary {
            checked_count: 0,
            small_count: 0,
            overlap_count: 0,
            clipped_out_count: 0,
            hidden_count: 0,
            disabled_count: 0,
        };
        assert_eq!(empty.failure_rate(), 0.0);
        let half = AuditTargetSummary {
            checked_count: 4,
            small_count: 1,
            overlap_count: 1,
            ..empty
        };
        assert!((half.failure_rate() - 0.5).abs() < f32::EPSILON);
    }
}

pub(crate) fn evaluate_measured_touch_targets(
    nodes: &[ame_ui::testing::HeadlessNodeMeasurement],
    occluded: &std::collections::HashSet<ame_ui::view::ViewId>,
    min_dp: f32,
) -> (bool, Value) {
    let stateful = nodes.iter().map(|n| StatefulTouchTargetEntry {
        entry: TouchTargetEntry {
            id: n.id.0,
            kind: n.kind.as_str(),
            label: n.label.as_deref(),
            bounds: n.geometry.map(|g| g.bounds),
        },
        state: if occluded.contains(&n.id) {
            TouchTargetState::Hidden
        } else {
            TouchTargetState::Active
        },
    });
    let (size_passed, mut report) = evaluate_touch_targets_with_state(stateful, min_dp);
    let active: Vec<_> = nodes
        .iter()
        .filter(|n| !occluded.contains(&n.id))
        .map(|n| TouchTargetEntry {
            id: n.id.0,
            kind: n.kind.as_str(),
            label: n.label.as_deref(),
            bounds: n.geometry.map(|g| g.bounds),
        })
        .collect();
    let overlaps = find_overlapping_targets(&active);
    if let Some(obj) = report.as_object_mut() {
        obj.insert("overlap_count".to_owned(), json!(overlaps.len()));
        obj.insert("overlap_pairs".to_owned(), json!(overlaps));
    }
    let summary = summarize_touch_target_report(&report);
    let passed = size_passed && overlaps.is_empty();
    if let Some(obj) = report.as_object_mut() {
        obj.insert("failure_rate".to_owned(), json!(summary.failure_rate()));
        obj.insert("passed".to_owned(), json!(passed));
    }
    (passed, report)
}
