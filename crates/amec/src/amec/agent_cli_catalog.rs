/// Mirrors `ame_ui::lang::parser::RESERVED_WIDGET_NAMES` (the authoritative
/// builtin keyword set). Kept here as a data table so the CLI needs no changes
/// to the language crate; keep the two lists in sync when adding widgets.
pub(super) const WIDGET_NAMES: &[&str] = &[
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
    "AutoHide",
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
    "DeckSwitcher",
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
    "NamedGrid",
    "NativeSurface",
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

/// Widgets whose positional/named argument order is stable enough to publish.
/// `args` is the declaration order; `children: true` means a `{ ... }` block.
pub(super) const WIDGET_SIGNATURES: &[(&str, &[&str], bool)] = &[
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
pub(super) const MODIFIERS: &[&str] = &[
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
    "snap_to_children",
    "snap_to_others",
    "marquee",
    "nudge",
    "scroll_driven",
    "caret_motion_duration",
    "scroll_fling",
];

/// Keys accepted inside a `theme { ... }` declaration.
pub(super) const THEME_KEYS: &[&str] = &[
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
    "secondary_button",
    "secondary_button_hover",
    "secondary_button_pressed",
    "secondary_button_text",
    "destructive_button",
    "destructive_button_hover",
    "destructive_button_pressed",
    "destructive_text",
    "disabled_button",
    "disabled_text",
    "ime_underline",
];

/// Keys accepted by `accessibility { ... }` and `.accessibility(...)`.
pub(super) const ACCESSIBILITY_KEYS: &[&str] = &[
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn assert_unique_non_empty(name: &str, items: &[&str]) {
        assert!(!items.is_empty(), "{name} should not be empty");
        let mut seen = HashSet::new();
        for item in items {
            assert!(!item.is_empty(), "{name} contains an empty entry");
            assert!(
                seen.insert(*item),
                "{name} contains duplicate entry `{item}`"
            );
        }
    }

    #[test]
    fn catalog_tables_have_no_empty_or_duplicate_entries() {
        assert_unique_non_empty("WIDGET_NAMES", WIDGET_NAMES);
        assert_unique_non_empty("MODIFIERS", MODIFIERS);
        assert_unique_non_empty("THEME_KEYS", THEME_KEYS);
        assert_unique_non_empty("ACCESSIBILITY_KEYS", ACCESSIBILITY_KEYS);
    }

    #[test]
    fn widget_signatures_reference_known_widgets() {
        let widgets: HashSet<&str> = WIDGET_NAMES.iter().copied().collect();
        let mut seen_sigs = HashSet::new();
        for (name, args, _) in WIDGET_SIGNATURES {
            assert!(
                widgets.contains(name),
                "WIDGET_SIGNATURES references unknown widget `{name}`"
            );
            assert!(
                seen_sigs.insert(*name),
                "duplicate signature for widget `{name}`"
            );
            for arg in *args {
                assert!(!arg.is_empty(), "empty arg name in signature for `{name}`");
            }
        }
    }

    #[test]
    fn catalog_publishes_feel_modifiers() {
        for modifier in [
            "snap_to_children",
            "snap_to_others",
            "marquee",
            "nudge",
            "scroll_driven",
            "caret_motion_duration",
            "scroll_fling",
        ] {
            assert!(
                MODIFIERS.contains(&modifier),
                "missing feel modifier `{modifier}`"
            );
        }
    }

    #[test]
    fn catalog_lists_all_builtin_widgets_and_theme_tokens() {
        for widget in ["NamedGrid", "SvgAsset"] {
            assert!(WIDGET_NAMES.contains(&widget), "missing widget `{widget}`");
        }
        for token in [
            "secondary_button",
            "destructive_button",
            "disabled_text",
            "ime_underline",
        ] {
            assert!(THEME_KEYS.contains(&token), "missing theme token `{token}`");
        }
    }
}
