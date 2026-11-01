//! Familiar, composable constructors for the Ame view tree.

use super::*;

#[allow(non_snake_case)]
pub fn VStack(children: impl IntoIterator<Item = View>) -> View {
    View::VStack(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn HStack(children: impl IntoIterator<Item = View>) -> View {
    View::HStack(children.into_iter().collect())
}

/// Paints children on top of one another; later children appear above earlier ones.
#[allow(non_snake_case)]
pub fn ZStack(children: impl IntoIterator<Item = View>) -> View {
    View::ZStack(children.into_iter().collect())
}

/// Positions a child relative to its nearest `ZStack` using logical-pixel offsets.
#[allow(non_snake_case)]
pub fn Positioned(
    top: Option<i32>,
    right: Option<i32>,
    bottom: Option<i32>,
    left: Option<i32>,
    child: View,
) -> View {
    View::Positioned {
        top,
        right,
        bottom,
        left,
        width: None,
        height: None,
        animation: None,
        child: Box::new(child),
    }
}

/// Visually offsets a child while leaving its original layout slot in place.
#[allow(non_snake_case)]
pub fn Offset(x: i32, y: i32, child: View) -> View {
    child.offset(x, y)
}

#[allow(non_snake_case)]
pub fn SplitPane(axis: StackAxis, ratio: f32, first: View, second: View) -> View {
    SplitPaneView::new(axis, ratio, first, second).into()
}

#[allow(non_snake_case)]
pub fn Center(children: impl IntoIterator<Item = View>) -> View {
    View::Center(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn Card(children: impl IntoIterator<Item = View>) -> View {
    View::Card(children.into_iter().collect())
}

/// Creates a card whose background, border, and corner radius can be styled
/// independently. Unspecified fields retain the regular themed card value.
pub fn styled_card(children: impl IntoIterator<Item = View>, style: CardStyle) -> View {
    View::CardStyled {
        children: children.into_iter().collect(),
        style,
    }
}

/// Expands along its parent stack's main axis to push neighboring content apart.
#[allow(non_snake_case)]
pub fn Spacer() -> View {
    View::Spacer
}

/// Constrains a child to the available width up to a maximum logical-pixel width.
#[allow(non_snake_case)]
pub fn MaxWidth(width: u32, child: View) -> View {
    child.max_width(width)
}

/// Shares remaining stack space in proportion to this weight (1–64).
#[allow(non_snake_case)]
pub fn Grow(weight: u32, child: View) -> View {
    child.grow(weight)
}

#[allow(non_snake_case)]
pub fn ScrollView(height: u32, children: impl IntoIterator<Item = View>) -> View {
    View::ScrollView {
        height,
        follow_bottom: false,
        scroll_to: None,
        id: None,
        children: children.into_iter().collect(),
    }
}

/// Builds a vertical scroll view addressable through [`crate::app::ScrollController`].
pub fn scroll_view_with_id(
    height: u32,
    id: impl Into<String>,
    children: impl IntoIterator<Item = View>,
) -> View {
    View::ScrollView {
        height,
        follow_bottom: false,
        scroll_to: None,
        id: Some(id.into()),
        children: children.into_iter().collect(),
    }
}

/// Builds a vertical scroll view that can follow new content and accept
/// one-shot offset requests. `scroll_to == -1` requests the current bottom;
/// any non-negative value requests a logical-pixel offset. Change the request
/// value to issue another command.
pub fn controlled_scroll_view(
    height: u32,
    follow_bottom: bool,
    scroll_to: Option<i64>,
    children: impl IntoIterator<Item = View>,
) -> View {
    View::ScrollView {
        height,
        follow_bottom,
        scroll_to,
        id: None,
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn HorizontalScrollView(width: u32, children: impl IntoIterator<Item = View>) -> View {
    horizontal_scroll_view(width, None::<String>, children)
}

/// Builds a horizontal scroll view with an optional identity for `SyncScroll`.
pub fn horizontal_scroll_view(
    width: u32,
    id: Option<String>,
    children: impl IntoIterator<Item = View>,
) -> View {
    View::HorizontalScrollView {
        width,
        id,
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn Text(text: impl ToString) -> View {
    View::Text(text.to_string())
}

/// Renders a label whose contents can be selected with the pointer and copied.
#[allow(non_snake_case)]
pub fn SelectableText(text: impl ToString) -> View {
    View::SelectableText(text.to_string())
}

#[allow(non_snake_case)]
pub fn Title(text: impl ToString) -> View {
    View::Title(text.to_string())
}

#[allow(non_snake_case)]
pub fn Caption(text: impl ToString) -> View {
    View::Caption(text.to_string())
}

/// Builds a labeled field and places its current validation message below it.
/// Rebuild this view after updating the corresponding `FormState` field.
#[allow(non_snake_case)]
pub fn FormField(
    label: impl ToString,
    child: impl Into<View>,
    state: &crate::form::FormFieldState,
) -> View {
    let mut children = vec![Text(label), child.into()];
    if state.should_show_error
        && let Some(error) = &state.error
    {
        children.push(Caption(error));
    }
    View::Stack {
        axis: StackAxis::Vertical,
        spacing: 4,
        children,
    }
}

/// Displays a non-interactive progress indicator. Values are clamped to 0–100.
#[allow(non_snake_case)]
pub fn ProgressBar(percent: u8) -> View {
    View::ProgressBar(percent.min(100))
}

/// A controlled floating-point slider. Values and bounds are normalized at build time.
#[allow(non_snake_case)]
pub fn Slider(value: f32, range: std::ops::RangeInclusive<f32>) -> SliderView {
    SliderView::new(value, *range.start(), *range.end())
}

/// A compact numeric editor paired with a drag slider. Text is accepted when
/// it parses as a finite `f32`; values are clamped to the supplied range.
#[allow(non_snake_case)]
pub fn DragValue(value: f32, range: std::ops::RangeInclusive<f32>) -> DragValueView {
    DragValueView::new(value, *range.start(), *range.end())
}

/// Displays SVG markup at a fixed logical-pixel size.
#[allow(non_snake_case)]
pub fn Svg(source: impl Into<String>, width: u32, height: u32) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
    }
}

/// Creates a crisp icon from Ame's built-in SVG icon set.
///
/// The resulting tree contains an ordinary SVG node, so the icon remains
/// portable through the shared view-tree format.
#[allow(non_snake_case)]
pub fn Icon(name: &str, size: u32) -> Result<View, String> {
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source =
        crate::icons::svg(name, size).ok_or_else(|| format!("unknown Ame icon `{name}`"))?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
    })
}

/// Creates a crisp built-in vector icon with a custom stroke width.
#[allow(non_snake_case)]
pub fn IconWithStroke(name: &str, size: u32, stroke_width: f32) -> Result<View, String> {
    if !(crate::icons::MIN_STROKE_WIDTH..=crate::icons::MAX_STROKE_WIDTH).contains(&stroke_width) {
        return Err("icon stroke width must be between 0.5 and 4.0".to_owned());
    }
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source = crate::icons::svg_with_stroke(name, size, stroke_width)
        .ok_or_else(|| format!("unknown Ame icon `{name}`"))?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
    })
}

/// Displays SVG markup with an explicit aspect-ratio fitting mode.
#[allow(non_snake_case)]
pub fn SvgWithFit(source: impl Into<String>, width: u32, height: u32, fit: ImageFit) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit,
    }
}

/// Displays an embedded PNG, JPEG, or WebP data URI at a fixed logical-pixel size.
#[allow(non_snake_case)]
pub fn Image(source: impl Into<String>, width: u32, height: u32) -> View {
    View::Image {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
    }
}

/// Displays a raster image with an explicit aspect-ratio fitting mode.
#[allow(non_snake_case)]
pub fn ImageWithFit(source: impl Into<String>, width: u32, height: u32, fit: ImageFit) -> View {
    View::Image {
        source: source.into(),
        width,
        height,
        fit,
    }
}

/// Displays app-managed image data by stable asset ID and revision.
#[allow(non_snake_case)]
pub fn AssetImageWithFit(
    asset_id: impl Into<String>,
    revision: u64,
    width: u32,
    height: u32,
    fit: ImageFit,
) -> View {
    View::AssetImage {
        asset_id: asset_id.into(),
        revision,
        width,
        height,
        fit,
    }
}

#[allow(non_snake_case)]
pub fn Button(label: impl Into<String>) -> ButtonView {
    ButtonView::new(label)
}

/// Displays a controlled, keyboard-focusable checkbox with a change callback.
#[allow(non_snake_case)]
pub fn Checkbox(label: impl Into<String>, checked: bool) -> CheckboxView {
    CheckboxView::new(label, checked)
}

#[allow(non_snake_case)]
pub fn TextField(value: impl ToString, placeholder: impl Into<String>) -> TextFieldView {
    TextFieldView::new(value.to_string(), placeholder)
}

/// Displays a controlled, multiline text editor. Enter inserts a line break;
/// Command/Control+Enter submits when a submit action is configured.
#[allow(non_snake_case)]
pub fn TextArea(value: impl ToString, placeholder: impl Into<String>) -> TextAreaView {
    TextAreaView::new(value.to_string(), placeholder)
}
