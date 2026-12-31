//! Pure, deterministic structured export of a [`ViewTree`]'s accessible nodes
//! (REQ-468).
//!
//! The exporter walks the tree in document (preorder) order and emits one JSON
//! object per interactive or accessibility-annotated node:
//!
//! ```text
//! { "role": "button", "label": "Export",
//!   "enabled": true, "bounds": [x, y, width, height] }
//! ```
//!
//! Bounds are logical rectangles from the declared tree (or, with
//! [`semantic_tree_with_bounds`], a caller-supplied layout snapshot) converted
//! to physical pixels by the given scale factor. The module has no runtime,
//! I/O, or global-state dependency: the same tree and scale always produce the
//! same JSON. CLI / host `semantic_tree()` wiring is intentionally out of scope
//! for this slice.

use serde_json::{Value, json};
use unicode_segmentation::UnicodeSegmentation;

use crate::view::{AccessibilityRole, ViewId, ViewKind, ViewNode, ViewTree};

/// A logical-pixel rectangle `[x, y, width, height]` carried down the tree.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Geometry {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Geometry {
    const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };
}

/// Sanitize the scale factor: anything non-finite or non-positive degrades to
/// identity rather than poisoning every exported rectangle.
fn sanitized_scale(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

fn physical(value: f32, scale: f32) -> f64 {
    let scaled = f64::from(value) * f64::from(scale);
    if scaled.is_finite() { scaled } else { 0.0 }
}

/// Apply the layout wrappers that carry declared geometry to their children.
fn layout_geometry(node: &ViewNode, inherited: Geometry) -> Geometry {
    let mut geometry = inherited;
    match &node.kind {
        ViewKind::Frame { width, height, .. } => {
            if let Some(width) = width {
                geometry.width = *width as f32;
            }
            if let Some(height) = height {
                geometry.height = *height as f32;
            }
        }
        ViewKind::Offset { x, y } => {
            geometry.x += *x as f32;
            geometry.y += *y as f32;
        }
        ViewKind::Positioned {
            top,
            right,
            bottom,
            left,
        } => {
            if let Some(left) = left {
                geometry.x += *left as f32;
            }
            if let Some(top) = top {
                geometry.y += *top as f32;
            }
            if let (Some(left), Some(right)) = (left, right)
                && *right >= *left
            {
                geometry.width = (*right - *left) as f32;
            }
            if let (Some(top), Some(bottom)) = (top, bottom)
                && *bottom >= *top
            {
                geometry.height = (*bottom - *top) as f32;
            }
        }
        ViewKind::Padding { insets } => {
            geometry.x += insets.left as f32;
            geometry.y += insets.top as f32;
            geometry.width = (geometry.width - (insets.left + insets.right) as f32).max(0.0);
            geometry.height = (geometry.height - (insets.top + insets.bottom) as f32).max(0.0);
        }
        _ => {}
    }
    geometry
}

/// Fill in missing width/height from kinds that declare an intrinsic size.
fn intrinsic_size(node: &ViewNode, mut geometry: Geometry) -> Geometry {
    match &node.kind {
        ViewKind::Skeleton { width, height, .. }
        | ViewKind::Image { width, height, .. }
        | ViewKind::AssetImage { width, height, .. }
        | ViewKind::Svg { width, height, .. } => {
            if geometry.width == 0.0 {
                geometry.width = *width as f32;
            }
            if geometry.height == 0.0 {
                geometry.height = *height as f32;
            }
        }
        ViewKind::ScrollView { height, .. }
        | ViewKind::VirtualList { height, .. }
        | ViewKind::Timeline { height, .. }
        | ViewKind::TextArea { height, .. } => {
            if geometry.height == 0.0 {
                geometry.height = *height as f32;
            }
        }
        ViewKind::HorizontalScrollView { width, .. }
        | ViewKind::HorizontalVirtualList { width, .. } => {
            if geometry.width == 0.0 {
                geometry.width = *width as f32;
            }
        }
        ViewKind::TextSized { size, .. } | ViewKind::TextWeighted { size, .. }
            if geometry.height == 0.0 =>
        {
            geometry.height = *size as f32;
        }
        _ => {}
    }
    geometry
}

fn declared_role(role: AccessibilityRole) -> &'static str {
    match role {
        AccessibilityRole::Group => "group",
        AccessibilityRole::Heading => "heading",
        AccessibilityRole::Button => "button",
        AccessibilityRole::Checkbox => "checkbox",
        AccessibilityRole::RadioGroup => "radio_group",
        AccessibilityRole::RadioButton => "radio_button",
        AccessibilityRole::TextField => "textfield",
        AccessibilityRole::TextArea => "textarea",
        AccessibilityRole::Slider => "slider",
        AccessibilityRole::Select => "select",
        AccessibilityRole::Image => "image",
        AccessibilityRole::Status => "status",
        AccessibilityRole::Table => "table",
        AccessibilityRole::Row => "row",
        AccessibilityRole::Cell => "cell",
        AccessibilityRole::ColumnHeader => "column_header",
        AccessibilityRole::Tree => "tree",
        AccessibilityRole::TreeItem => "tree_item",
        AccessibilityRole::Dialog => "dialog",
        AccessibilityRole::AlertDialog => "alert_dialog",
        AccessibilityRole::Alert => "alert",
        AccessibilityRole::TabList => "tab_list",
        AccessibilityRole::Tab => "tab",
        AccessibilityRole::TabPanel => "tab_panel",
        AccessibilityRole::Menu => "menu",
        AccessibilityRole::MenuItem => "menu_item",
        AccessibilityRole::Tooltip => "tooltip",
        AccessibilityRole::Link => "link",
    }
}

/// Role inferred from a node's widget kind. `None` means the node is a pure
/// layout container with no semantic meaning of its own.
fn inferred_role(kind: &ViewKind) -> Option<&'static str> {
    Some(match kind {
        ViewKind::Text(_)
        | ViewKind::SelectableText(_)
        | ViewKind::Title(_)
        | ViewKind::Caption(_)
        | ViewKind::TextSized { .. }
        | ViewKind::TextWeighted { .. }
        | ViewKind::Markdown { .. } => "text",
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
        ViewKind::Skeleton { .. } => "skeleton",
        ViewKind::Image { .. } | ViewKind::AssetImage { .. } | ViewKind::Svg { .. } => "image",
        ViewKind::SelectionItem { .. } => "listitem",
        ViewKind::DragSource { .. } => "dragsource",
        ViewKind::DropTarget { .. } => "droptarget",
        ViewKind::GestureSurface { .. } => "gesture",
        ViewKind::Canvas { .. } => "canvas",
        ViewKind::Ledger { .. } | ViewKind::DeckSwitcher { .. } => "group",
        // Paint effects are decorative single-child wrappers, but exposing
        // them as groups makes the effect (and its target) observable in the
        // accessible export instead of silently disappearing from it.
        ViewKind::PaintEffect { .. } => "group",
        // Animated/decorative media wrappers are groups so their declared
        // content stays observable in the accessible export.
        ViewKind::Lottie { .. } => "group",
        ViewKind::LevelMeter { .. } => "meter",
        _ => return None,
    })
}

fn inferred_label(kind: &ViewKind) -> String {
    match kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text)
        | ViewKind::TextSized { text, .. }
        | ViewKind::TextWeighted { text, .. } => text.clone(),
        ViewKind::Markdown { spans } => spans
            .iter()
            .map(|span| span.text.as_str())
            .collect::<Vec<_>>()
            .join(""),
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
        ViewKind::SelectionItem { key, .. } => key.clone(),
        ViewKind::Badge { text, .. } => text.clone(),
        ViewKind::Accordion { header, .. } => header.clone(),
        ViewKind::Ledger { title, .. } => title.clone(),
        ViewKind::DeckSwitcher { .. } => "Deck switcher".to_owned(),
        ViewKind::PaintEffect { spec } => match spec {
            crate::view::PaintEffectSpec::LiquidGlass { .. } => "Liquid glass".to_owned(),
            crate::view::PaintEffectSpec::PathMorph { .. } => "Path morph".to_owned(),
            crate::view::PaintEffectSpec::Sdf { .. }
            | crate::view::PaintEffectSpec::SdfGlass { .. } => "SDF effect".to_owned(),
            crate::view::PaintEffectSpec::Shader { .. } => "WGSL shader".to_owned(),
            crate::view::PaintEffectSpec::Shape { .. } => "Shape effects".to_owned(),
            crate::view::PaintEffectSpec::BorderBeam { .. } => "Border beam".to_owned(),
            crate::view::PaintEffectSpec::Aurora { .. } => "Aurora mesh".to_owned(),
        },
        ViewKind::Lottie { .. } => "Lottie animation".to_owned(),
        ViewKind::LevelMeter { spec } => {
            format!("Level meter ({} channels)", spec.channels)
        }
        _ => String::new(),
    }
}

fn is_enabled(kind: &ViewKind) -> bool {
    match kind {
        ViewKind::Button { disabled, .. }
        | ViewKind::Checkbox { disabled, .. }
        | ViewKind::Switch { disabled, .. }
        | ViewKind::Slider { disabled, .. }
        | ViewKind::Stepper { disabled, .. }
        | ViewKind::Select { disabled, .. }
        | ViewKind::Timeline { disabled, .. } => !disabled,
        ViewKind::TextField {
            disabled,
            read_only,
            ..
        } => !disabled && !read_only,
        ViewKind::TextArea { read_only, .. } => !read_only,
        _ => true,
    }
}

fn collect_descendant_text(node: &ViewNode) -> String {
    let mut parts = Vec::new();
    fn visit(node: &ViewNode, parts: &mut Vec<String>) {
        let label = inferred_label(&node.kind);
        if !label.trim().is_empty() {
            parts.push(label);
            return;
        }
        for child in &node.children {
            visit(child, parts);
        }
    }
    for child in &node.children {
        visit(child, &mut parts);
    }
    parts.join(" ")
}

fn describe(node: &ViewNode, geometry: Geometry, scale: f32) -> Option<Value> {
    let explicit_role = node
        .accessibility
        .as_ref()
        .and_then(|properties| properties.role);
    let role = explicit_role.map_or_else(
        || inferred_role(&node.kind),
        |role| Some(declared_role(role)),
    )?;

    let explicit_name = node
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.as_deref())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let mut label = explicit_name.unwrap_or_else(|| inferred_label(&node.kind));
    if label.trim().is_empty() {
        match &node.kind {
            ViewKind::Button {
                icon_name,
                action_id,
                ..
            } => {
                let descendant = collect_descendant_text(node);
                if !descendant.is_empty() {
                    label = descendant;
                } else if let Some(icon) = icon_name.as_deref().filter(|s| !s.trim().is_empty()) {
                    label = icon.to_owned();
                } else if let Some(action) = action_id.as_deref().filter(|s| !s.trim().is_empty()) {
                    label = action.to_owned();
                }
            }
            ViewKind::AccessibleHitArea { action_id } => {
                let descendant = collect_descendant_text(node);
                if !descendant.is_empty() {
                    label = descendant;
                } else if let Some(action) = action_id.as_deref().filter(|s| !s.trim().is_empty()) {
                    label = action.to_owned();
                }
            }
            _ => {}
        }
    }

    let properties = node.accessibility.as_ref();
    let mut entry = serde_json::Map::new();
    entry.insert("role".to_owned(), json!(role));
    entry.insert("label".to_owned(), json!(label));
    entry.insert("enabled".to_owned(), json!(is_enabled(&node.kind)));
    entry.insert(
        "bounds".to_owned(),
        json!([
            physical(geometry.x, scale),
            physical(geometry.y, scale),
            physical(geometry.width, scale),
            physical(geometry.height, scale),
        ]),
    );
    if let Some(description) = properties
        .and_then(|p| p.description.as_deref())
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        entry.insert("description".to_owned(), json!(description));
    }
    let live = match properties.and_then(|p| p.live) {
        Some(crate::view::AccessibilityLive::Off) => Some("off"),
        Some(crate::view::AccessibilityLive::Polite) => Some("polite"),
        Some(crate::view::AccessibilityLive::Assertive) => Some("assertive"),
        None if explicit_role == Some(AccessibilityRole::Status) => Some("polite"),
        None if explicit_role == Some(AccessibilityRole::Alert) => Some("assertive"),
        None => None,
    };
    if let Some(live) = live {
        entry.insert("live".to_owned(), json!(live));
    }
    if let Some(selected) = properties.and_then(|p| p.selected) {
        entry.insert("selected".to_owned(), json!(selected));
    }
    if let Some(expanded) = properties.and_then(|p| p.expanded) {
        entry.insert("expanded".to_owned(), json!(expanded));
    }
    if let Some(level) = properties.and_then(|p| p.level) {
        entry.insert("level".to_owned(), json!(level));
    }
    if let Some(row_index) = properties.and_then(|p| p.row_index) {
        entry.insert("row_index".to_owned(), json!(row_index));
    }
    if let Some(column_index) = properties.and_then(|p| p.column_index) {
        entry.insert("column_index".to_owned(), json!(column_index));
    }
    let mut row_count = properties.and_then(|p| p.row_count);
    let mut column_count = properties.and_then(|p| p.column_count);
    if role == "table"
        && (row_count.is_none() || column_count.is_none())
        && let Some((rows, cols)) = properties
            .and_then(|p| p.description.as_deref())
            .and_then(parse_table_counts)
    {
        row_count = row_count.or(Some(rows));
        column_count = column_count.or(Some(cols));
    }
    if let Some(row_count) = row_count {
        entry.insert("row_count".to_owned(), json!(row_count));
    }
    if let Some(column_count) = column_count {
        entry.insert("column_count".to_owned(), json!(column_count));
    }
    let actions = semantic_actions(node, role);
    entry.insert("actions".to_owned(), json!(actions));
    if let Some(properties) = properties
        && !properties.custom_actions.is_empty()
    {
        entry.insert(
            "custom_actions".to_owned(),
            json!(
                properties
                    .custom_actions
                    .iter()
                    .map(|action| json!({
                        "name": action.name,
                        "action_id": action.action_id,
                    }))
                    .collect::<Vec<_>>()
            ),
        );
    }
    Some(Value::Object(entry))
}

fn parse_table_counts(text: &str) -> Option<(u32, u32)> {
    let rest = text.strip_prefix("Table, ")?;
    let mut parts = rest.split(", ");
    let rows = parts.next()?.strip_suffix(" rows")?.parse::<u32>().ok()?;
    let cols = parts
        .next()?
        .strip_suffix(" columns")?
        .parse::<u32>()
        .ok()?;
    Some((rows, cols))
}

fn push_action(actions: &mut Vec<&'static str>, name: &'static str) {
    if !actions.contains(&name) {
        actions.push(name);
    }
}

fn semantic_actions(node: &ViewNode, role: &'static str) -> Vec<&'static str> {
    let mut actions = Vec::new();
    let properties = node.accessibility.as_ref();
    if let Some(level) = properties.and_then(|p| p.level)
        && level > 0
    {
        push_action(&mut actions, "focus");
    }
    match &node.kind {
        ViewKind::Button { disabled, .. }
        | ViewKind::Checkbox { disabled, .. }
        | ViewKind::Switch { disabled, .. }
        | ViewKind::Select { disabled, .. } => {
            if !disabled {
                push_action(&mut actions, "click");
                push_action(&mut actions, "focus");
            }
        }
        ViewKind::AccessibleHitArea { action_id } => {
            if action_id.is_some() {
                push_action(&mut actions, "click");
                push_action(&mut actions, "focus");
            }
        }
        ViewKind::TextField {
            disabled,
            read_only,
            ..
        } => {
            if !disabled {
                push_action(&mut actions, "focus");
                if !read_only {
                    push_action(&mut actions, "set_value");
                }
            }
        }
        ViewKind::TextArea { read_only, .. } => {
            push_action(&mut actions, "focus");
            if !read_only {
                push_action(&mut actions, "set_value");
            }
        }
        ViewKind::Slider { disabled, .. }
        | ViewKind::Stepper { disabled, .. }
        | ViewKind::Timeline { disabled, .. } => {
            if !disabled {
                push_action(&mut actions, "focus");
                push_action(&mut actions, "increment");
                push_action(&mut actions, "decrement");
            }
        }
        ViewKind::Pagination { .. }
        | ViewKind::GradientPicker { .. }
        | ViewKind::CurveEditor { .. }
        | ViewKind::FontPicker { .. }
        | ViewKind::ColorPicker {
            action_id: Some(_), ..
        } => {
            push_action(&mut actions, "focus");
            push_action(&mut actions, "increment");
            push_action(&mut actions, "decrement");
        }
        ViewKind::SelectionItem { .. } => {
            push_action(&mut actions, "click");
            push_action(&mut actions, "focus");
        }
        _ => {}
    }
    if role == "radio_button"
        && matches!(
            &node.kind,
            ViewKind::Button {
                disabled: false,
                ..
            }
        )
    {
        push_action(&mut actions, "click");
        push_action(&mut actions, "focus");
    }
    if properties.and_then(|p| p.expanded).is_some() {
        push_action(&mut actions, "expand");
        push_action(&mut actions, "collapse");
    }
    if properties.is_some_and(|p| !p.custom_actions.is_empty()) {
        push_action(&mut actions, "custom_action");
    }
    actions
}

fn walk(
    node: &ViewNode,
    scale: f32,
    bounds: &dyn Fn(ViewId) -> Option<[f32; 4]>,
    inherited: Geometry,
    output: &mut Vec<Value>,
) {
    let geometry = intrinsic_size(node, layout_geometry(node, inherited));
    let effective = bounds(node.id).map_or(geometry, |[x, y, width, height]| Geometry {
        x,
        y,
        width,
        height,
    });
    if let Some(entry) = describe(node, effective, scale) {
        output.push(entry);
    }
    for child in &node.children {
        walk(child, scale, bounds, geometry, output);
    }
}

/// Export the accessible/interactive nodes of `tree` as a deterministic JSON
/// array in tree order.
///
/// With no layout snapshot, rectangles come from declared geometry in the tree
/// (explicit frames, offsets, padding, and intrinsic widget sizes) converted to
/// physical pixels by `scale_factor`. Use [`semantic_tree_with_bounds`] to
/// supply measured logical rectangles from a renderer.
pub fn semantic_tree(tree: &ViewTree, scale_factor: f32) -> Value {
    semantic_tree_with_bounds(tree, scale_factor, &|_: ViewId| None)
}

/// Replace the values of masked password fields with bullets before a tree is
/// serialized for diagnostics (`amec tree`, log dumps). REQ-497: those output
/// boundaries must never carry a plaintext `TextField(..., secure: true)`
/// value, even though the live editor obviously keeps it to render the field.
///
/// The mask is grapheme-count based so combining marks and emoji reveal only
/// their count, matching the AccessKit mask in `widgets::mask_password_value`.
pub fn redact_sensitive_values(tree: &mut ViewTree) {
    fn visit(node: &mut ViewNode) {
        if let ViewKind::TextField {
            password: true,
            value,
            ..
        } = &mut node.kind
        {
            *value = "•".repeat(value.graphemes(true).count());
        }
        for child in &mut node.children {
            visit(child);
        }
    }
    visit(&mut tree.root);
}

/// Like [`semantic_tree`], but prefer measured logical rectangles returned by
/// `bounds` for each node; declared geometry is the fallback for nodes the
/// provider does not know about.
pub fn semantic_tree_with_bounds(
    tree: &ViewTree,
    scale_factor: f32,
    bounds: &dyn Fn(ViewId) -> Option<[f32; 4]>,
) -> Value {
    let scale = sanitized_scale(scale_factor);
    let mut output = Vec::new();
    walk(&tree.root, scale, bounds, Geometry::ZERO, &mut output);
    Value::Array(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{AccessibilityRole, ButtonView, View};

    /// REQ-497 pin: a `secure: true` field's live value is plaintext in the
    /// lowered tree, but the diagnostic export boundary (`amec tree`) and the
    /// semantic tree must never carry it. Removing `redact_sensitive_values`
    /// makes the first assertion below fail.
    #[test]
    fn secure_field_value_is_redacted_for_diagnostics() {
        const SOURCE: &str = r#"
app SecureMaskBase {
  window { title: "Secure" size: 400, 240 min_size: 240, 140 }
  bind pw: String = "TopSecret123"
  view {
    TextField(pw, "Password", secure: true)
  }
}
"#;
        let runtime = crate::lang::compile("secure_export.ame", SOURCE).expect("compiles");
        let mut tree = runtime.view_tree().expect("view tree builds");
        let before = serde_json::to_string(&tree).expect("serializes");
        assert!(
            before.contains("TopSecret123"),
            "the live editor keeps the plaintext value"
        );

        redact_sensitive_values(&mut tree);
        let after = serde_json::to_string(&tree).expect("serializes");
        assert!(
            !after.contains("TopSecret123"),
            "redacted tree must not leak the plaintext password"
        );
        assert!(
            after.contains("•••••••••••"),
            "password value must be replaced with one bullet per grapheme"
        );

        let semantic = semantic_tree(&tree, 1.0).to_string();
        assert!(
            !semantic.contains("TopSecret123"),
            "semantic tree must not leak the plaintext password"
        );
    }

    fn tree() -> ViewTree {
        View::VStack(vec![
            View::Button(ButtonView::new("Export")),
            View::Button(ButtonView::new("Disabled").disabled(true)),
            View::Text("note".to_owned()).frame(Some(30), Some(12)),
        ])
        .build()
        .expect("tree builds")
        .tree
    }

    #[test]
    fn roles_labels_and_enabled_follow_tree_order() {
        let nodes = semantic_tree(&tree(), 1.0);
        let nodes = nodes.as_array().expect("array");
        let roles = nodes
            .iter()
            .map(|node| node["role"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(roles, vec!["button", "button", "text"]);
        assert_eq!(nodes[0]["label"], "Export");
        assert_eq!(nodes[0]["enabled"], true);
        assert_eq!(nodes[1]["enabled"], false);
        assert_eq!(nodes[2]["label"], "note");
    }

    #[test]
    fn declared_frame_geometry_is_scaled_to_physical_pixels() {
        let built = View::Button(ButtonView::new("Export"))
            .frame(Some(140), Some(44))
            .build()
            .expect("tree builds");
        let nodes = semantic_tree(&built.tree, 2.0);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes[0]["bounds"], json!([0.0, 0.0, 280.0, 88.0]));
    }

    #[test]
    fn accessibility_metadata_overrides_kind_role_and_name() {
        let built = View::accessible(
            View::Button(ButtonView::new("Raw label")),
            AccessibilityRole::Status,
            "Spoken name",
        )
        .build()
        .expect("tree builds");
        let nodes = semantic_tree(&built.tree, 1.0);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes[0]["role"], "status");
        assert_eq!(nodes[0]["label"], "Spoken name");
    }

    #[test]
    fn measured_bounds_win_over_declared_geometry_and_scale_applies() {
        let built = View::Button(ButtonView::new("Export"))
            .frame(Some(10), Some(10))
            .build()
            .expect("tree builds");
        let id = built.tree.root.children[0].id;
        let nodes = semantic_tree_with_bounds(&built.tree, 3.0, &|node| {
            (node == id).then_some([5.0, 7.0, 20.0, 9.0])
        });
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes[0]["bounds"], json!([15.0, 21.0, 60.0, 27.0]));
    }

    #[test]
    fn positioned_offsets_are_relative_to_the_parent_origin() {
        let built = View::Offset {
            x: 40,
            y: 20,
            child: Box::new(
                View::Positioned {
                    top: Some(7),
                    right: None,
                    bottom: None,
                    left: Some(5),
                    child: Box::new(View::Button(ButtonView::new("P"))),
                }
                .frame(Some(100), Some(50)),
            ),
        }
        .build()
        .expect("tree builds");
        let nodes = semantic_tree(&built.tree, 1.0);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0]["label"], "P");
        assert_eq!(nodes[0]["bounds"], json!([45.0, 27.0, 100.0, 50.0]));
    }

    #[test]
    fn invalid_scale_degrades_to_identity() {
        let nodes = semantic_tree(&tree(), f32::NAN);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes[2]["bounds"], json!([0.0, 0.0, 30.0, 12.0]));
    }

    /// A declarative paint-effect wrapper is exported as a named group ahead
    /// of its child, so assistive tech can discover both the effect and the
    /// content it decorates.
    #[test]
    fn paint_effect_is_exported_as_a_named_group() {
        let built = View::paint_effect(
            crate::view::PaintEffectSpec::LiquidGlass {
                color: "#3366ff".to_owned(),
                gradient: None,
                radius: 12.0,
                blur_radius: 3,
                swell: 0.0,
                light_dir: None,
            },
            View::Text("Glass panel".to_owned()),
        )
        .build()
        .expect("tree builds");
        let nodes = semantic_tree(&built.tree, 1.0);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0]["role"], "group");
        assert_eq!(nodes[0]["label"], "Liquid glass");
        assert_eq!(nodes[1]["label"], "Glass panel");
    }

    /// Declarative media wrappers export as named nodes ahead of their child,
    /// so assistive tech can discover both the media and its content.
    #[test]
    fn declarative_media_are_exported_as_named_nodes() {
        let lottie = View::lottie(
            crate::view::LottieSpec::new(r#"{"fr":30,"ip":0,"op":2,"w":10,"h":10,"layers":[]}"#),
            View::Text("Animation".to_owned()),
        )
        .build()
        .expect("tree builds");
        let nodes = semantic_tree(&lottie.tree, 1.0);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0]["role"], "group");
        assert_eq!(nodes[0]["label"], "Lottie animation");
        assert_eq!(nodes[1]["label"], "Animation");

        let meter = View::level_meter(
            crate::view::LevelMeterSpec::new(3),
            View::Text("Meter".to_owned()),
        )
        .build()
        .expect("tree builds");
        let nodes = semantic_tree(&meter.tree, 1.0);
        let nodes = nodes.as_array().expect("array");
        assert_eq!(nodes.len(), 2);
        assert_eq!(nodes[0]["role"], "meter");
        assert_eq!(nodes[0]["label"], "Level meter (3 channels)");
        assert_eq!(nodes[1]["label"], "Meter");
    }
}
