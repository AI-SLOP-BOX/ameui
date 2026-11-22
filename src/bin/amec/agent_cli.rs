//! REQ-494: AI-agent-friendly, self-describing `amec` surface.
//!
//! This binary-only module adds four machine-readable views on top of the
//! existing compiler/runtime without changing the language frontend:
//!
//! * `amec check --format json`       -> structured diagnostics (line/column/
//!   code/hint/valid_options)
//! * `amec schema`                    -> widget/argument/modifier/theme/
//!   accessibility catalog
//! * `amec measure --list-targets`    -> interactive elements with label/role/
//!   bounds/current value/binding
//! * `amec check --dry-run --scenario F.json` -> syntax + target validation
//!
//! All JSON is written to stdout. Errors that have a structured JSON payload
//! are returned as an empty `Err` so `main` keeps the non-zero exit status but
//! does not add a second, unstructured line to stderr.

use ame_ui::lang::{Diagnostic, compile_file};
use ame_ui::view::{AccessibilityRole, ViewKind, ViewNode, ViewTree};
use serde_json::{Value, json};

/// Mirrors `ame_ui::lang::parser::RESERVED_WIDGET_NAMES` (the authoritative
/// builtin keyword set). Kept here as a data table so the CLI needs no changes
/// to the language crate; keep the two lists in sync when adding widgets.
const WIDGET_NAMES: &[&str] = &[
    "Accordion", "Adaptive", "AdaptiveGrid", "AdaptiveLabel", "Align", "AlignGroup",
    "AnimatedVisibility", "AssetImage", "Async", "AsyncBoundary", "AttachedButton", "Badge",
    "Breadcrumb", "Button", "Canvas", "Pressable", "Caption", "Chip", "Avatar", "Card",
    "Center", "Checkbox", "ColorPicker", "ColorSwatches", "Column", "Command", "CommandPalette",
    "CompositeInput", "CurveEditor", "DatePicker", "Diff", "DiffView", "Divider", "DragSource",
    "DragValue", "DropTarget", "GestureSurface", "DropdownButton", "EditableText", "EmptyState",
    "FontPicker", "ForEach", "FormField", "Grid", "GridSpan", "Grow", "HStack", "HitArea",
    "Horizontal", "HorizontalScrollView", "HorizontalVirtualList", "Ledger", "Icon",
    "IconButton", "If", "Image", "Indent", "Keybinding", "Label", "ManagedOverlay", "Markdown",
    "MaxWidth", "MinWidth", "Modal", "MultiSplit", "NavigationItem", "Option", "Overlay",
    "Padding", "Pagination", "Positioned", "ProgressBar", "Rating", "Responsive", "ScrollView",
    "Select", "SelectableText", "SettingsCard", "SettingsRow", "SettingsSection",
    "ShortcutCategory", "ShortcutEditor", "ShortcutGroup", "Skeleton", "Slider", "Spacer",
    "SplitPane", "Stepper", "Surface", "Svg", "Swatch", "Switch", "SyncScroll", "Tab", "Table",
    "Tabs", "Text", "TextArea", "TextField", "Timeline", "TimelineView", "Title", "Tree",
    "UnitPicker", "VStack", "ValueSlider", "Vertical", "VirtualList", "Wrap", "ZStack",
    "DockSpace", "DockPanel",
];

/// Widgets whose positional/named argument order is stable enough to publish.
/// `args` is the declaration order; `children: true` means a `{ ... }` block.
const WIDGET_SIGNATURES: &[(&str, &[&str], bool)] = &[
    ("Text", &["text"], false),
    ("Title", &["text"], false),
    ("Caption", &["text"], false),
    ("Button", &["label", "action", "tone", "size", "icon", "tooltip", "disabled"], false),
    ("TextField", &["binding", "placeholder", "action", "secure", "submit_action", "debounce_ms"], false),
    ("TextArea", &["binding", "placeholder", "height", "action"], false),
    ("Checkbox", &["label", "binding", "action", "disabled"], false),
    ("Switch", &["label", "binding", "action", "disabled"], false),
    ("Slider", &["binding", "min", "max", "action", "disabled"], false),
    ("Stepper", &["binding", "min", "max", "step", "action"], false),
    ("Select", &["binding", "options", "action", "disabled", "searchable"], true),
    ("ProgressBar", &["value"], false),
    ("VStack", &["spacing", "align_items"], true),
    ("HStack", &["spacing", "align_items"], true),
    ("ZStack", &[], true),
    ("Grid", &["columns", "spacing"], true),
    ("Padding", &["amount"], true),
    ("Card", &[], true),
    ("Surface", &[], true),
    ("Overlay", &[], true),
    ("Spacer", &[], false),
    ("Divider", &[], false),
    ("ScrollView", &["height"], true),
    ("Table", &["binding", "key", "height", "row_height", "overscan"], true),
    ("VirtualList", &["binding", "item", "key", "height", "row_height", "overscan"], true),
    ("If", &["condition"], true),
    ("ForEach", &["binding", "item", "key"], true),
    ("Image", &["source", "width", "height", "fit"], false),
    ("Svg", &["source", "width", "height", "fit"], false),
];

/// Modifier spellings accepted after a widget (`.name(...)`).
const MODIFIERS: &[&str] = &[
    "padding", "card", "max_width", "min_width", "max_height", "min_height", "frame",
    "relative_frame", "grow", "align", "font_size", "font_family", "font_weight", "bold",
    "italic", "underline", "secondary", "accent", "dialog", "material", "opacity", "cursor",
    "clip_shape", "shadow", "inner_shadow", "background", "border", "corner_radius",
    "accessibility", "on_hover", "on_success", "on_failure", "animation", "transition",
    "relative_width", "relative_height", "preserve_aspect", "letter_spacing", "line_height",
];

/// Keys accepted inside a `theme { ... }` declaration.
const THEME_KEYS: &[&str] = &[
    "mode", "density", "panel_radius", "control_radius", "input_radius", "panel_padding_x",
    "panel_padding_y", "body_font_size", "title_font_size", "caption_font_size", "background",
    "surface", "surface_border", "text", "secondary_text", "placeholder_text",
    "input_background", "input_border", "accent",
];

/// Keys accepted by `accessibility { ... }` and `.accessibility(...)`.
const ACCESSIBILITY_KEYS: &[&str] = &[
    "role", "name", "description", "live", "reading_order", "high_contrast", "reduced_motion",
    "exit_retention", "layout_motion", "focus_ring",
];

fn print_json(value: &Value) {
    println!("{}", serde_json::to_string_pretty(value).map_err(|e| e.to_string()).unwrap());
}

// ---------------------------------------------------------------------------
// (1) `amec check --format json`
// ---------------------------------------------------------------------------

/// Turn a compiler diagnostic into a stable machine code + hint + candidates.
/// The candidate lists double as `valid_options` for an agent that needs to
/// repair the source in one shot.
fn classify(message: &str, source: &str) -> (&'static str, String, Vec<String>) {
    let lower = |s: &[&str]| s.iter().map(|item| (*item).to_owned()).collect::<Vec<_>>();
    let suggested = |candidates: &[&str], prefix: &str| -> String {
        match closest(message, candidates) {
            Some(name) => format!("hint: {prefix} `did you mean {name}?`"),
            None => format!("hint: check the spelling and declared names; valid options: {}", candidates.join(", ")),
        }
    };
    if message.starts_with("unknown widget") {
        return ("unknown_widget", suggested(WIDGET_NAMES, "did you mean"), lower(WIDGET_NAMES));
    }
    if message.contains("unknown modifier") {
        return ("unknown_modifier", suggested(MODIFIERS, "did you mean `.X(...)`; "), lower(MODIFIERS));
    }
    if message.starts_with("unknown theme token") {
        return ("unknown_theme_token", suggested(THEME_KEYS, "did you mean"), lower(THEME_KEYS));
    }
    if message.starts_with("unknown accessibility option") {
        return ("unknown_accessibility_option", suggested(ACCESSIBILITY_KEYS, "did you mean"), lower(ACCESSIBILITY_KEYS));
    }
    if message.starts_with("unknown theme mode") {
        return ("unknown_theme_mode", "hint: mode must be `light` or `dark`".to_owned(), lower(&["light", "dark"]));
    }
    if message.starts_with("unknown theme density") {
        return ("unknown_theme_density", "hint: density must be compact, standard, or comfortable".to_owned(), lower(&["compact", "standard", "comfortable"]));
    }
    let declared = declarations_in_source(source);
    let declared_refs = declared.iter().map(String::as_str).collect::<Vec<_>>();
    if message.starts_with("unknown state") || message.starts_with("unknown binding") {
        return ("unknown_binding", suggested(&declared_refs, "did you mean"), declared);
    }
    if message.contains("unknown action") {
        return ("unknown_action", suggested(&declared_refs, "did you mean"), declared);
    }
    if message.contains("unknown component") {
        return ("unknown_component", suggested(&declared_refs, "did you mean"), declared);
    }
    if message.contains("unknown record type") || message.starts_with("unknown type") {
        return ("unknown_type", suggested(&declared_refs, "did you mean"), declared);
    }
    ("compile_error", "hint: the location points to the token where parsing or type checking stopped".to_owned(), Vec::new())
}

fn closest(message: &str, candidates: &[&str]) -> Option<String> {
    let unknown = message.split('`').nth(1)?.trim_start_matches('.');
    candidates
        .iter()
        .map(|candidate| (edit_distance(unknown, candidate), *candidate))
        .filter(|(distance, _)| *distance >= 1 && *distance <= 3)
        .min_by_key(|entry| entry.0)
        .map(|entry| entry.1.to_owned())
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut next = vec![i + 1; right.len() + 1];
        for (j, b) in right.iter().enumerate() {
            next[j + 1] = (row[j + 1] + 1).min(next[j] + 1).min(row[j] + usize::from(a != *b));
        }
        row = next;
    }
    row[right.len()]
}

fn declarations_in_source(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if word.is_empty() || found.iter().any(|item| item == word) { continue; }
        found.push((*word).to_owned());
    }
    found
}

fn diagnostic_json(diagnostic: &Diagnostic, source: &str) -> Value {
    let (code, hint, valid_options) = classify(&diagnostic.message, source);
    let mut entry = json!({
        "source": diagnostic.source,
        "line": diagnostic.line,
        "column": diagnostic.column,
        "code": code,
        "message": diagnostic.message,
        "hint": hint,
        "valid_options": valid_options,
    });
    if !diagnostic.related.is_empty() {
        entry["related"] = Value::Array(
            diagnostic.related.iter().map(|item| diagnostic_json(item, source)).collect(),
        );
    }
    entry
}

/// `amec check FILE.ame [--format json|text] [--dry-run] [--scenario F.json]`
pub fn check_command(rest: &[String]) -> Result<(), String> {
    let format = parse_option(rest, "--format").unwrap_or_else(|| "text".to_owned());
    if format != "json" && format != "text" {
        return Err("--format must be json or text".to_owned());
    }
    let dry_run = rest.iter().any(|item| item == "--dry-run");
    let scenario = parse_option(rest, "--scenario");
    let path = rest
        .iter()
        .find(|item| item.ends_with(".ame"))
        .ok_or_else(|| "check requires a .ame file".to_owned())?;

    let source = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let runtime = match compile_file(path) {
        Ok(runtime) => runtime,
        Err(diagnostic) => {
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": [diagnostic_json(&diagnostic, &source)],
                }));
                return Err(String::new());
            }
            return Err(diagnostic.to_string());
        }
    };

    if dry_run {
        return dry_run_command(&source, &runtime, scenario.as_deref());
    }
    if format == "json" {
        print_json(&json!({
            "status": "ok",
            "format": "json",
            "app_name": runtime.app_name,
            "window_title": runtime.window.title,
            "edition": runtime.language_edition().label(),
            "diagnostics": [],
        }));
        return Ok(());
    }
    println!(
        "{}: ok ({}, Ame edition {})",
        runtime.app_name,
        runtime.window.title,
        runtime.language_edition().label(),
    );
    Ok(())
}

fn parse_option(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|item| item == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

// ---------------------------------------------------------------------------
// (2) `amec schema`
// ---------------------------------------------------------------------------

/// `amec schema` -- no source file required; describes the language surface.
pub fn schema_command(rest: &[String]) -> Result<(), String> {
    if !rest.is_empty() {
        return Err(format!("unexpected schema argument `{}`", rest[0]));
    }
    let widgets = WIDGET_SIGNATURES
        .iter()
        .map(|(name, args, children)| {
            json!({
                "name": name,
                "argument_order": args,
                "children": children,
            })
        })
        .collect::<Vec<_>>();
    let signatures_documented = WIDGET_SIGNATURES
        .iter()
        .map(|entry| entry.0)
        .collect::<Vec<_>>();
    let schema = json!({
        "version": 1,
        "description": "Self-description of the Ame CLI/DSL for AI agents.",
        "widgets": widgets,
        "widget_names": WIDGET_NAMES,
        "argument_order_coverage": {
            "documented": signatures_documented,
            "all_names": WIDGET_NAMES,
            "note": "argument_order is published for the listed widgets; other builtins accept named arguments only",
        },
        "modifiers": MODIFIERS,
        "theme": THEME_KEYS,
        "accessibility": ACCESSIBILITY_KEYS,
        "commands": [
            {"name": "check", "flags": ["--format json|text", "--dry-run", "--scenario FILE"]},
            {"name": "schema", "flags": []},
            {"name": "measure", "flags": ["--list-targets", "--bindings NAME=VALUE"]},
        ],
    });
    print_json(&schema);
    Ok(())
}

// ---------------------------------------------------------------------------
// (3) `amec measure --list-targets`
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Rect {
    const ZERO: Self = Self { x: 0.0, y: 0.0, width: 0.0, height: 0.0 };
}

fn layout_geometry(node: &ViewNode, mut rect: Rect) -> Rect {
    match &node.kind {
        ViewKind::Frame { width, height, .. } => {
            if let Some(width) = width { rect.width = *width as f32; }
            if let Some(height) = height { rect.height = *height as f32; }
        }
        ViewKind::Offset { x, y } => {
            rect.x += *x as f32;
            rect.y += *y as f32;
        }
        ViewKind::Positioned { top, right, bottom, left } => {
            if let Some(left) = left { rect.x = *left as f32; }
            if let Some(top) = top { rect.y = *top as f32; }
            if let (Some(left), Some(right)) = (left, right) && *right >= *left {
                rect.width = (*right - *left) as f32;
            }
            if let (Some(top), Some(bottom)) = (top, bottom) && *bottom >= *top {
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
            if rect.width == 0.0 { rect.width = *width as f32; }
            if rect.height == 0.0 { rect.height = *height as f32; }
        }
        ViewKind::TextArea { height, .. }
        | ViewKind::ScrollView { height, .. }
        | ViewKind::VirtualList { height, .. }
        | ViewKind::Timeline { height, .. } => {
            if rect.height == 0.0 { rect.height = *height as f32; }
        }
        ViewKind::TextSized { size, .. } | ViewKind::TextWeighted { size, .. } => {
            if rect.height == 0.0 { rect.height = *size as f32; }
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
        ViewKind::Select { selected, options, .. } => options
            .iter()
            .find(|option| &option.id == selected)
            .map_or_else(String::new, |option| option.label.clone()),
        ViewKind::Badge { text, .. } => text.clone(),
        ViewKind::Accordion { header, .. } => header.clone(),
        _ => String::new(),
    }
}

fn current_value(kind: &ViewKind) -> Value {
    match kind {
        ViewKind::TextField { value, .. } | ViewKind::TextArea { value, .. } => json!(value),
        ViewKind::Checkbox { checked, .. } | ViewKind::Switch { checked, .. } => json!(checked),
        ViewKind::Slider { value, .. } | ViewKind::Stepper { value, .. } => json!(value),
        ViewKind::Select { selected, .. } | ViewKind::FontPicker { selected, .. } => json!(selected),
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
        ViewKind::TextField { change_action_id, submit_action_id, .. } => {
            change_action_id.clone().or_else(|| submit_action_id.clone())
        }
        ViewKind::TextArea { change_action_id, .. } => change_action_id.clone(),
        _ => None,
    }
}

/// Best-effort binding discovery from the `.ame` source. The lowered view tree
/// carries resolved values but not the declaration name, so we recover the
/// binding by reading the constructor's first bare-identifier argument.
fn binding_for_label(source: &str, label: &str) -> Option<String> {
    let bound_widgets = [
        "TextField", "TextArea", "Slider", "Stepper", "Select", "DragValue", "ValueSlider",
        "UnitPicker", "ColorPicker", "DatePicker", "Checkbox", "Switch",
    ];
    for line in source.lines() {
        if !line.contains(label) { continue; }
        for widget in bound_widgets {
            let Some(marker) = line.find(widget) else { continue; };
            let rest = &line[marker + widget.len()..];
            let Some(open) = rest.find('(') else { continue; };
            let args = &rest[open + 1..];
            let first = args.split(',').next().unwrap_or("").trim();
            let is_ident = !first.is_empty()
                && first.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && !first.starts_with('"');
            if is_ident {
                return Some(first.to_owned());
            }
            // `Checkbox("label", binding, ...)`: binding is the second argument.
            let second = args.split(',').nth(1).unwrap_or("").trim();
            if second.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && !second.is_empty()
            {
                return Some(second.to_owned());
            }
        }
    }
    None
}

fn walk_targets(node: &ViewNode, scale: f32, inherited: Rect, source: &str, out: &mut Vec<Value>) {
    let rect = intrinsic_size(node, layout_geometry(node, inherited));
    if let Some((role, label)) = role_label(node) {
        let clickable = matches!(
            role,
            "button" | "checkbox" | "switch" | "slider" | "select" | "stepper"
                | "colorpicker" | "datepicker" | "pagination" | "accordion"
                | "listitem" | "commandpalette" | "fontpicker" | "gradientpicker"
                | "curveeditor" | "timeline" | "gesture"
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
                physical(rect.x),
                physical(rect.y),
                physical(rect.width),
                physical(rect.height),
            ],
            "current_value": current_value(&node.kind),
            "binding": binding_for_label(source, &label),
            "clickable": clickable,
            "typable": typable,
            "action": action_id(&node.kind),
        }));
    }
    for child in &node.children {
        walk_targets(child, scale, rect, source, out);
    }
}

fn collect_targets(tree: &ViewTree, scale: f32, source: &str) -> Vec<Value> {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    let mut targets = Vec::new();
    walk_targets(&tree.root, scale, Rect::ZERO, source, &mut targets);
    targets
}

/// Convert a language `Value` to JSON. Mirrors the host wire encoding.
fn lang_value_to_json(value: &ame_ui::lang::Value) -> Value {
    use ame_ui::lang::Value as V;
    match value {
        V::Int(number) => json!(number),
        V::Float(number) => {
            if number.is_finite() { json!(number) } else { Value::Null }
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
pub fn list_targets_command(rest: &[String]) -> Result<(), String> {
    let path = rest
        .iter()
        .find(|item| item.ends_with(".ame"))
        .ok_or_else(|| "measure --list-targets requires a .ame file".to_owned())?;
    let source = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let runtime = compile_file(path).map_err(|error| error.to_string())?;
    let tree = runtime.view_tree().map_err(|error| error.to_string())?;
    let targets = collect_targets(&tree, scale_from_args(rest), &source);
    let bindings: serde_json::Map<String, Value> = runtime
        .states()
        .iter()
        .map(|(name, value)| (name.clone(), lang_value_to_json(value)))
        .collect();
    print_json(&json!({
        "status": "ok",
        "source": path,
        "window_title": runtime.window.title,
        "targets": targets,
        "bindings": bindings,
    }));
    Ok(())
}

// ---------------------------------------------------------------------------
// (4) `amec check --dry-run --scenario F.json`
// ---------------------------------------------------------------------------

fn actions_in_source(source: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("action ") {
            let name = rest
                .trim_start_matches("undoable ")
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("");
            if !name.is_empty() && !names.iter().any(|item| item == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

fn dry_run_command(source: &str, runtime: &ame_ui::lang::AmeRuntime, scenario: Option<&str>) -> Result<(), String> {
    let Some(scenario) = scenario else {
        return Err("--dry-run requires --scenario SCENARIO.json".to_owned());
    };
    let text = std::fs::read_to_string(scenario)
        .map_err(|error| format!("{scenario}: {error}"))?;
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{scenario}: invalid scenario JSON: {error}"))?;
    let steps: Vec<Value> = match &parsed {
        Value::Array(items) => items.clone(),
        Value::Object(object) => object
            .get("steps")
            .and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| format!("{scenario}: scenario object must have a `steps` array"))?,
        other => return Err(format!("{scenario}: scenario must be an array or object, got {other}")),
    };
    let tree = runtime.view_tree().map_err(|error| error.to_string())?;
    let targets = collect_targets(&tree, 1.0, source);
    let actions = actions_in_source(source);
    let mut results = Vec::new();
    let mut ok = true;
    for step in &steps {
        let op = step.get("op").and_then(Value::as_str).unwrap_or("");
        let label = step.get("label").and_then(Value::as_str).unwrap_or("");
        let (resolved, reason) = match op {
            "click" | "type" => {
                let need_typable = op == "type";
                match targets.iter().find(|target| {
                    target["label"].as_str() == Some(label)
                        && (if need_typable { target["typable"].as_bool() == Some(true) }
                            else { target["clickable"].as_bool() == Some(true) })
                }) {
                    Some(_) => (true, "target resolved".to_owned()),
                    None => (false, format!("no {op} target labelled `{label}` found")),
                }
            }
            "action" => {
                let name = step.get("name").and_then(Value::as_str).unwrap_or("");
                if actions.iter().any(|item| item == name) {
                    (true, "action declared".to_owned())
                } else {
                    (false, format!("action `{name}` is not declared"))
                }
            }
            other => (false, format!("unknown scenario op `{other}`")),
        };
        if !resolved { ok = false; }
        results.push(json!({
            "op": op,
            "label": label,
            "resolved": resolved,
            "reason": reason,
        }));
    }
    print_json(&json!({
        "status": if ok { "ok" } else { "error" },
        "dry_run": true,
        "scenario": scenario,
        "steps": results,
        "target_count": targets.len(),
    }));
    if ok { Ok(()) } else { Err(String::new()) }
}
