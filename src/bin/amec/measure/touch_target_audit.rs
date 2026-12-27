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
}
