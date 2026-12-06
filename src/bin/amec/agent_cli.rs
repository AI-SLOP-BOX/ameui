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

use ame_ui::lang::{Diagnostic, ExternalTranslationSources, compile_file_with_translations};
use ame_ui::view::{AccessibilityRole, ViewKind, ViewNode, ViewTree};
use serde_json::{Value, json};

/// Mirrors `ame_ui::lang::parser::RESERVED_WIDGET_NAMES` (the authoritative
/// builtin keyword set). Kept here as a data table so the CLI needs no changes
/// to the language crate; keep the two lists in sync when adding widgets.
const WIDGET_NAMES: &[&str] = &[
    "Accordion",
    "Adaptive",
    "AdaptiveGrid",
    "AdaptiveLabel",
    "Align",
    "AlignGroup",
    "AnimatedVisibility",
    "AssetImage",
    "Async",
    "AsyncBoundary",
    "AttachedButton",
    "Badge",
    "Breadcrumb",
    "Button",
    "Canvas",
    "Pressable",
    "Caption",
    "Chip",
    "Avatar",
    "Card",
    "Center",
    "Checkbox",
    "ColorPicker",
    "ColorSwatches",
    "Column",
    "Command",
    "CommandPalette",
    "CompositeInput",
    "CurveEditor",
    "DatePicker",
    "Diff",
    "DiffView",
    "Divider",
    "DragSource",
    "DragValue",
    "DropTarget",
    "GestureSurface",
    "DropdownButton",
    "EditableText",
    "EmptyState",
    "FontPicker",
    "ForEach",
    "FormField",
    "Grid",
    "GridSpan",
    "Grow",
    "HStack",
    "HitArea",
    "Horizontal",
    "HorizontalScrollView",
    "HorizontalVirtualList",
    "Ledger",
    "Icon",
    "IconButton",
    "If",
    "Image",
    "Indent",
    "Keybinding",
    "Knob",
    "Label",
    "ManagedOverlay",
    "Markdown",
    "MaxWidth",
    "MinWidth",
    "Modal",
    "MultiSplit",
    "NavigationItem",
    "Option",
    "Overlay",
    "Padding",
    "Pagination",
    "Positioned",
    "ProgressBar",
    "Rating",
    "Responsive",
    "ScrollView",
    "Select",
    "SelectableText",
    "SettingsCard",
    "SettingsRow",
    "SettingsSection",
    "ShortcutCategory",
    "ShortcutEditor",
    "ShortcutGroup",
    "Skeleton",
    "Slider",
    "Spacer",
    "SplitPane",
    "Stepper",
    "Surface",
    "Svg",
    "Swatch",
    "Switch",
    "SyncScroll",
    "Tab",
    "Table",
    "Tabs",
    "Text",
    "TextArea",
    "TextField",
    "Timeline",
    "TimelineView",
    "Title",
    "Tree",
    "UnitPicker",
    "VStack",
    "ValueSlider",
    "Vertical",
    "VirtualList",
    "Wrap",
    "ZStack",
    "ZoomLod",
    "DockSpace",
    "DockPanel",
    "DockWorkspace",
    "DockSplit",
    "DockTabs",
    "DockPane",
    "frosted",
];

/// Widgets whose positional/named argument order is stable enough to publish.
/// `args` is the declaration order; `children: true` means a `{ ... }` block.
const WIDGET_SIGNATURES: &[(&str, &[&str], bool)] = &[
    ("Text", &["text"], false),
    ("Title", &["text"], false),
    ("Caption", &["text"], false),
    (
        "Button",
        &[
            "label", "action", "tone", "size", "icon", "tooltip", "disabled",
        ],
        false,
    ),
    (
        "TextField",
        &[
            "binding",
            "placeholder",
            "action",
            "secure",
            "submit_action",
            "debounce_ms",
        ],
        false,
    ),
    (
        "TextArea",
        &["binding", "placeholder", "height", "action"],
        false,
    ),
    (
        "Checkbox",
        &["label", "binding", "action", "disabled"],
        false,
    ),
    ("Switch", &["label", "binding", "action", "disabled"], false),
    (
        "Slider",
        &[
            "binding",
            "min",
            "max",
            "action",
            "disabled",
            "track_color",
            "active_color",
            "thumb_color",
            "track_thickness",
            "height",
        ],
        false,
    ),
    (
        "Stepper",
        &["binding", "min", "max", "step", "action"],
        false,
    ),
    (
        "Knob",
        &["binding", "min", "max", "action", "step", "default", "name"],
        false,
    ),
    (
        "Select",
        &["binding", "options", "action", "disabled", "searchable"],
        true,
    ),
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
    (
        "Table",
        &["binding", "key", "height", "row_height", "overscan"],
        true,
    ),
    (
        "VirtualList",
        &["binding", "item", "key", "height", "row_height", "overscan"],
        true,
    ),
    ("If", &["condition"], true),
    ("ForEach", &["binding", "item", "key"], true),
    ("Image", &["source", "width", "height", "fit"], false),
    ("Svg", &["source", "width", "height", "fit"], false),
    ("ZoomLod", &["min_scale", "max_scale"], true),
];

/// Modifier spellings accepted after a widget (`.name(...)`).
const MODIFIERS: &[&str] = &[
    "padding",
    "card",
    "max_width",
    "min_width",
    "max_height",
    "min_height",
    "frame",
    "relative_frame",
    "grow",
    "align",
    "font_size",
    "font_family",
    "font_weight",
    "bold",
    "italic",
    "underline",
    "secondary",
    "accent",
    "dialog",
    "material",
    "opacity",
    "cursor",
    "clip_shape",
    "shadow",
    "inner_shadow",
    "background",
    "border",
    "corner_radius",
    "accessibility",
    "on_hover",
    "on_success",
    "on_failure",
    "animation",
    "transition",
    "relative_width",
    "relative_height",
    "preserve_aspect",
    "letter_spacing",
    "line_height",
];

/// Keys accepted inside a `theme { ... }` declaration.
const THEME_KEYS: &[&str] = &[
    "mode",
    "density",
    "panel_radius",
    "control_radius",
    "input_radius",
    "panel_padding_x",
    "panel_padding_y",
    "body_font_size",
    "title_font_size",
    "caption_font_size",
    "background",
    "surface",
    "surface_border",
    "text",
    "secondary_text",
    "placeholder_text",
    "input_background",
    "input_border",
    "accent",
    "selection",
    "focus_ring",
    "accent_hover",
    "accent_pressed",
    "accent_text",
];

/// Keys accepted by `accessibility { ... }` and `.accessibility(...)`.
const ACCESSIBILITY_KEYS: &[&str] = &[
    "role",
    "name",
    "description",
    "live",
    "reading_order",
    "high_contrast",
    "reduced_motion",
    "exit_retention",
    "layout_motion",
    "focus_ring",
];

pub(super) fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value)
            .map_err(|e| e.to_string())
            .unwrap()
    );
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
            None => format!(
                "hint: check the spelling and declared names; valid options: {}",
                candidates.join(", ")
            ),
        }
    };
    if message.starts_with("unknown widget") {
        return (
            "unknown_widget",
            suggested(WIDGET_NAMES, "did you mean"),
            lower(WIDGET_NAMES),
        );
    }
    if message.contains("unknown modifier") {
        return (
            "unknown_modifier",
            suggested(MODIFIERS, "did you mean `.X(...)`; "),
            lower(MODIFIERS),
        );
    }
    if message.starts_with("unknown theme token") {
        return (
            "unknown_theme_token",
            suggested(THEME_KEYS, "did you mean"),
            lower(THEME_KEYS),
        );
    }
    if message.starts_with("unknown accessibility option") {
        return (
            "unknown_accessibility_option",
            suggested(ACCESSIBILITY_KEYS, "did you mean"),
            lower(ACCESSIBILITY_KEYS),
        );
    }
    if message.starts_with("unknown theme mode") {
        return (
            "unknown_theme_mode",
            "hint: mode must be `light` or `dark`".to_owned(),
            lower(&["light", "dark"]),
        );
    }
    if message.starts_with("unknown theme density") {
        return (
            "unknown_theme_density",
            "hint: density must be compact, standard, or comfortable".to_owned(),
            lower(&["compact", "standard", "comfortable"]),
        );
    }
    let declared = declarations_in_source(source);
    let declared_refs = declared.iter().map(String::as_str).collect::<Vec<_>>();
    if message.starts_with("unknown state") || message.starts_with("unknown binding") {
        return (
            "unknown_binding",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    if message.contains("unknown action") {
        return (
            "unknown_action",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    if message.contains("unknown component") {
        return (
            "unknown_component",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    if message.contains("unknown record type") || message.starts_with("unknown type") {
        return (
            "unknown_type",
            suggested(&declared_refs, "did you mean"),
            declared,
        );
    }
    (
        "compile_error",
        "hint: the location points to the token where parsing or type checking stopped".to_owned(),
        Vec::new(),
    )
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
            next[j + 1] = (row[j + 1] + 1)
                .min(next[j] + 1)
                .min(row[j] + usize::from(a != *b));
        }
        row = next;
    }
    row[right.len()]
}

fn declarations_in_source(source: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in source.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if word.is_empty() || found.iter().any(|item| item == word) {
            continue;
        }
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
            diagnostic
                .related
                .iter()
                .map(|item| diagnostic_json(item, source))
                .collect(),
        );
    }
    entry
}

/// `amec check FILE.ame [--format json|text] [--dry-run] [--scenario F.json] [--translations F.ame] [--locales DIR] [--strict-locales]`
pub fn check_command(rest: &[String]) -> Result<(), String> {
    let format = parse_option(rest, "--format").unwrap_or_else(|| "text".to_owned());
    if format != "json" && format != "text" {
        return Err("--format must be json or text".to_owned());
    }
    let dry_run = rest.iter().any(|item| item == "--dry-run");
    let strict_locales = rest.iter().any(|item| item == "--strict-locales");
    let scenario = parse_option(rest, "--scenario");
    let translation_files = parse_all_options(rest, "--translations");
    let locales_dirs = parse_all_options(rest, "--locales");
    let sources = ExternalTranslationSources {
        ame_files: translation_files.iter().map(std::path::PathBuf::from).collect(),
        locales_dirs: locales_dirs.iter().map(std::path::PathBuf::from).collect(),
    };
    let mut value_arg_indices = std::collections::HashSet::new();
    for (idx, item) in rest.iter().enumerate() {
        if matches!(item.as_str(), "--format" | "--scenario" | "--translations" | "--locales") {
            if idx + 1 >= rest.len() {
                return Err(format!("{item} requires a value"));
            }
            value_arg_indices.insert(idx + 1);
        }
    }
    let path = match rest
        .iter()
        .enumerate()
        .find(|(idx, item)| !value_arg_indices.contains(idx) && item.ends_with(".ame"))
        .map(|(_, item)| item)
    {
        Some(path) => path,
        None => {
            let message = "check requires a .ame file".to_owned();
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": [{
                        "source": "",
                        "line": 1,
                        "column": 1,
                        "code": "missing_input",
                        "message": message,
                    }],
                }));
                return Err(String::new());
            }
            return Err(message);
        }
    };

    let source = match std::fs::read_to_string(path) {
        Ok(source) => source,
        Err(error) => {
            let message = format!("{path}: {error}");
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": [{
                        "source": path,
                        "line": 1,
                        "column": 1,
                        "code": "io_error",
                        "message": message,
                    }],
                }));
                return Err(String::new());
            }
            return Err(message);
        }
    };
    let runtime = match compile_file_with_translations(path, &sources) {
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

    let parity_issues = runtime.check_locale_parity();
    if strict_locales && !parity_issues.is_empty() {
        let diagnostics: Vec<serde_json::Value> = parity_issues
            .iter()
            .map(|issue| {
                json!({
                    "source": path,
                    "line": 1,
                    "column": 1,
                    "code": "locale_parity",
                    "message": issue.summary(),
                })
            })
            .collect();
        if format == "json" {
            print_json(&json!({
                "status": "error",
                "format": "json",
                "diagnostics": diagnostics,
            }));
            return Err(String::new());
        }
        let summary = parity_issues
            .iter()
            .map(|issue| issue.summary())
            .collect::<Vec<_>>()
            .join(" | ");
        return Err(format!("locale parity check failed: {summary}"));
    }

    if dry_run {
        return dry_run_command(&source, &runtime, scenario.as_deref());
    }
    let locale_warnings: Vec<serde_json::Value> = parity_issues
        .iter()
        .map(|issue| {
            json!({
                "locale": issue.locale,
                "missing_keys": issue.missing_keys,
                "extra_keys": issue.extra_keys,
                "kind_mismatches": issue.kind_mismatches,
                "placeholder_mismatches": issue.placeholder_mismatches,
            })
        })
        .collect();
    if format == "json" {
        print_json(&json!({
            "status": "ok",
            "format": "json",
            "app_name": runtime.app_name,
            "window_title": runtime.rendered_window_title(),
            "edition": runtime.language_edition().label(),
            "diagnostics": [],
            "locale_warnings": locale_warnings,
        }));
        return Ok(());
    }
    for issue in &parity_issues {
        eprintln!(
            "warning: locale `{}` is missing translation key(s): {}",
            issue.locale,
            issue.missing_keys.join(", ")
        );
    }
    println!(
        "{}: ok ({}, Ame edition {})",
        runtime.app_name,
        runtime.rendered_window_title(),
        runtime.language_edition().label(),
    );
    Ok(())
}

pub(super) fn parse_option(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|item| item == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

pub(super) fn parse_all_options(args: &[String], flag: &str) -> Vec<String> {
    args.windows(2)
        .filter(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
        .collect()
}

// ---------------------------------------------------------------------------
// (2) `amec schema`
// ---------------------------------------------------------------------------

/// Builds the `amec schema` document. Kept pure so the published widget list
/// can be pinned by a unit test without capturing stdout.
fn schema_json() -> Value {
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
    json!({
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
            {"name": "check", "flags": ["--format json|text", "--dry-run", "--scenario FILE", "--translations FILE.ame", "--locales DIR", "--strict-locales"]},
            {"name": "schema", "flags": []},
            {"name": "measure", "flags": ["--list-targets", "--bindings NAME=VALUE"]},
        ],
    })
}

/// `amec schema` -- no source file required; describes the language surface.
pub fn schema_command(rest: &[String]) -> Result<(), String> {
    if !rest.is_empty() {
        return Err(format!("unexpected schema argument `{}`", rest[0]));
    }
    print_json(&schema_json());
    Ok(())
}

#[cfg(test)]
mod dock_keyword_tests {
    use super::*;

    #[test]
    fn declarative_dock_keywords_are_published() {
        for name in ["DockWorkspace", "DockSplit", "DockTabs", "DockPane"] {
            assert!(
                WIDGET_NAMES.contains(&name),
                "{name} must be published to agents"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_publishes_knob_name_and_signature() {
        let schema = schema_json();
        let names = schema["widget_names"]
            .as_array()
            .expect("widget names array");
        assert!(names.iter().any(|name| name == "Knob"));
        let widgets = schema["widgets"].as_array().expect("widgets array");
        let knob = widgets
            .iter()
            .find(|entry| entry["name"] == "Knob")
            .expect("Knob signature");
        assert_eq!(
            knob["argument_order"],
            json!(["binding", "min", "max", "action", "step", "default", "name"])
        );
        assert_eq!(knob["children"], json!(false));
    }

    /// The REQ-463 zoom-band gate must be discoverable by declarative apps.
    #[test]
    fn schema_publishes_zoom_lod_name_and_signature() {
        let schema = schema_json();
        let names = schema["widget_names"]
            .as_array()
            .expect("widget names array");
        assert!(names.iter().any(|name| name == "ZoomLod"));
        let widgets = schema["widgets"].as_array().expect("widgets array");
        let zoom_lod = widgets
            .iter()
            .find(|entry| entry["name"] == "ZoomLod")
            .expect("ZoomLod signature");
        assert_eq!(
            zoom_lod["argument_order"],
            json!(["min_scale", "max_scale"])
        );
        assert_eq!(zoom_lod["children"], json!(true));
    }
}

// ---------------------------------------------------------------------------
// (3) `amec measure --list-targets`
// ---------------------------------------------------------------------------

// REQ-494: split for the 800-line budget (see agent_cli_targets / _dry_run).
mod agent_cli_dry_run;
mod agent_cli_targets;
pub(crate) use agent_cli_dry_run::dry_run_command;
pub(crate) use agent_cli_targets::list_targets_command;
