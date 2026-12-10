//! REQ-494: `amec measure --list-targets` implementation.

use super::*;

#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
}

fn layout_geometry(node: &ViewNode, mut rect: Rect) -> Rect {
    match &node.kind {
        ViewKind::Frame { width, height, .. } => {
            if let Some(width) = width {
                rect.width = *width as f32;
            }
            if let Some(height) = height {
                rect.height = *height as f32;
            }
        }
        ViewKind::Offset { x, y } => {
            rect.x += *x as f32;
            rect.y += *y as f32;
        }
        ViewKind::Positioned {
            top,
            right,
            bottom,
            left,
        } => {
            if let Some(left) = left {
                rect.x = *left as f32;
            }
            if let Some(top) = top {
                rect.y = *top as f32;
            }
            if let (Some(left), Some(right)) = (left, right)
                && *right >= *left
            {
                rect.width = (*right - *left) as f32;
            }
            if let (Some(top), Some(bottom)) = (top, bottom)
                && *bottom >= *top
            {
                rect.height = (*bottom - *top) as f32;
            }
        }
        ViewKind::Padding { insets } => {
            rect.x += insets.left as f32;
            rect.y += insets.top as f32;
            rect.width = (rect.width - (insets.left + insets.right) as f32).max(0.0);
            rect.height = (rect.height - (insets.top + insets.bottom) as f32).max(0.0);
        }
        _ => {}
    }
    rect
}

fn intrinsic_size(node: &ViewNode, mut rect: Rect) -> Rect {
    match &node.kind {
        ViewKind::Image { width, height, .. }
        | ViewKind::AssetImage { width, height, .. }
        | ViewKind::Svg { width, height, .. }
        | ViewKind::Skeleton { width, height, .. } => {
            if rect.width == 0.0 {
                rect.width = *width as f32;
            }
            if rect.height == 0.0 {
                rect.height = *height as f32;
            }
        }
        ViewKind::TextArea { height, .. }
        | ViewKind::ScrollView { height, .. }
        | ViewKind::VirtualList { height, .. }
        | ViewKind::Timeline { height, .. } => {
            if rect.height == 0.0 {
                rect.height = *height as f32;
            }
        }
        ViewKind::TextSized { size, .. } | ViewKind::TextWeighted { size, .. }
            if rect.height == 0.0 =>
        {
            rect.height = *size as f32;
        }
        _ => {}
    }
    rect
}

fn role_label(node: &ViewNode) -> Option<(&'static str, String)> {
    let explicit_role = node.accessibility.as_ref().and_then(|props| props.role);
    let role = match explicit_role {
        Some(AccessibilityRole::Button) => "button",
        Some(AccessibilityRole::Checkbox) => "checkbox",
        Some(AccessibilityRole::TextField) => "textfield",
        Some(AccessibilityRole::TextArea) => "textarea",
        Some(AccessibilityRole::Slider) => "slider",
        Some(AccessibilityRole::Select) => "select",
        Some(AccessibilityRole::Heading) => "heading",
        Some(AccessibilityRole::Image) => "image",
        Some(AccessibilityRole::Status) => "status",
        Some(AccessibilityRole::Group) => "group",
        None => inferred_role(&node.kind)?,
    };
    let label = node
        .accessibility
        .as_ref()
        .and_then(|props| props.name.clone())
        .unwrap_or_else(|| inferred_label(&node.kind));
    Some((role, label))
}

fn inferred_role(kind: &ViewKind) -> Option<&'static str> {
    Some(match kind {
        ViewKind::Button { .. } | ViewKind::AccessibleHitArea { .. } => "button",
        ViewKind::Checkbox { .. } => "checkbox",
        ViewKind::Switch { .. } => "switch",
        ViewKind::TextField { .. } => "textfield",
        ViewKind::TextArea { .. } => "textarea",
        ViewKind::Select { .. } => "select",
        ViewKind::Slider { .. } => "slider",
        ViewKind::Stepper { .. } => "stepper",
        ViewKind::ColorPicker { .. } => "colorpicker",
        ViewKind::DatePicker { .. } => "datepicker",
        ViewKind::Timeline { .. } => "timeline",
        ViewKind::ProgressBar { .. } => "progressbar",
        ViewKind::Accordion { .. } => "accordion",
        ViewKind::Pagination { .. } => "pagination",
        ViewKind::Badge { .. } => "badge",
        ViewKind::CommandPalette { .. } => "commandpalette",
        ViewKind::FontPicker { .. } => "fontpicker",
        ViewKind::GradientPicker { .. } => "gradientpicker",
        ViewKind::CurveEditor { .. } => "curveeditor",
        ViewKind::SelectionItem { .. } => "listitem",
        ViewKind::DragSource { .. } => "dragsource",
        ViewKind::DropTarget { .. } => "droptarget",
        ViewKind::GestureSurface { .. } => "gesture",
        _ => return None,
    })
}

fn inferred_label(kind: &ViewKind) -> String {
    match kind {
        ViewKind::Button { label, .. }
        | ViewKind::Checkbox { label, .. }
        | ViewKind::Switch { label, .. } => label.clone(),
        ViewKind::TextField { placeholder, .. } | ViewKind::TextArea { placeholder, .. } => {
            placeholder.clone()
        }
        ViewKind::Select {
            selected, options, ..
        } => options
            .iter()
            .find(|option| &option.id == selected)
            .map_or_else(String::new, |option| option.label.clone()),
        ViewKind::Badge { text, .. } => text.clone(),
        ViewKind::Accordion { header, .. } => header.clone(),
        // A selectable row has no `label` field; its stable key is the name
        // screen readers (and semantic_tree) already expose.
        ViewKind::SelectionItem { key, .. } => key.clone(),
        _ => String::new(),
    }
}

fn current_value(kind: &ViewKind) -> Value {
    match kind {
        ViewKind::TextField { value, .. } | ViewKind::TextArea { value, .. } => json!(value),
        ViewKind::Checkbox { checked, .. } | ViewKind::Switch { checked, .. } => json!(checked),
        ViewKind::Slider { value, .. } | ViewKind::Stepper { value, .. } => json!(value),
        ViewKind::Select { selected, .. } | ViewKind::FontPicker { selected, .. } => {
            json!(selected)
        }
        ViewKind::ProgressBar { value, .. } => json!(value),
        ViewKind::Timeline { playhead, .. } => json!(playhead),
        ViewKind::Accordion { expanded, .. } => json!(expanded),
        ViewKind::Pagination { page, .. } => json!(page),
        _ => Value::Null,
    }
}

fn action_id(kind: &ViewKind) -> Option<String> {
    match kind {
        ViewKind::Button { action_id, .. }
        | ViewKind::Checkbox { action_id, .. }
        | ViewKind::Switch { action_id, .. }
        | ViewKind::Slider { action_id, .. }
        | ViewKind::Stepper { action_id, .. }
        | ViewKind::Select { action_id, .. } => action_id.clone(),
        ViewKind::DragSource { action_id, .. } | ViewKind::DropTarget { action_id, .. } => {
            Some(action_id.clone())
        }
        ViewKind::TextField {
            change_action_id,
            submit_action_id,
            ..
        } => change_action_id
            .clone()
            .or_else(|| submit_action_id.clone()),
        ViewKind::TextArea {
            change_action_id, ..
        } => change_action_id.clone(),
        _ => None,
    }
}

/// Best-effort binding discovery from the `.ame` source. The lowered view tree
/// carries resolved values but not the declaration name, so we recover the
/// binding by reading the constructor's first bare-identifier argument.
fn binding_for_label(source: &str, label: &str) -> Option<String> {
    let bound_widgets = [
        "TextField",
        "TextArea",
        "Slider",
        "Stepper",
        "Select",
        "DragValue",
        "ValueSlider",
        "UnitPicker",
        "ColorPicker",
        "DatePicker",
        "Checkbox",
        "Switch",
    ];
    for line in source.lines() {
        if !line.contains(label) {
            continue;
        }
        for widget in bound_widgets {
            let Some(marker) = line.find(widget) else {
                continue;
            };
            let rest = &line[marker + widget.len()..];
            let Some(open) = rest.find('(') else {
                continue;
            };
            let args = &rest[open + 1..];
            let first = args.split(',').next().unwrap_or("").trim();
            let is_ident = !first.is_empty()
                && first
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && !first.starts_with('"');
            if is_ident {
                return Some(first.to_owned());
            }
            // `Checkbox("label", binding, ...)`: binding is the second argument.
            let second = args.split(',').nth(1).unwrap_or("").trim();
            if second
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && !second.is_empty()
            {
                return Some(second.to_owned());
            }
        }
    }
    None
}

fn walk_targets(
    node: &ViewNode,
    scale: f32,
    inherited: Rect,
    source: &str,
    bounds_lookup: &mut dyn FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
    out: &mut Vec<Value>,
) {
    let rect = intrinsic_size(node, layout_geometry(node, inherited));
    let resolved = bounds_lookup(node.id)
        .filter(|b| b[2] > 0.0 || b[3] > 0.0)
        .map(|b| Rect {
            x: b[0],
            y: b[1],
            width: b[2],
            height: b[3],
        })
        .unwrap_or(rect);
    if let Some((role, label)) = role_label(node) {
        let clickable = matches!(
            role,
            "button"
                | "checkbox"
                | "switch"
                | "slider"
                | "select"
                | "stepper"
                | "colorpicker"
                | "datepicker"
                | "pagination"
                | "accordion"
                | "listitem"
                | "commandpalette"
                | "fontpicker"
                | "gradientpicker"
                | "curveeditor"
                | "timeline"
                | "gesture"
                | "textfield"
                | "textarea"
        );
        let typable = matches!(role, "textfield" | "textarea");
        let physical = |value: f32| -> f64 {
            let scaled = f64::from(value) * f64::from(scale);
            if scaled.is_finite() { scaled } else { 0.0 }
        };
        out.push(json!({
            "label": label,
            "role": role,
            "bounds": [
                physical(resolved.x),
                physical(resolved.y),
                physical(resolved.width),
                physical(resolved.height),
            ],
            "current_value": current_value(&node.kind),
            "binding": binding_for_label(source, &label),
            "clickable": clickable,
            "typable": typable,
            "action": action_id(&node.kind),
        }));
    }
    for child in &node.children {
        walk_targets(child, scale, rect, source, bounds_lookup, out);
    }
}

pub(crate) fn collect_targets(tree: &ViewTree, scale: f32, source: &str) -> Vec<Value> {
    collect_targets_with_bounds(tree, scale, source, |_| None)
}

pub(crate) fn collect_targets_with_bounds(
    tree: &ViewTree,
    scale: f32,
    source: &str,
    mut bounds_lookup: impl FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
) -> Vec<Value> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let mut targets = Vec::new();
    walk_targets(
        &tree.root,
        scale,
        Rect::ZERO,
        source,
        &mut bounds_lookup,
        &mut targets,
    );
    targets
}

/// Convert a language `Value` to JSON. Mirrors the host wire encoding.
fn lang_value_to_json(value: &ame_ui::lang::Value) -> Value {
    use ame_ui::lang::Value as V;
    match value {
        V::Int(number) => json!(number),
        V::Float(number) => {
            if number.is_finite() {
                json!(number)
            } else {
                Value::Null
            }
        }
        V::Bool(flag) => json!(flag),
        V::String(text) => json!(text),
        V::Optional(Some(inner)) => lang_value_to_json(inner),
        V::Optional(None) => Value::Null,
        V::List(items) => Value::Array(items.iter().map(lang_value_to_json).collect()),
        V::Record(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, item)| (name.clone(), lang_value_to_json(item)))
                .collect(),
        ),
    }
}

fn scale_from_args(rest: &[String]) -> f32 {
    parse_option(rest, "--scale")
        .and_then(|value| value.parse::<f32>().ok())
        .unwrap_or(1.0)
}

/// Intercepts `amec measure FILE.ame --list-targets` before the full harness.
pub(crate) fn list_targets_command(rest: &[String]) -> Result<(), String> {
    let path = rest
        .iter()
        .find(|item| item.ends_with(".ame"))
        .ok_or_else(|| "measure --list-targets requires a .ame file".to_owned())?;
    let source = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let scale = scale_from_args(rest);
    let runtime = crate::compile_headless(path)?;
    let window_title = runtime.rendered_window_title();
    let viewport = ame_ui::app::Viewport {
        width: (runtime.window.width as u32).max(1),
        height: (runtime.window.height as u32).max(1),
    };
    let bindings: serde_json::Map<String, Value> = runtime
        .states()
        .iter()
        .map(|(name, value)| (name.clone(), lang_value_to_json(value)))
        .collect();
    let harness = ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, scale)
        .map_err(|error| error.to_string())?;
    let targets = collect_targets_with_bounds(harness.tree(), scale, &source, |id| {
        harness.layout_bounds(id)
    });
    print_json(&json!({
        "status": "ok",
        "source": path,
        "window_title": window_title,
        "targets": targets,
        "bindings": bindings,
    }));
    Ok(())
}

// ---------------------------------------------------------------------------
// (4) `amec check --dry-run --scenario F.json`
// ---------------------------------------------------------------------------
