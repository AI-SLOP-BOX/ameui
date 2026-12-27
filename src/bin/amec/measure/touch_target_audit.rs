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
