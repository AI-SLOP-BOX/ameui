/// Widget keywords reserved from user declarations.
///
/// `.ame` builtin widgets dispatch by keyword before the component-call
/// fallback, so a user component or function named like a builtin would be
/// silently unreachable at call sites. Reject those names at declaration
/// time with a diagnostic instead.
pub(crate) const RESERVED_WIDGET_NAMES: &[&str] = &[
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
    "AutoHide",
    "AttachedButton",
    "Badge",
    "Bitmap",
    "BottomSheet",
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
    "DeckSwitcher",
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
    "NamedGrid",
    "NativeSurface",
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
    "SvgAsset",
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

pub(crate) fn reserved_widget_name(name: &str) -> bool {
    RESERVED_WIDGET_NAMES.contains(&name)
}

use super::*;

fn parse_theme_color(value: &str) -> Option<vello::peniko::Color> {
    let value = value.trim();
    if let Some(inner) = value
        .strip_prefix("rgba(")
        .and_then(|s| s.strip_suffix(')'))
    {
        let mut parts = inner.split(',');
        let r = parts.next()?.trim().parse::<u8>().ok()?;
        let g = parts.next()?.trim().parse::<u8>().ok()?;
        let b = parts.next()?.trim().parse::<u8>().ok()?;
        let a = parts.next()?.trim().parse::<f32>().ok()?;
        if parts.next().is_some() || !a.is_finite() || !(0.0..=1.0).contains(&a) {
            return None;
        }
        return Some(vello::peniko::Color::from_rgba8(
            r,
            g,
            b,
            (a * 255.0).round() as u8,
        ));
    }
    let hex = value.strip_prefix('#')?;
    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range| u8::from_str_radix(&hex[range], 16).ok();
    match hex.len() {
        6 => Some(vello::peniko::Color::from_rgb8(
            channel(0..2)?,
            channel(2..4)?,
            channel(4..6)?,
        )),
        8 => Some(vello::peniko::Color::from_rgba8(
            channel(0..2)?,
            channel(2..4)?,
            channel(4..6)?,
            channel(6..8)?,
        )),
        _ => None,
    }
}

pub(super) fn insert_record_path_types(
    path: &str,
    ty: AmeType,
    records: &HashMap<String, HashMap<String, AmeType>>,
    output: &mut HashMap<String, AmeType>,
) {
    let AmeType::Record(record_id) = ty else {
        return;
    };
    let Some(fields) = records.get(&record_schema_key(record_id)) else {
        return;
    };
    for (field, field_type) in fields {
        let field_path = format!("{path}.{field}");
        output.insert(field_path.clone(), *field_type);
        insert_record_path_types(&field_path, *field_type, records, output);
    }
}

fn insert_record_binding_paths(
    path: &str,
    record_id: u32,
    records: &HashMap<String, HashMap<String, AmeType>>,
    binding_types: &mut HashMap<String, AmeType>,
    bindings: &mut HashSet<String>,
    host_bindings: &mut HashSet<String>,
) {
    let Some(fields) = records.get(&record_schema_key(record_id)) else {
        return;
    };
    for (field, field_type) in fields {
        let field_path = format!("{path}.{field}");
        binding_types.insert(field_path.clone(), *field_type);
        bindings.insert(field_path.clone());
        host_bindings.insert(field_path.clone());
        if let AmeType::Record(nested) = field_type {
            insert_record_binding_paths(
                &field_path,
                *nested,
                records,
                binding_types,
                bindings,
                host_bindings,
            );
        }
    }
}

#[path = "parser/lexer.rs"]
mod lexer;
use lexer::*;
#[path = "parser/actions.rs"]
mod actions;
#[path = "parser/app_config.rs"]
mod app_config;
#[path = "parser/declarations.rs"]
mod declarations;
#[path = "parser/expressions.rs"]
mod expressions;
#[path = "parser/modifier_tail.rs"]
mod modifier_tail;
#[path = "parser/modifier_tail2.rs"]
mod modifier_tail2;
#[path = "parser/modifiers.rs"]
mod modifiers;
#[path = "parser/modifiers_context_menu.rs"]
mod modifiers_context_menu;
#[path = "parser/modifiers_transition.rs"]
mod modifiers_transition;
#[path = "parser/reader.rs"]
mod reader;
#[path = "parser/validation.rs"]
pub(crate) mod validation;
#[path = "parser/widgets.rs"]
mod widgets;
pub(crate) use validation::*;

struct Parser {
    source_name: String,
    tokens: Vec<Token>,
    cursor: usize,
    symbol_occurrences: Vec<super::SymbolOccurrence>,
    edition: super::AmeEdition,
    inline_actions: HashMap<String, Vec<ActionStatement>>,
    inline_action_lines: HashMap<String, (usize, usize)>,
    next_inline_action: usize,
    next_tree_source: usize,
    recursion_depth: usize,
    expression_parse_depth: usize,
    visible_types: HashMap<String, AmeType>,
    constants: HashMap<String, Value>,
    svg_assets: HashMap<String, String>,
    breakpoints: HashMap<String, u32>,
    host_bindings: HashSet<String>,
    lazy_bindings: HashSet<String>,
    record_fields: HashMap<String, HashMap<String, AmeType>>,
    collection_records: HashMap<String, String>,
    functions: HashMap<String, PureFunction>,
    enum_ids: HashMap<String, u32>,
    record_ids: HashMap<String, u32>,
    enum_names: HashMap<u32, String>,
    enum_variants: HashMap<u32, HashSet<String>>,
    next_enum_id: u32,
    drag_value_actions: HashSet<String>,
    allow_modifier_expressions: bool,
    component_slot_allowed: bool,
    call_slot_allowed: bool,
    shortcut_bindings: HashSet<String>,
    /// REQ-509: binding/state name -> dotted persist key from `persist("...")`.
    persist_bindings: HashMap<String, String>,
}

#[path = "parser/part01.rs"]
mod part01;
#[path = "parser/part02.rs"]
mod part02;

// Pure compile-time bridges to the DSL front-end models. Declared here so
// both the import expander (compile.rs) and the slot lowering (lower/) can
// reach them without widening their module surface.
#[path = "component_slots.rs"]
pub(crate) mod component_slots;
#[path = "module_graph.rs"]
pub(crate) mod module_graph;

#[cfg(test)]
pub(super) fn parse(source_name: String, source: &str) -> Result<AmeRuntime, Diagnostic> {
    parse_with_edition(source_name, source, super::AmeEdition::Legacy)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ExternalTranslations {
    pub(crate) locale_binding: Option<String>,
    pub(crate) literal_locale: Option<String>,
    pub(crate) fallback_locale: Option<String>,
    pub(crate) catalogs: HashMap<String, HashMap<String, TranslationEntry>>,
}

pub(super) fn parse_with_edition(
    source_name: String,
    source: &str,
    edition: super::AmeEdition,
) -> Result<AmeRuntime, Diagnostic> {
    parse_with_edition_and_translations(source_name, source, edition, None)
}

pub(crate) fn parse_with_edition_and_translations(
    source_name: String,
    source: &str,
    edition: super::AmeEdition,
    external_translations: Option<&ExternalTranslations>,
) -> Result<AmeRuntime, Diagnostic> {
    let tokens = Lexer::new(&source_name, source).lex()?;
    Parser::new(source_name, tokens).parse_with_translations(edition, external_translations)
}

pub(crate) fn parse_external_translations_ame(
    source_name: String,
    source: &str,
) -> Result<ExternalTranslations, Diagnostic> {
    let tokens = Lexer::new(&source_name, source).lex()?;
    let mut parser = Parser::new(source_name, tokens);
    if parser.at_keyword("app") {
        while parser.current().kind != TokenKind::Eof && !parser.at_keyword("translations") {
            parser.advance();
        }
        if !parser.at_keyword("translations") {
            return Err(parser.error_here("expected a `translations` block"));
        }
    }
    parser.expect_keyword("translations")?;
    let (locale_binding, literal_locale, fallback_locale, catalogs) =
        parser.parse_translations_block()?;
    Ok(ExternalTranslations {
        locale_binding,
        literal_locale,
        fallback_locale: Some(fallback_locale),
        catalogs,
    })
}

#[cfg(test)]
#[path = "parser/tests.rs"]
mod tests;

#[cfg(test)]
mod zoom_lod_reserved_name_tests {
    use super::*;

    #[test]
    fn zoom_lod_is_a_reserved_builtin_name() {
        assert!(reserved_widget_name("ZoomLod"));
        assert!(!reserved_widget_name("ZoomLodView"));
    }
}

#[cfg(test)]
mod dock_keyword_tests {
    use super::*;

    #[test]
    fn declarative_dock_keywords_are_reserved_builtin_names() {
        for name in ["DockWorkspace", "DockSplit", "DockTabs", "DockPane"] {
            assert!(
                reserved_widget_name(name),
                "{name} must be a reserved widget"
            );
        }
        assert!(!reserved_widget_name("DockWorkspaceView"));
    }
}
