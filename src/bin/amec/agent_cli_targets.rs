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

const BOUND_WIDGETS: &[&str] = &[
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

#[derive(Debug, Clone)]
struct SourceBindingCall {
    widget: &'static str,
    binding: Option<String>,
    label: Option<String>,
    action: Option<String>,
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_binding_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        && s.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

fn unquote_string_literal(arg: &str) -> Option<String> {
    let trimmed = arg.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        Some(trimmed[1..trimmed.len() - 1].to_owned())
    } else {
        None
    }
}

fn split_top_level_args(args: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = args.as_bytes();
    let mut i = 0usize;
    let mut start = 0usize;
    let mut paren = 0usize;
    let mut bracket = 0usize;
    let mut brace = 0usize;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b'{' => brace += 1,
            b'}' => brace = brace.saturating_sub(1),
            b',' if paren == 0 && bracket == 0 && brace == 0 => {
                out.push(args[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    let tail = args[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

fn find_matching_paren(source: &str, open_idx: usize) -> Option<usize> {
    let bytes = source.as_bytes();
    let mut i = open_idx + 1;
    let mut depth = 1usize;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn parse_source_binding_calls(source: &str) -> Vec<SourceBindingCall> {
    let mut calls = Vec::new();
    let bytes = source.as_bytes();
    let mut i = 0usize;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        let prev_is_ident = i > 0 && is_ident_char(bytes[i - 1]);
        if !prev_is_ident
            && let Some(&widget) = BOUND_WIDGETS.iter().find(|w| source[i..].starts_with(**w))
        {
            let after_name = i + widget.len();
            let mut j = after_name;
            while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                j += 1;
            }
            if bytes.get(j) == Some(&b'(')
                && let Some(close_idx) = find_matching_paren(source, j)
            {
                let args_str = &source[j + 1..close_idx];
                let args = split_top_level_args(args_str);
                let mut binding = None;
                let mut label = None;
                let mut action = None;
                let first = args.first().copied().unwrap_or("");
                if is_binding_ident(first) {
                    binding = Some(first.to_owned());
                } else {
                    if let Some(s) = unquote_string_literal(first) {
                        label = Some(s);
                    }
                    if let Some(second) = args.get(1).copied()
                        && is_binding_ident(second)
                    {
                        binding = Some(second.to_owned());
                    }
                }
                for arg in &args {
                    if let Some((k, v)) = arg.split_once(':') {
                        let key = k.trim();
                        let val = v.trim();
                        if matches!(key, "action" | "change" | "submit") && is_binding_ident(val) {
                            action.get_or_insert_with(|| val.to_owned());
                        } else if matches!(key, "label" | "placeholder")
                            && label.is_none()
                            && let Some(s) = unquote_string_literal(val)
                        {
                            label = Some(s);
                        }
                    } else if label.is_none()
                        && let Some(s) = unquote_string_literal(arg)
                    {
                        label = Some(s);
                    }
                }
                calls.push(SourceBindingCall {
                    widget,
                    binding,
                    label,
                    action,
                });
                i = j + 1;
                continue;
            }
        }
        i += 1;
    }
    calls
}

fn widget_family_for_kind(kind: &ViewKind) -> &'static [&'static str] {
    match kind {
        ViewKind::TextField { .. } => &["TextField", "DragValue", "UnitPicker"],
        ViewKind::TextArea { .. } => &["TextArea"],
        ViewKind::Slider { .. } => &["Slider", "ValueSlider"],
        ViewKind::Stepper { .. } => &["Stepper"],
        ViewKind::Select { .. } => &["Select"],
        ViewKind::ColorPicker { .. } => &["ColorPicker"],
        ViewKind::DatePicker { .. } => &["DatePicker"],
        ViewKind::Checkbox { .. } => &["Checkbox"],
        ViewKind::Switch { .. } => &["Switch"],
        _ => &[],
    }
}

fn resolve_node_binding(
    node: &ViewNode,
    label: &str,
    calls: &[SourceBindingCall],
    used: &mut [bool],
) -> Option<String> {
    let family = widget_family_for_kind(&node.kind);
    if family.is_empty() {
        return None;
    }
    let node_action = action_id(&node.kind);
    let candidate_idx = if let Some(aid) = node_action.as_deref() {
        calls
            .iter()
            .enumerate()
            .find(|(idx, call)| {
                !used[*idx]
                    && family.contains(&call.widget)
                    && call.action.as_deref() == Some(aid)
                    && (label.is_empty() || call.label.as_deref() == Some(label))
            })
            .or_else(|| {
                calls.iter().enumerate().find(|(idx, call)| {
                    !used[*idx]
                        && family.contains(&call.widget)
                        && call.action.as_deref() == Some(aid)
                })
            })
            .map(|(idx, _)| idx)
    } else {
        None
    }
    .or_else(|| {
        if !label.is_empty() {
            calls
                .iter()
                .enumerate()
                .find(|(idx, call)| {
                    !used[*idx]
                        && family.contains(&call.widget)
                        && call.label.as_deref() == Some(label)
                })
                .map(|(idx, _)| idx)
        } else {
            None
        }
    })
    .or_else(|| {
        if label.is_empty() && node_action.is_none() {
            calls
                .iter()
                .enumerate()
                .find(|(idx, call)| !used[*idx] && family.contains(&call.widget))
                .map(|(idx, _)| idx)
        } else {
            None
        }
    });

    if let Some(idx) = candidate_idx {
        used[idx] = true;
        calls[idx].binding.clone()
    } else {
        None
    }
}

fn node_enabled(kind: &ViewKind) -> bool {
    match kind {
        ViewKind::Button { disabled, .. }
        | ViewKind::Checkbox { disabled, .. }
        | ViewKind::Switch { disabled, .. }
        | ViewKind::TextField { disabled, .. }
        | ViewKind::Slider { disabled, .. }
        | ViewKind::Stepper { disabled, .. }
        | ViewKind::Knob { disabled, .. }
        | ViewKind::Timeline { disabled, .. }
        | ViewKind::Select { disabled, .. } => !*disabled,
        _ => true,
    }
}

fn default_focusable_role(role: &str) -> bool {
    matches!(
        role,
        "button"
            | "checkbox"
            | "switch"
            | "textfield"
            | "textarea"
            | "slider"
            | "stepper"
            | "select"
            | "colorpicker"
            | "datepicker"
            | "fontpicker"
            | "gradientpicker"
            | "curveeditor"
            | "timeline"
            | "accordion"
            | "pagination"
            | "commandpalette"
    )
}

pub(crate) fn format_node_identity(identity: &ame_ui::view::NodePath) -> String {
    if identity.segments.is_empty() {
        return "root".to_owned();
    }
    identity
        .segments
        .iter()
        .map(|segment| match segment {
            ame_ui::view::NodePathSegment::Slot(slot) => slot.to_string(),
            ame_ui::view::NodePathSegment::Key(ame_ui::view::StableKey::String(s)) => {
                format!("key:{s}")
            }
            ame_ui::view::NodePathSegment::Key(ame_ui::view::StableKey::Integer(i)) => {
                format!("key:{i}")
            }
            ame_ui::view::NodePathSegment::Key(ame_ui::view::StableKey::Unsigned(u)) => {
                format!("key:{u}")
            }
            ame_ui::view::NodePathSegment::Branch(ame_ui::view::ConditionalBranch::Then) => {
                "then".to_owned()
            }
            ame_ui::view::NodePathSegment::Branch(ame_ui::view::ConditionalBranch::Else) => {
                "else".to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

#[allow(clippy::too_many_arguments)]
fn walk_targets(
    node: &ViewNode,
    scale: f32,
    inherited: Rect,
    inherited_opacity_zero: bool,
    has_layout_bounds: bool,
    calls: &[SourceBindingCall],
    used: &mut [bool],
    bounds_lookup: &mut dyn FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
    focusable_lookup: &mut dyn FnMut(ame_ui::view::ViewId) -> Option<bool>,
    out: &mut Vec<(ame_ui::view::ViewId, Value)>,
) {
    let rect = intrinsic_size(node, layout_geometry(node, inherited));
    let opacity_zero = inherited_opacity_zero
        || matches!(&node.kind, ViewKind::Opacity { opacity, .. } if *opacity <= 0.0);
    let layout_rect = bounds_lookup(node.id);
    let resolved = layout_rect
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
        let enabled = node_enabled(&node.kind);
        let visible = !opacity_zero
            && if has_layout_bounds {
                layout_rect.is_some_and(|b| b[2] > 0.0 && b[3] > 0.0)
            } else {
                resolved.width > 0.0 && resolved.height > 0.0
            };
        let focusable = focusable_lookup(node.id)
            .unwrap_or_else(|| enabled && visible && default_focusable_role(role));
        let physical = |value: f32| -> f64 {
            let scaled = f64::from(value) * f64::from(scale);
            if scaled.is_finite() { scaled } else { 0.0 }
        };
        let binding = resolve_node_binding(node, &label, calls, used);
        out.push((
            node.id,
            json!({
                "id": format_node_identity(&node.identity),
                "label": label,
                "role": role,
                "bounds": [
                    physical(resolved.x),
                    physical(resolved.y),
                    physical(resolved.width),
                    physical(resolved.height),
                ],
                "current_value": current_value(&node.kind),
                "binding": binding,
                "clickable": clickable,
                "typable": typable,
                "enabled": enabled,
                "visible": visible,
                "focusable": focusable,
                "action": action_id(&node.kind),
            }),
        ));
    }
    for child in &node.children {
        walk_targets(
            child,
            scale,
            rect,
            opacity_zero,
            has_layout_bounds,
            calls,
            used,
            bounds_lookup,
            focusable_lookup,
            out,
        );
    }
}

#[allow(dead_code)]
pub(crate) fn collect_targets(tree: &ViewTree, scale: f32, source: &str) -> Vec<Value> {
    collect_targets_with_state(tree, scale, source, false, |_| None, |_| None)
}

#[allow(dead_code)]
pub(crate) fn collect_targets_with_bounds(
    tree: &ViewTree,
    scale: f32,
    source: &str,
    bounds_lookup: impl FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
) -> Vec<Value> {
    collect_targets_with_state(tree, scale, source, true, bounds_lookup, |_| None)
}

pub(crate) fn collect_targets_with_view_ids(
    tree: &ViewTree,
    scale: f32,
    source: &str,
    has_layout_bounds: bool,
    mut bounds_lookup: impl FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
    mut focusable_lookup: impl FnMut(ame_ui::view::ViewId) -> Option<bool>,
) -> Vec<(ame_ui::view::ViewId, Value)> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let calls = parse_source_binding_calls(source);
    let mut used = vec![false; calls.len()];
    let mut targets = Vec::new();
    walk_targets(
        &tree.root,
        scale,
        Rect::ZERO,
        false,
        has_layout_bounds,
        &calls,
        &mut used,
        &mut bounds_lookup,
        &mut focusable_lookup,
        &mut targets,
    );
    targets
}

pub(crate) fn collect_targets_with_state(
    tree: &ViewTree,
    scale: f32,
    source: &str,
    has_layout_bounds: bool,
    bounds_lookup: impl FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
    focusable_lookup: impl FnMut(ame_ui::view::ViewId) -> Option<bool>,
) -> Vec<Value> {
    collect_targets_with_view_ids(
        tree,
        scale,
        source,
        has_layout_bounds,
        bounds_lookup,
        focusable_lookup,
    )
    .into_iter()
    .map(|(_, value)| value)
    .collect()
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

pub(crate) fn build_list_targets_payload(
    path: &str,
    source: &str,
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
) -> Value {
    let scale = harness.scale_factor();
    let window_title = harness.app().rendered_window_title();
    let bindings: serde_json::Map<String, Value> = harness
        .app()
        .states()
        .iter()
        .map(|(name, value)| (name.clone(), lang_value_to_json(value)))
        .collect();
    let targets = collect_targets_with_state(
        harness.tree(),
        scale,
        source,
        true,
        |id| harness.layout_bounds(id),
        |id| Some(harness.is_focusable(id)),
    );
    json!({
        "status": "ok",
        "source": path,
        "window_title": window_title,
        "targets": targets,
        "bindings": bindings,
    })
}

#[allow(dead_code)]
pub(crate) fn emit_list_targets(
    path: &str,
    source: &str,
    harness: &ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
) {
    print_json(&build_list_targets_payload(path, source, harness));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::{SliderView, TextFieldView, View};

    #[test]
    fn collect_targets_distinguishes_multiple_sliders_and_multiline_declarations() {
        let source = r#"
app EditorProbe {
  bind x: Float = 0.2
  bind y: Float = 0.8
  view {
    VStack(spacing: 8) {
      Slider(x, min: 0.0, max: 1.0, action: x_changed)
      Slider(
        y,
        min: 0.0,
        max: 1.0,
        action: y_changed
      )
    }
  }
}
"#;
        let tree = View::VStack(vec![
            View::Slider(SliderView::new(0.2, 0.0, 1.0).action_id("x_changed")),
            View::Slider(SliderView::new(0.8, 0.0, 1.0).action_id("y_changed")),
            View::Slider(SliderView::new(0.5, 0.0, 1.0)),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let targets = collect_targets(&tree, 1.0, source);
        assert_eq!(targets.len(), 3);
        assert_eq!(targets[0]["binding"], "x");
        assert_eq!(targets[1]["binding"], "y");
        assert_eq!(targets[2]["binding"], Value::Null);
    }

    #[test]
    fn collect_targets_distinguishes_duplicate_labels_by_occurrence() {
        let source = r#"
VStack {
  TextField(first_name, "Name")
  TextField(last_name, "Name")
}
"#;
        let tree = View::VStack(vec![
            View::TextField(TextFieldView::new("", "Name")),
            View::TextField(TextFieldView::new("", "Name")),
        ])
        .build()
        .expect("tree builds")
        .tree;
        let targets = collect_targets(&tree, 1.0, source);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0]["binding"], "first_name");
        assert_eq!(targets[1]["binding"], "last_name");
    }
}
