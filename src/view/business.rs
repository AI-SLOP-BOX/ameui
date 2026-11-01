//! Composable controls commonly used in desktop business applications.

use super::*;
use unicode_segmentation::UnicodeSegmentation;

/// A wrapping rich-text composition that can interleave styled text atoms and
/// ordinary interactive views. Text is broken into words (or graphemes for
/// scripts without spaces) so the Wrap layout can move items to the next line.
#[derive(Default)]
pub struct RichTextBuilder {
    children: Vec<View>,
    item_spacing: u32,
    line_spacing: u32,
}

impl RichTextBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn text(self, text: impl AsRef<str>) -> Self {
        self.span(TextSpan {
            text: text.as_ref().to_owned(),
            style: TextSpanStyle::Plain,
            target: None,
        })
    }

    /// Adds styled text. Link spans retain the normal Markdown hit target.
    pub fn span(mut self, span: TextSpan) -> Self {
        for atom in rich_text_atoms(&span.text) {
            self.children.push(View::Markdown(vec![TextSpan {
                text: atom.to_owned(),
                style: span.style,
                target: span.target.clone(),
            }]));
        }
        self
    }

    /// Inserts any view into the wrapping flow, including buttons and images.
    pub fn view(mut self, view: impl Into<View>) -> Self {
        self.children.push(view.into());
        self
    }

    pub fn spacing(mut self, item_spacing: u32, line_spacing: u32) -> Self {
        self.item_spacing = item_spacing.min(32_768);
        self.line_spacing = line_spacing.min(32_768);
        self
    }

    pub fn into_view(self) -> View {
        View::accessible(
            View::Wrap {
                item_spacing: self.item_spacing,
                line_spacing: self.line_spacing,
                children: self.children,
            },
            AccessibilityRole::Group,
            "Rich text",
        )
    }
}

fn rich_text_atoms(text: &str) -> Vec<&str> {
    let graphemes = text.grapheme_indices(true).collect::<Vec<_>>();
    let mut atoms = Vec::new();
    let mut run_start = None;
    let mut run_whitespace = false;
    let mut run_ascii_word = false;
    for (index, (byte_index, grapheme)) in graphemes.iter().copied().enumerate() {
        let whitespace = grapheme.chars().all(char::is_whitespace);
        let ascii_word = grapheme.is_ascii()
            && grapheme
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "-'’".contains(character));
        let compatible = run_start.is_some()
            && ((whitespace && run_whitespace) || (!whitespace && ascii_word && run_ascii_word));
        if !compatible {
            if let Some(start) = run_start.replace(byte_index) {
                let end = byte_index;
                atoms.push(&text[start..end]);
            }
            run_whitespace = whitespace;
            run_ascii_word = ascii_word && !whitespace;
            if !whitespace && !ascii_word {
                let end = graphemes
                    .get(index + 1)
                    .map_or(text.len(), |(next, _)| *next);
                atoms.push(&text[byte_index..end]);
                run_start = None;
            }
        }
    }
    if let Some(start) = run_start {
        atoms.push(&text[start..]);
    }
    atoms
}

/// Adds a compact status/count badge beside the upper trailing edge of a view.
#[allow(non_snake_case)]
pub fn Badge(child: impl Into<View>, label: impl ToString) -> View {
    let label = label.to_string();
    let badge = View::accessible(
        View::Material {
            spec: MaterialSpec {
                kind: MaterialKind::LiquidGlass,
                tint: Some([1.0, 0.43, 0.18, 0.94]),
                radius: 13.0,
                ..MaterialSpec::default()
            },
            child: Box::new(View::Frame {
                width: None,
                height: Some(26),
                child: Box::new(View::Center(vec![View::Text(label.clone())])),
            }),
        },
        AccessibilityRole::Status,
        label,
    );
    // Keep the status pill in normal layout flow beside the wrapped control.
    // A positioned overlay can land on a button's trailing label because the
    // child's outer bounds include its text; reserving its own width guarantees
    // the badge never obscures interactive content at any font size. Shift it
    // toward the child's upper corner while keeping a small horizontal gap.
    View::HStack(vec![child.into(), badge.offset(-6, -5)])
}

/// Builds an inline status chip that participates in normal row and table-cell layout.
///
/// This is intentionally separate from [`Badge`], whose label is positioned as
/// an overlay on another view and therefore is not suitable as a standalone tag.
#[allow(non_snake_case)]
pub fn Chip(label: impl ToString) -> View {
    let label = label.to_string();
    View::accessible(
        View::Material {
            spec: MaterialSpec {
                kind: MaterialKind::LiquidGlass,
                tint: Some([0.42, 0.48, 0.56, 0.22]),
                radius: 10.0,
                ..MaterialSpec::default()
            },
            child: Box::new(View::Frame {
                width: None,
                height: Some(26),
                child: Box::new(View::Center(vec![View::Text(label.clone())])),
            }),
        },
        AccessibilityRole::Status,
        label,
    )
}

/// Builds a compact, keyboard-accessible star rating control.
///
/// Activating a star emits `action_id` with that star's one-based rating as its
/// string payload. The host should update `value` and rebuild the view to show
/// the new selection. `value == 0` represents no rating; `max` is clamped to
/// 1–10 so malformed configuration cannot create an unbounded widget tree.
#[allow(non_snake_case)]
pub fn Rating(value: u8, max: u8, action_id: impl Into<String>) -> View {
    let max = max.clamp(1, 10);
    let value = value.min(max);
    let action_id = action_id.into();
    let stars = (1..=max)
        .map(|rating| {
            let selected = rating <= value;
            let symbol = if selected { "★" } else { "☆" };
            let description = if selected {
                format!("Rate {rating} of {max} stars; current rating")
            } else {
                format!("Rate {rating} of {max} stars")
            };
            let button = ButtonView::new(symbol)
                .small()
                .action_id(action_id.clone())
                .action_value(rating.to_string())
                .tooltip(description.clone());
            let button = if selected {
                button.primary()
            } else {
                button.secondary()
            };
            View::accessible(View::Button(button), AccessibilityRole::Button, description)
        })
        .collect();
    View::accessible(View::HStack(stars), AccessibilityRole::Group, "Rating")
}

/// Builds a reusable artwork/document card with a ratio-constrained preview,
/// title, and a caller-composed metadata row.
///
/// Pass an `Image`, `AssetImage`, canvas preview, or any other view as
/// `artwork`. The preview slot can be composed in ordinary `Grid` or
/// `AdaptiveGrid` layouts. Use an `HStack` of captions and chips for metadata.
#[allow(non_snake_case)]
pub fn ArtworkCard(
    artwork: impl Into<View>,
    title: impl Into<String>,
    metadata: impl Into<View>,
    aspect_ratio: f32,
) -> View {
    let title = title.into();
    let metadata = metadata.into();
    let ratio = if aspect_ratio.is_finite() && (0.01..=100.0).contains(&aspect_ratio) {
        aspect_ratio
    } else {
        // Metadata may be untrusted; keep the composition valid and square.
        1.0
    };
    View::accessible(
        View::Card(vec![View::VStack(vec![
            artwork.into().aspect_ratio(ratio),
            View::Title(title.clone()),
            metadata,
        ])]),
        AccessibilityRole::Group,
        title,
    )
}

/// Builds a controlled integer stepper. Button actions carry the next value as
/// their payload, so the host remains the source of truth for the displayed value.
#[allow(non_snake_case)]
pub fn Stepper(value: i64, min: i64, max: i64, step: i64, action_id: impl Into<String>) -> View {
    let action_id = action_id.into();
    let min = min.min(max);
    let max = max.max(min);
    let value = value.clamp(min, max);
    let step = step.max(1);
    let previous = value.saturating_sub(step).max(min);
    let next = value.saturating_add(step).min(max);
    View::accessible(
        View::HStack(vec![
            stepper_button("−", previous, value == min, &action_id),
            stepper_editor(value, &action_id),
            stepper_button("+", next, value == max, &action_id),
        ]),
        AccessibilityRole::Group,
        format!("Stepper, {value}"),
    )
}

/// Builds a controlled integer spin box with direct entry and bounded step
/// buttons. Text edits publish the typed string; arrow buttons publish a
/// clamped integer string so the host remains the source of truth.
#[allow(non_snake_case)]
pub fn SpinBox(value: i64, min: i64, max: i64, step: i64, action_id: impl Into<String>) -> View {
    let action_id = action_id.into();
    let min = min.min(max);
    let max = max.max(min);
    let value = value.clamp(min, max);
    let step = step.max(1);
    let previous = value.saturating_sub(step).max(min);
    let next = value.saturating_add(step).min(max);
    View::accessible(
        View::HStack(vec![
            stepper_button("−", previous, value == min, &action_id),
            stepper_editor(value, &action_id),
            stepper_button("+", next, value == max, &action_id),
        ]),
        AccessibilityRole::Group,
        format!("Spin box, {value}"),
    )
}

fn stepper_button(label: &str, target: i64, disabled: bool, action_id: &str) -> View {
    // A fixed, filled target keeps the glyph centered and the control usable
    // when it sits beside a narrow numeric editor.
    View::Frame {
        width: Some(36),
        height: Some(36),
        child: Box::new(View::Button(
            ButtonView::new(label)
                .large()
                .secondary()
                .disabled(disabled)
                .action_id(action_id)
                .action_value(target.to_string()),
        )),
    }
}

fn stepper_editor(value: i64, action_id: &str) -> View {
    // Match the button height and leave enough width for typical numeric values.
    View::Frame {
        width: Some(88),
        height: Some(36),
        child: Box::new(View::TextField(
            TextFieldView::new(value.to_string(), "").change_action_id(action_id),
        )),
    }
}

/// An option shown by [`SegmentedControl`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmentedOption {
    pub key: String,
    pub label: String,
}

impl SegmentedOption {
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
        }
    }
}

/// Builds a controlled, single-selection segmented control.
///
/// Each segment uses Ame's selection interaction and selected-state paint, so
/// input, accessibility, and appearance stay aligned. The host updates
/// `selected` from the resulting group/key action; animated indicator travel
/// is not yet provided by this composition.
#[allow(non_snake_case)]
pub fn SegmentedControl(
    options: impl IntoIterator<Item = SegmentedOption>,
    group: impl Into<String>,
    selected: impl AsRef<str>,
    action_id: impl Into<String>,
) -> View {
    let group = group.into();
    let selected = selected.as_ref();
    let action_id = action_id.into();
    let segments = options
        .into_iter()
        .map(|option| {
            View::selection_item(
                View::Text(option.label).padding(8),
                &group,
                option.key.clone(),
                &action_id,
                option.key == selected,
            )
        })
        .collect();
    View::accessible(
        View::HStack(segments),
        AccessibilityRole::Group,
        "Segmented control",
    )
}

/// Builds a fixed-size accessible loading placeholder.
///
/// The card uses the active theme's surface fill. A moving shimmer overlay is
/// intentionally not implied; the current renderer does not yet expose a
/// repeating gradient animation primitive.
#[allow(non_snake_case)]
pub fn Skeleton(width: u32, height: u32) -> View {
    View::accessible(
        View::Card(vec![View::Spacer]).frame(Some(width.max(1)), Some(height.max(1))),
        AccessibilityRole::Status,
        "Loading",
    )
}

/// One breadcrumb destination. `target` is returned as the button action value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbItem {
    pub label: String,
    pub target: String,
}

impl BreadcrumbItem {
    pub fn new(label: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            target: target.into(),
        }
    }
}

/// Builds a breadcrumb trail. Earlier entries are navigable; the last is the
/// current location and is rendered as non-interactive text.
#[allow(non_snake_case)]
pub fn Breadcrumb(
    items: impl IntoIterator<Item = BreadcrumbItem>,
    action_id: impl Into<String>,
) -> View {
    let items = items.into_iter().collect::<Vec<_>>();
    let action_id = action_id.into();
    let last = items.len().saturating_sub(1);
    let mut children = Vec::with_capacity(items.len().saturating_mul(2));
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            children.push(View::Caption("/".to_owned()));
        }
        if index == last {
            children.push(View::Text(item.label));
        } else {
            children.push(View::Button(
                ButtonView::new(item.label)
                    .small()
                    .ghost()
                    .action_id(&action_id)
                    .action_value(item.target),
            ));
        }
    }
    View::accessible(
        View::HStack(children),
        AccessibilityRole::Group,
        "Breadcrumb",
    )
}

/// Builds an accessible external-file drop zone with a visible outline while
/// a compatible file is dragged over it. `accepts` uses Ame's file categories;
/// an empty list accepts every file, matching `View::drop_target` semantics.
#[allow(non_snake_case)]
pub fn FileDropZone(
    action_id: impl Into<String>,
    accepts: impl IntoIterator<Item = DropAccept>,
    child: impl Into<View>,
) -> View {
    View::accessible(
        View::drop_target_with_options(
            action_id,
            accepts.into_iter().collect(),
            DropPreview::Outline,
            child.into(),
        ),
        AccessibilityRole::Group,
        "File drop zone",
    )
}

/// Builds compact, one-based pagination with at most five numbered pages.
/// Action payloads are one-based page numbers; out-of-range inputs are clamped.
#[allow(non_snake_case)]
pub fn Pagination(current_page: u32, page_count: u32, action_id: impl Into<String>) -> View {
    if page_count == 0 {
        return View::HStack(Vec::new());
    }
    let action_id = action_id.into();
    let current = current_page.clamp(1, page_count);
    let mut start = current.saturating_sub(2).max(1);
    let end = start.saturating_add(4).min(page_count);
    start = end.saturating_sub(4).max(1);
    let mut children = Vec::with_capacity(7);
    let fixed_target = |button| View::Frame {
        width: Some(32),
        height: Some(32),
        child: Box::new(View::Button(button)),
    };
    // Equal fixed hit targets keep the single-digit labels and arrow glyphs
    // centered, regardless of the button's compact intrinsic text width.
    children.push(fixed_target(
        ButtonView::new("‹")
            .small()
            .ghost()
            .disabled(current == 1)
            .action_id(&action_id)
            .action_value(current.saturating_sub(1).to_string()),
    ));
    for page in start..=end {
        let button = ButtonView::new(page.to_string())
            .small()
            .action_id(&action_id)
            .action_value(page.to_string());
        children.push(fixed_target(if page == current {
            button.primary()
        } else {
            button.ghost()
        }));
    }
    children.push(fixed_target(
        ButtonView::new("›")
            .small()
            .ghost()
            .disabled(current == page_count)
            .action_id(action_id)
            .action_value(current.saturating_add(1).to_string()),
    ));
    View::accessible(
        View::HStack(children),
        AccessibilityRole::Group,
        format!("Page {current} of {page_count}"),
    )
}

/// Builds a controlled, accessible disclosure section.
///
/// The caller owns `expanded` and updates it from the button action value.
/// Keeping this controlled avoids hidden local state that would reset when
/// the surrounding view is rebuilt.
#[allow(non_snake_case)]
pub fn CollapsibleSection(
    title: impl Into<String>,
    expanded: bool,
    action_id: impl Into<String>,
    child: impl Into<View>,
) -> View {
    let title = title.into();
    let toggle_value = (!expanded).to_string();
    // Keep the disclosure state on a named button node so ViewTree validation
    // and screen readers both see a complete, actionable accessibility record.
    let header = View::accessible(
        View::Button(
            ButtonView::new(format!("{}  {title}", if expanded { "▾" } else { "▸" }))
                .small()
                .ghost()
                .action_id(action_id)
                .action_value(toggle_value),
        ),
        AccessibilityRole::Button,
        title.clone(),
    )
    .with_accessibility_expanded(expanded);
    let content = if expanded { child.into() } else { View::Spacer };
    View::accessible(
        View::VStack(vec![header, content]),
        AccessibilityRole::Group,
        title,
    )
    .with_accessibility_expanded(expanded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buttons(view: &View, output: &mut Vec<(String, bool)>) {
        match view {
            View::Button(button) => output.push((
                button.action_value.clone().unwrap_or_default(),
                button.disabled,
            )),
            View::Accessible { child, .. }
            | View::Positioned { child, .. }
            | View::Padding { child, .. }
            | View::Frame { child, .. } => buttons(child, output),
            View::HStack(children) | View::VStack(children) | View::ZStack(children) => {
                for child in children {
                    buttons(child, output);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn stepper_clamps_value_and_emits_bounded_targets() {
        let view = Stepper(100, 0, 10, 2, "set-level");
        let View::Accessible { child, .. } = &view else {
            panic!("stepper should expose group semantics");
        };
        let View::HStack(children) = child.as_ref() else {
            panic!("stepper should arrange button, editor, button");
        };
        assert!(matches!(
            &children[1],
            View::Frame { width: Some(88), height: Some(36), child }
                if matches!(child.as_ref(), View::TextField(field)
                    if field.value == "10" && field.change_action_id.as_deref() == Some("set-level"))
        ));
        for button in [&children[0], &children[2]] {
            assert!(matches!(
                button,
                View::Frame { width: Some(36), height: Some(36), child }
                    if matches!(child.as_ref(), View::Button(button)
                        if button.tone == ButtonTone::Secondary && button.size == ButtonSize::Large)
            ));
        }
        let mut actions = Vec::new();
        buttons(&view, &mut actions);
        assert_eq!(actions, [("8".to_owned(), false), ("10".to_owned(), true)]);
    }

    #[test]
    fn spin_box_clamps_display_and_step_actions_to_bounds() {
        let view = SpinBox(99, 0, 10, 3, "set-count");
        let View::Accessible { child, properties } = view else {
            panic!("spin box should expose group semantics");
        };
        assert_eq!(properties.role, Some(AccessibilityRole::Group));
        let View::HStack(children) = *child else {
            panic!("spin box should arrange decrement, value, and increment");
        };
        assert!(matches!(
            &children[1],
            View::Frame { width: Some(88), height: Some(36), child }
                if matches!(child.as_ref(), View::TextField(field)
                    if field.value == "10" && field.change_action_id.as_deref() == Some("set-count"))
        ));
        let mut actions = Vec::new();
        buttons(&View::HStack(children), &mut actions);
        assert_eq!(actions, [("7".to_owned(), false), ("10".to_owned(), true)]);
    }

    #[test]
    fn segmented_control_marks_only_the_controlled_option_selected() {
        let view = SegmentedControl(
            [
                SegmentedOption::new("list", "List"),
                SegmentedOption::new("grid", "Grid"),
            ],
            "view-mode",
            "grid",
            "choose-mode",
        );
        let View::Accessible { child, properties } = view else {
            panic!("segmented control should expose group semantics");
        };
        assert_eq!(properties.role, Some(AccessibilityRole::Group));
        let View::HStack(segments) = *child else {
            panic!("segments should be arranged horizontally");
        };
        assert!(
            matches!(&segments[0], View::SelectionItem { group, key, action_id, selected: false, .. }
            if group == "view-mode" && key == "list" && action_id == "choose-mode")
        );
        assert!(
            matches!(&segments[1], View::SelectionItem { group, key, action_id, selected: true, .. }
            if group == "view-mode" && key == "grid" && action_id == "choose-mode")
        );
    }

    #[test]
    fn skeleton_has_nonzero_fixed_dimensions_and_loading_semantics() {
        let view = Skeleton(0, 24);
        let View::Accessible { child, properties } = view else {
            panic!("skeleton should announce its loading state");
        };
        assert_eq!(properties.role, Some(AccessibilityRole::Status));
        assert_eq!(properties.name.as_deref(), Some("Loading"));
        assert!(matches!(
            *child,
            View::Frame {
                width: Some(1),
                height: Some(24),
                ..
            }
        ));
    }

    #[test]
    fn pagination_is_bounded_and_disables_edges() {
        let view = Pagination(1, 100, "change-page");
        let mut actions = Vec::new();
        buttons(&view, &mut actions);
        assert_eq!(actions.len(), 7);
        assert_eq!(actions[0], ("0".to_owned(), true));
        assert_eq!(actions[1].0, "1");
        assert_eq!(actions[6], ("2".to_owned(), false));
        let View::Accessible { child, .. } = view else {
            panic!("pagination should expose group semantics");
        };
        let View::HStack(items) = *child else {
            panic!("pagination controls should remain in a horizontal row");
        };
        assert!(items.iter().all(|item| matches!(
            item,
            View::Frame {
                width: Some(32),
                height: Some(32),
                ..
            }
        )));
    }

    #[test]
    fn breadcrumb_leaves_current_location_non_interactive() {
        let view = Breadcrumb(
            [
                BreadcrumbItem::new("Home", "/"),
                BreadcrumbItem::new("Files", "/files"),
            ],
            "navigate",
        );
        let mut actions = Vec::new();
        buttons(&view, &mut actions);
        assert_eq!(actions, [("/".to_owned(), false)]);
    }

    #[test]
    fn file_drop_zone_uses_category_filter_and_outline_feedback() {
        let view = FileDropZone(
            "open-media",
            [DropAccept::Image, DropAccept::Video],
            View::Text("Drop an image or video".to_owned()),
        );
        let View::Accessible { child, properties } = view else {
            panic!("drop zone should expose group semantics");
        };
        assert_eq!(properties.role, Some(AccessibilityRole::Group));
        let View::DropTarget {
            action_id,
            accepts,
            preview,
            ..
        } = *child
        else {
            panic!("drop zone should use the native file-drop target");
        };
        assert_eq!(action_id, "open-media");
        assert_eq!(accepts, [DropAccept::Image, DropAccept::Video]);
        assert_eq!(preview, DropPreview::Outline);
    }

    #[test]
    fn form_field_respects_submit_error_visibility() {
        let state = crate::form::FormFieldState {
            value: String::new(),
            initial_value: String::new(),
            error: Some("Required".to_owned()),
            is_dirty: false,
            is_touched: true,
            is_validated: true,
            is_validating: false,
            should_show_error: false,
        };
        let hidden = FormField("Name", View::TextField(TextFieldView::new("", "")), &state);
        let View::Stack { children, .. } = hidden else {
            panic!("form field should be a labeled stack");
        };
        assert_eq!(
            children.len(),
            2,
            "hidden error should not take layout space"
        );

        let visible_state = crate::form::FormFieldState {
            should_show_error: true,
            ..state
        };
        let visible = FormField(
            "Name",
            View::TextField(TextFieldView::new("", "")),
            &visible_state,
        );
        let View::Stack { children, .. } = visible else {
            panic!("form field should be a labeled stack");
        };
        assert!(matches!(children.last(), Some(View::Caption(message)) if message == "Required"));
    }

    #[test]
    fn collapsible_section_exposes_controlled_toggle_and_expanded_semantics() {
        let view = CollapsibleSection(
            "Advanced",
            false,
            "toggle-advanced",
            View::Text("Details".into()),
        );
        let View::Accessible { child, properties } = view else {
            panic!("section should expose group semantics");
        };
        assert_eq!(properties.expanded, Some(false));
        let View::VStack(children) = *child else {
            panic!("section should contain a header and content slot");
        };
        let View::Accessible { child, properties } = &children[0] else {
            panic!("header should expose expanded semantics");
        };
        assert_eq!(properties.expanded, Some(false));
        let View::Button(button) = child.as_ref() else {
            panic!("header should be an actionable button");
        };
        assert_eq!(button.action_id.as_deref(), Some("toggle-advanced"));
        assert_eq!(button.action_value.as_deref(), Some("true"));
        assert!(matches!(children[1], View::Spacer));
    }

    #[test]
    fn rich_text_builder_interleaves_text_atoms_and_interactive_views() {
        assert_eq!(rich_text_atoms("日本語🎧"), ["日", "本", "語", "🎧"]);
        let button = ButtonView::new("open")
            .action_id("open-target")
            .action_value("target");
        let view = RichTextBuilder::new()
            .text("Read this ")
            .view(View::Button(button))
            .span(TextSpan {
                text: " now".to_owned(),
                style: TextSpanStyle::Strong,
                target: None,
            })
            .into_view();
        let View::Accessible { child, .. } = view else {
            panic!("rich text should expose group semantics");
        };
        let View::Wrap { children, .. } = *child else {
            panic!("rich text should use wrapping layout");
        };
        assert_eq!(children.len(), 7);
        assert!(matches!(&children[0], View::Markdown(spans) if spans[0].text == "Read"));
        assert!(matches!(&children[1], View::Markdown(spans) if spans[0].text == " "));
        assert!(matches!(&children[2], View::Markdown(spans) if spans[0].text == "this"));
        assert!(
            matches!(&children[4], View::Button(button) if button.action_id.as_deref() == Some("open-target"))
        );
        assert!(matches!(&children[5], View::Markdown(spans) if spans[0].text == " "));
        assert!(
            matches!(&children[6], View::Markdown(spans) if spans[0].text == "now" && spans[0].style == TextSpanStyle::Strong)
        );
    }
}
