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
                rect.x += *left as f32;
            }
            if let Some(top) = top {
                rect.y += *top as f32;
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
        Some(AccessibilityRole::RadioGroup) => "radio_group",
        Some(AccessibilityRole::RadioButton) => "radio_button",
        Some(AccessibilityRole::TextField) => "textfield",
        Some(AccessibilityRole::TextArea) => "textarea",
        Some(AccessibilityRole::Slider) => "slider",
        Some(AccessibilityRole::Select) => "select",
        Some(AccessibilityRole::Heading) => "heading",
        Some(AccessibilityRole::Image) => "image",
        Some(AccessibilityRole::Status) => "status",
        Some(AccessibilityRole::Table) => "table",
        Some(AccessibilityRole::Row) => "row",
        Some(AccessibilityRole::Cell) => "cell",
        Some(AccessibilityRole::ColumnHeader) => "column_header",
        Some(AccessibilityRole::Tree) => "tree",
        Some(AccessibilityRole::TreeItem) => "tree_item",
        Some(AccessibilityRole::Dialog) => "dialog",
        Some(AccessibilityRole::AlertDialog) => "alert_dialog",
        Some(AccessibilityRole::Alert) => "alert",
        Some(AccessibilityRole::TabList) => "tab_list",
        Some(AccessibilityRole::Tab) => "tab",
        Some(AccessibilityRole::TabPanel) => "tab_panel",
        Some(AccessibilityRole::Menu) => "menu",
        Some(AccessibilityRole::MenuItem) => "menu_item",
        Some(AccessibilityRole::Tooltip) => "tooltip",
        Some(AccessibilityRole::Link) => "link",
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
        ViewKind::CommandPalette { placeholder, .. } => placeholder.clone().unwrap_or_default(),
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

fn placeholder_text(kind: &ViewKind) -> Option<&str> {
    match kind {
        ViewKind::TextField { placeholder, .. } | ViewKind::TextArea { placeholder, .. } => {
            Some(placeholder.as_str())
        }
        ViewKind::CommandPalette { placeholder, .. } => placeholder.as_deref(),
        _ => None,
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
        ViewKind::DragSource { action_id, .. }
        | ViewKind::DropTarget { action_id, .. }
        | ViewKind::SelectionItem { action_id, .. } => {
            (!action_id.is_empty()).then(|| action_id.clone())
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

#[path = "targets_bindings.rs"]
mod targets_bindings;
use targets_bindings as bindings;
use bindings::{SourceBindingCall, parse_source_binding_calls, resolve_node_binding};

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

struct WalkTargetsCtx<'a> {
    scale: f32,
    has_layout_bounds: bool,
    calls: &'a [SourceBindingCall],
    used: &'a mut [bool],
    bounds_lookup: &'a mut dyn FnMut(ame_ui::view::ViewId) -> Option<[f32; 4]>,
    focusable_lookup: &'a mut dyn FnMut(ame_ui::view::ViewId) -> Option<bool>,
    out: &'a mut Vec<(ame_ui::view::ViewId, Value)>,
}

fn walk_targets(
    ctx: &mut WalkTargetsCtx<'_>,
    node: &ViewNode,
    inherited: Rect,
    inherited_opacity_zero: bool,
) {
    let rect = intrinsic_size(node, layout_geometry(node, inherited));
    let opacity_zero = inherited_opacity_zero
        || matches!(&node.kind, ViewKind::Opacity { opacity, .. } if *opacity <= 0.0);
    let layout_rect = (ctx.bounds_lookup)(node.id);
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
        let clickable = if role == "listitem" {
            matches!(
                &node.kind,
                ViewKind::SelectionItem { action_id, .. } if !action_id.is_empty()
            )
        } else {
            matches!(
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
                    | "commandpalette"
                    | "fontpicker"
                    | "gradientpicker"
                    | "curveeditor"
                    | "timeline"
                    | "gesture"
                    | "textfield"
                    | "textarea"
            )
        };
        let typable = matches!(role, "textfield" | "textarea" | "commandpalette");
        let enabled = node_enabled(&node.kind);
        let visible = !opacity_zero
            && if ctx.has_layout_bounds {
                layout_rect.is_some_and(|b| b[2] > 0.0 && b[3] > 0.0)
            } else {
                resolved.width > 0.0 && resolved.height > 0.0
            };
        let focusable = (ctx.focusable_lookup)(node.id)
            .unwrap_or_else(|| enabled && visible && default_focusable_role(role));
        let physical = |value: f32| -> f64 {
            let scaled = f64::from(value) * f64::from(ctx.scale);
            if scaled.is_finite() { scaled } else { 0.0 }
        };
        let binding = resolve_node_binding(node, &label, ctx.calls, ctx.used);
        ctx.out.push((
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
                "placeholder": placeholder_text(&node.kind),
                "enabled": enabled,
                "visible": visible,
                "focusable": focusable,
                "action": action_id(&node.kind),
            }),
        ));
        if let ViewKind::CommandPalette {
            commands,
            placeholder,
            ..
        } = &node.kind
        {
            let palette_id = format_node_identity(&node.identity);
            let act = action_id(&node.kind);
            let (query_label, query_rect, rows) = ame_ui::widgets::palette_visible_layout(
                commands,
                placeholder.as_deref(),
                [resolved.x, resolved.y, resolved.width, resolved.height],
                "",
                0,
                &[],
            );
            ctx.out.push((
                node.id,
                json!({
                    "id": format!("{palette_id}/query"),
                    "label": query_label,
                    "role": "textfield",
                    "bounds": [
                        physical(query_rect[0]),
                        physical(query_rect[1]),
                        physical(query_rect[2]),
                        physical(query_rect[3]),
                    ],
                    "current_value": "",
                    "binding": Value::Null,
                    "clickable": visible,
                    "typable": visible,
                    "placeholder": placeholder.as_deref(),
                    "enabled": true,
                    "visible": visible,
                    "focusable": visible,
                    "action": act,
                }),
            ));
            for (entry, row_rect) in rows {
                let row_enabled = !entry.disabled;
                ctx.out.push((
                    node.id,
                    json!({
                        "id": format!("{palette_id}/cmd/{}", entry.id),
                        "label": entry.label,
                        "role": "listitem",
                        "bounds": [
                            physical(row_rect[0]),
                            physical(row_rect[1]),
                            physical(row_rect[2]),
                            physical(row_rect[3]),
                        ],
                        "current_value": Value::Null,
                        "binding": Value::Null,
                        "clickable": row_enabled && visible,
                        "typable": false,
                        "enabled": row_enabled,
                        "visible": visible,
                        "focusable": row_enabled && visible,
                        "action": act,
                    }),
                ));
            }
        }
    }
    for child in &node.children {
        walk_targets(ctx, child, rect, opacity_zero);
    }
}

pub(crate) fn collect_targets(tree: &ViewTree, scale: f32, source: &str) -> Vec<Value> {
    collect_targets_with_state(tree, scale, source, false, |_| None, |_| None)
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
    let mut ctx = WalkTargetsCtx {
        scale,
        has_layout_bounds,
        calls: &calls,
        used: &mut used,
        bounds_lookup: &mut bounds_lookup,
        focusable_lookup: &mut focusable_lookup,
        out: &mut targets,
    };
    walk_targets(&mut ctx, &tree.root, Rect::ZERO, false);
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
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
) -> Value {
    // Use viewport-absolute logical coordinates from measurement_report so
    // returned bounds match coordinate clicks rather than parent-local layout.
    let viewport_bounds: std::collections::HashMap<ame_ui::view::ViewId, [f32; 4]> = harness
        .measurement_report()
        .ok()
        .map(|report| {
            report
                .nodes
                .into_iter()
                .filter_map(|node| node.geometry.map(|g| (node.id, g.bounds)))
                .collect()
        })
        .unwrap_or_default();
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
        |id| {
            viewport_bounds
                .get(&id)
                .copied()
                .or_else(|| harness.layout_bounds(id))
        },
        |id| Some(harness.is_focusable(id)),
    );
    json!({
        "status": "ok",
        "source": path,
        "window_title": window_title,
        "bounds_space": "viewport",
        "targets": targets,
        "bindings": bindings,
    })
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

    #[test]
    fn collect_targets_exposes_command_palette_query_and_rows() {
        use ame_ui::view::{CommandEntry, CommandPaletteView};

        for (placeholder, label_a, label_b) in [
            ("コマンドを検索…", "ブラーを追加", "書き出し"),
            ("Search commands…", "Add Blur", "Export"),
        ] {
            let tree = View::CommandPalette(
                CommandPaletteView::new([
                    CommandEntry::new("fx.blur", label_a)
                        .with_category("FX")
                        .with_hint("Ctrl+E"),
                    CommandEntry::new("file.export", label_b).with_disabled(true),
                ])
                .action_id("run_cmd")
                .placeholder(placeholder),
            )
            .build()
            .expect("tree builds")
            .tree;
            let targets = collect_targets_with_state(
                &tree,
                1.0,
                "",
                true,
                |_| Some([140.0, 98.0, 360.0, 312.0]),
                |_| None,
            );
            let palette = targets
                .iter()
                .find(|t| t["role"] == "commandpalette")
                .expect("palette target");
            assert_eq!(palette["label"], placeholder);
            assert_eq!(palette["typable"], true);

            let query = targets
                .iter()
                .find(|t| t["role"] == "textfield" && t["label"] == placeholder)
                .expect("query target");
            assert_eq!(query["typable"], true);
            assert_eq!(query["clickable"], true);

            let rows: Vec<_> = targets.iter().filter(|t| t["role"] == "listitem").collect();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0]["label"], label_a);
            assert_eq!(rows[0]["enabled"], true);
            assert_eq!(rows[0]["clickable"], true);
            assert_eq!(rows[1]["label"], label_b);
            assert_eq!(rows[1]["enabled"], false);
            assert_eq!(rows[1]["clickable"], false);
        }
    }
}
