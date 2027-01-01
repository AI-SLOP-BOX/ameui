use super::*;

mod icon_text_row;
mod part01;
mod part02;
mod part03;

pub use icon_text_row::{IconTextRow, IconTextRowIcon, IconTextRowView};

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
    top: Option<u32>,
    right: Option<u32>,
    bottom: Option<u32>,
    left: Option<u32>,
    child: View,
) -> View {
    View::Positioned {
        top,
        right,
        bottom,
        left,
        child: Box::new(child),
    }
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

/// Expands along its parent stack's main axis to push neighboring content apart.
#[allow(non_snake_case)]
pub fn Spacer() -> View {
    View::Spacer
}

/// A full-width horizontal separator line rendered in the theme's border
/// color. The line is visual-only (it carries no layout beyond its 1-logical-
/// pixel height) and intended for separating dashboard sections and table
/// regions in VStack-like containers.
#[allow(non_snake_case)]
pub fn Divider() -> View {
    DividerWithThickness(1)
}

/// Full-width horizontal separator with an explicit thickness in logical pixels.
/// `thickness` is clamped to `1..=16`.
#[allow(non_snake_case)]
pub fn DividerWithThickness(thickness: u32) -> View {
    let thickness = thickness.clamp(1, 16);
    // A visual-only hairline. An empty `View::Card` inherits the card
    // surface/border and paints a rounded box (visible in the Standard
    // settings screen around "Export"); use an explicit borderless fill.
    View::Frame {
        width: None,
        height: Some(thickness),
        animation: None,
        child: Box::new(View::CardStyled {
            children: Vec::new(),
            padding: Some(0),
            spacing: Some(0),
            hover_color: None,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength: None,
            hover_scale: None,
            background_color: Some("#23252a".to_owned()),
            border_color: None,
            radius: Some(0.0),
            corner_radii: None,
            border: Some(false),
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        }),
    }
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
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn HorizontalScrollView(width: u32, children: impl IntoIterator<Item = View>) -> View {
    View::HorizontalScrollView {
        width,
        scroll_to: None,
        children: children.into_iter().collect(),
    }
}

/// Builds a horizontal scroll view that accepts one-shot offset requests.
/// `scroll_to == -1` requests the current right edge; any non-negative value
/// requests a logical-pixel horizontal offset. Change the request value to
/// issue another command.
pub fn controlled_horizontal_scroll_view(
    width: u32,
    scroll_to: Option<i64>,
    children: impl IntoIterator<Item = View>,
) -> View {
    View::HorizontalScrollView {
        width,
        scroll_to,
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

/// Inline multi-color / styled text runs laid out on one flowing paragraph (`REQ-667`).
#[allow(non_snake_case)]
pub fn RichText(spans: impl IntoIterator<Item = TextSpan>) -> View {
    View::Markdown(spans.into_iter().collect())
}

/// Displays a non-interactive progress indicator. Values are clamped to 0–100.
#[allow(non_snake_case)]
pub fn ProgressBar(percent: u8) -> View {
    View::ProgressBar(percent.min(100))
}

/// Creates a compact status badge.
#[allow(non_snake_case)]
pub fn Badge(text: impl Into<String>) -> BadgeView {
    BadgeView::new(text)
}

/// Creates a controlled color picker.
#[allow(non_snake_case)]
pub fn ColorPicker(color: impl Into<String>) -> ColorPickerView {
    ColorPickerView::new(color)
}

/// Creates a controlled pagination control.
#[allow(non_snake_case)]
pub fn Pagination(page: i64, total_pages: i64) -> PaginationView {
    PaginationView::new(page, total_pages)
}

/// Creates a collapsible section.
#[allow(non_snake_case)]
pub fn Accordion(header: impl Into<String>, body: impl Into<View>) -> AccordionView {
    AccordionView::new(header, body)
}

/// Creates a numeric stepper.
#[allow(non_snake_case)]
pub fn Stepper(value: f32, step: f32, min: f32, max: f32) -> StepperView {
    StepperView::new(value, step, min, max)
}

/// Creates a controlled date picker.
#[allow(non_snake_case)]
pub fn DatePicker(date: impl Into<String>) -> DatePickerView {
    DatePickerView::new(date)
}

/// Creates a controlled slider for the supplied inclusive range.
#[allow(non_snake_case)]
pub fn Slider(value: f32, range: std::ops::RangeInclusive<f32>) -> SliderView {
    SliderView::new(value, *range.start(), *range.end())
}

/// Creates a numeric editor with pointer scrubbing for the supplied range.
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
        primary: None,
        secondary: None,
    }
}

/// Displays SVG markup with REQ-458 dynamic duotone colors bound to
/// `currentColor` (`primary`) and `secondaryColor` (`secondary`).
/// Colors are hex values such as `"#57A6FF"`; invalid values are ignored.
#[allow(non_snake_case)]
pub fn SvgWithColors(
    source: impl Into<String>,
    width: u32,
    height: u32,
    primary: Option<&str>,
    secondary: Option<&str>,
) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
        primary: primary.map(str::to_owned),
        secondary: secondary.map(str::to_owned),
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
        primary: None,
        secondary: None,
    })
}

/// Creates a built-in SVG icon with a per-instance monochrome color override.
/// Color must be an RGB hex value such as `"#57A6FF"`.
#[allow(non_snake_case)]
pub fn IconWithColor(name: &str, size: u32, color: &str) -> Result<View, String> {
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source = crate::icons::svg_with_color(name, size, color)?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
        primary: None,
        secondary: None,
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
        primary: None,
        secondary: None,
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
        corner_radius: None,
        tint: None,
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
        corner_radius: None,
        tint: None,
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

/// Builds a compact star rating from ordinary accessible buttons.
///
/// Each star invokes `action_id` with its one-based rating as a string. The
/// host owns the value and rebuilds this view after accepting a change; zero
/// means unrated and `max` is capped so accidental input cannot grow an
/// unbounded button row.
#[allow(non_snake_case)]
pub fn Rating(value: u8, max: u8, action_id: impl Into<String>) -> View {
    let max = max.clamp(1, 10);
    let value = value.min(max);
    let action_id = action_id.into();
    let stars = (1..=max)
        .map(|rating| {
            let selected = rating <= value;
            let description = if selected {
                format!("Rate {rating} of {max} stars; current rating")
            } else {
                format!("Rate {rating} of {max} stars")
            };
            let button = ButtonView::new(if selected { "★" } else { "☆" })
                .small()
                .action_id(action_id.clone())
                .action_value(rating.to_string())
                .tooltip(description.clone());
            View::accessible(
                View::Button(if selected {
                    button.primary()
                } else {
                    button.secondary()
                }),
                AccessibilityRole::Button,
                description,
            )
        })
        .collect();
    View::accessible(View::HStack(stars), AccessibilityRole::Group, "Rating")
}

// REQ-578: rotary knob. `KnobView` is the declarative handle (min/max/step/
// value plus a stable a11y name); lowering delegates sanitization to the shared
// pure `NumericValue` model instead of duplicating clamp math here.
#[derive(Debug, Clone, PartialEq)]
pub struct KnobView {
    pub(crate) value: f64,
    pub(crate) min: f64,
    pub(crate) max: f64,
    pub(crate) step: f64,
    pub(crate) default: f64,
    pub(crate) name: String,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
}

impl KnobView {
    pub fn new(value: f64, min: f64, max: f64) -> Self {
        Self {
            value,
            min,
            max,
            step: 0.0,
            default: value,
            name: "Knob".to_owned(),
            disabled: false,
            action_id: None,
        }
    }

    /// Step used by keyboard fine-tuning; non-finite/non-positive is ignored.
    pub fn step(mut self, step: f64) -> Self {
        self.step = if step.is_finite() && step > 0.0 {
            step
        } else {
            0.0
        };
        self
    }

    /// Value restored by the reset intent (double-click / Home bank).
    pub fn default_value(mut self, default: f64) -> Self {
        self.default = default;
        self
    }

    /// Stable accessibility name. It never includes the changing value.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Wraps the knob with a stable slider role and its declared name.
    pub fn into_accessible(self) -> View {
        let name = self.name.clone();
        View::accessible(View::Knob(self), AccessibilityRole::Slider, name)
    }
}

impl From<KnobView> for View {
    fn from(knob: KnobView) -> Self {
        View::Knob(knob)
    }
}

/// Declarative rotary knob with a stable accessibility name.
#[allow(non_snake_case)]
pub fn Knob(value: f64, min: f64, max: f64) -> View {
    KnobView::new(value, min, max).into_accessible()
}

/// REQ-459: declarative radial pie menu with flick selection.
#[derive(Debug, Clone, PartialEq)]
pub struct PieMenuView {
    pub(crate) items: Vec<String>,
    pub(crate) radius: f32,
    pub(crate) cancel_threshold: f32,
    pub(crate) action_id: Option<String>,
}

impl PieMenuView {
    pub fn new(items: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            items: items.into_iter().map(Into::into).collect(),
            radius: 96.0,
            cancel_threshold: 12.0,
            action_id: None,
        }
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = if radius.is_finite() && radius > 0.0 {
            radius.min(1024.0)
        } else {
            96.0
        };
        self
    }

    pub fn cancel_threshold(mut self, threshold: f32) -> Self {
        self.cancel_threshold = if threshold.is_finite() && threshold >= 0.0 {
            threshold
        } else {
            12.0
        };
        self
    }

    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
}

impl From<PieMenuView> for View {
    fn from(menu: PieMenuView) -> Self {
        View::PieMenu(menu)
    }
}

/// Lowers a `PieMenuView` into its shared tree kind.
pub(crate) fn lower_pie_menu(
    menu: PieMenuView,
) -> Result<(ViewKind, Vec<ViewNode>), ViewBuildError> {
    if menu.items.is_empty() || menu.items.len() > 16 {
        return Err(ViewBuildError::InvalidTree(
            "pie menu requires between 1 and 16 items".to_owned(),
        ));
    }
    if menu
        .items
        .iter()
        .any(|item| item.trim().is_empty() || item.chars().count() > 64)
    {
        return Err(ViewBuildError::InvalidTree(
            "pie menu labels must contain 1-64 characters".to_owned(),
        ));
    }
    let radius = if menu.radius.is_finite() && menu.radius > 0.0 {
        menu.radius.min(1024.0)
    } else {
        96.0
    };
    let cancel_threshold = if menu.cancel_threshold.is_finite() && menu.cancel_threshold >= 0.0 {
        menu.cancel_threshold.min(radius)
    } else {
        12.0_f32.min(radius)
    };
    Ok((
        ViewKind::PieMenu {
            items: menu.items,
            radius,
            cancel_threshold,
            action_id: menu.action_id,
        },
        Vec::new(),
    ))
}

/// Lowers a `KnobView` into its shared tree kind. Kept here (a view-core file)
/// so the 800-line `leaves.rs` dispatch only needs a one-line arm.
pub(crate) fn lower_knob(knob: KnobView) -> Result<(ViewKind, Vec<ViewNode>), ViewBuildError> {
    let value = crate::numeric_control::NumericValue::new(
        knob.value,
        knob.min,
        knob.max,
        knob.default,
        crate::numeric_control::ValueScale::Linear,
        knob.step,
        0.0,
    );
    if value.max() <= value.min() || value.max().is_nan() || value.min().is_nan() {
        return Err(ViewBuildError::InvalidTree(
            "knob requires finite min < max".to_owned(),
        ));
    }
    Ok((
        ViewKind::Knob {
            value: value.value(),
            min: value.min(),
            max: value.max(),
            step: value.step(),
            default: value.default(),
            name: knob.name,
            disabled: knob.disabled,
            action_id: knob.action_id,
        },
        Vec::new(),
    ))
}

/// Creates keyed dynamic children. Keys must be unique within this collection.
pub fn for_each<T, K, I, V>(items: I, key: impl Fn(&T) -> K, content: impl Fn(T) -> V) -> View
where
    I: IntoIterator<Item = T>,
    K: Into<StableKey>,
    V: Into<View>,
{
    View::ForEach(
        items
            .into_iter()
            .map(|item| (key(&item).into(), content(item).into()))
            .collect(),
    )
}

#[cfg(test)]
mod divider_tests {
    use super::*;

    #[test]
    fn divider_is_a_hairline_not_a_bordered_card() {
        let View::Frame { height, child, .. } = DividerWithThickness(4) else {
            panic!("divider must be a fixed-height frame");
        };
        assert_eq!(height, Some(4));
        let View::CardStyled {
            border,
            radius,
            background_color,
            ..
        } = *child
        else {
            panic!("divider fill must be a styled card, not a bordered card");
        };
        assert_eq!(border, Some(false));
        assert_eq!(radius, Some(0.0));
        assert_eq!(background_color.as_deref(), Some("#23252a"));
    }
}
