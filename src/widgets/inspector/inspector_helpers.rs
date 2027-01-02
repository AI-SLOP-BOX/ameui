use super::*;

// `.transformable(...)` renderer adapter (pure marker -> clamped handle state
// lives in `dsl_runtime_parity`; this module only paints the affordances).
#[path = "../draw/transform_handle_paint.rs"]
pub mod transform_handle_paint;
// `.shared_element(...)` -> hero flight paint bridge (pure model in
// `hero_transition`). Public so a host draw hook can call one function.
#[path = "../animation/hero_flight.rs"]
pub mod hero_flight;

pub(crate) fn contains_timeline(bounds: &TimelineBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
}

/// Ranks commands against a query. Empty queries list recently activated
/// commands first (most recent first, skipping ids no longer present), then
/// the rest in declaration order. Scoring prefers prefix matches, then
/// substrings, then in-order subsequence (fuzzy) matches; matches inside the
/// hint rank last.
pub(crate) fn inspector_kind_name(kind: &crate::view::ViewKind) -> &'static str {
    use crate::view::ViewKind;
    match kind {
        ViewKind::Canvas { .. } => "Canvas",
        ViewKind::NativeSurface { .. } => "NativeSurface",
        ViewKind::Knob { .. } => "Knob",
        ViewKind::PieMenu { .. } => "PieMenu",
        ViewKind::Timeline { .. } => "Timeline",
        ViewKind::Offset { .. } => "Offset",
        ViewKind::HoverAction { .. } => "HoverAction",
        ViewKind::AdaptiveGrid { .. } => "AdaptiveGrid",
        ViewKind::Material { .. } => "Material",
        ViewKind::PointerLighting { .. } => "PointerLighting",
        ViewKind::DragSource { .. } => "DragSource",
        ViewKind::DropTarget { .. } => "DropTarget",
        ViewKind::GestureSurface { .. } => "GestureSurface",
        ViewKind::BackdropBlur { .. } => "BackdropBlur",
        ViewKind::PaintEffect { .. } => "PaintEffect",
        ViewKind::Lottie { .. } => "Lottie",
        ViewKind::LevelMeter { .. } => "LevelMeter",
        ViewKind::ContextMenu { .. } => "ContextMenu",
        ViewKind::VStack => "VStack",
        ViewKind::HStack => "HStack",
        ViewKind::Stack { .. } => "Stack",
        ViewKind::AlignedStack { .. } => "Stack",
        ViewKind::Wrap { .. } => "Wrap",
        ViewKind::ZStack => "ZStack",
        ViewKind::Positioned { .. } => "Positioned",
        ViewKind::SplitPane { .. } => "SplitPane",
        ViewKind::Opacity { .. } => "Opacity",
        ViewKind::Cursor { .. } => "Cursor",
        ViewKind::Tooltip { .. } => "Tooltip",
        ViewKind::KeepAlive { .. } => "KeepAlive",
        ViewKind::AnimatedVisibility => "AnimatedVisibility",
        ViewKind::Static => "Static",
        ViewKind::Scale { .. } => "Scale",
        ViewKind::Spin { .. } => "Spin",
        ViewKind::AutoHide => "AutoHide",
        ViewKind::BottomSheetPanel { .. } => "BottomSheetPanel",
        ViewKind::Magnify { .. } => "Magnify",
        ViewKind::ZoomLod { .. } => "ZoomLod",
        ViewKind::Skeleton { .. } => "Skeleton",
        ViewKind::Shimmer { .. } => "Shimmer",
        ViewKind::Liquid { .. } => "Liquid",
        ViewKind::Pendulum { .. } => "Pendulum",
        ViewKind::PressScale { .. } => "PressScale",
        ViewKind::Feel { .. } => "Feel",
        ViewKind::Ripple { .. } => "Ripple",
        ViewKind::DragInertia { .. } => "DragInertia",
        ViewKind::BorderTracer { .. } => "BorderTracer",
        ViewKind::Haze { .. } => "Haze",
        ViewKind::Glow { .. } => "Glow",
        ViewKind::Float { .. } => "Float",
        ViewKind::Tilt { .. } => "Tilt",
        ViewKind::Orbit { .. } => "Orbit",
        ViewKind::Radiate { .. } => "Radiate",
        ViewKind::Typewriter { .. } => "Typewriter",
        ViewKind::MotionBlur { .. } => "MotionBlur",
        ViewKind::PageCurl { .. } => "PageCurl",
        ViewKind::Chain { .. } => "Chain",
        ViewKind::Collision { .. } => "Collision",
        ViewKind::Flocking { .. } => "Flocking",
        ViewKind::HeightReveal { .. } => "HeightReveal",
        ViewKind::Minimize { .. } => "Minimize",
        ViewKind::RollingNumber { .. } => "RollingNumber",
        ViewKind::ChartLine { .. } => "ChartLine",
        ViewKind::ProgressMorph { .. } => "ProgressMorph",
        ViewKind::Reveal { .. } => "Reveal",
        ViewKind::Grid { .. } => "Grid",
        ViewKind::Responsive { .. } => "Responsive",
        ViewKind::GridSpan { .. } => "GridSpan",
        ViewKind::VirtualList { .. } => "VirtualList",
        ViewKind::HorizontalVirtualList { .. } => "HorizontalVirtualList",
        ViewKind::AccessibleHitArea { .. } => "AccessibleHitArea",
        ViewKind::Center => "Center",
        ViewKind::Overlay { .. } => "Overlay",
        ViewKind::Card | ViewKind::CardStyled { .. } => "Card",
        ViewKind::Spacer => "Spacer",
        ViewKind::Ledger { .. } => "Ledger",
        ViewKind::DeckSwitcher { .. } => "DeckSwitcher",
        ViewKind::ScrollView { .. } => "ScrollView",
        ViewKind::HorizontalScrollView { .. } => "HorizontalScrollView",
        ViewKind::SyncScroll { .. } => "SyncScroll",
        ViewKind::Frame { .. } => "Frame",
        ViewKind::RelativeFrame { .. } => "RelativeFrame",
        ViewKind::RelativeWidth { .. } => "RelativeWidth",
        ViewKind::Grow { .. } => "Grow",
        ViewKind::Aligned { .. } => "Aligned",
        ViewKind::MaxWidth { .. } => "MaxWidth",
        ViewKind::LayoutLimits { .. } => "LayoutLimits",
        ViewKind::Padding { .. } => "Padding",
        ViewKind::ForEach => "ForEach",
        ViewKind::Conditional { .. } => "Conditional",
        ViewKind::Text(_) => "Text",
        ViewKind::SelectableText(_) => "SelectableText",
        ViewKind::Markdown { .. } => "Markdown",
        ViewKind::Title(_) => "Title",
        ViewKind::Caption(_) => "Caption",
        ViewKind::TextSized { .. } | ViewKind::TextWeighted { .. } => "Text",
        ViewKind::ProgressBar { .. } => "ProgressBar",
        ViewKind::Slider { .. } => "Slider",
        ViewKind::Stepper { .. } => "Stepper",
        ViewKind::Accordion { .. } => "Accordion",
        ViewKind::Pagination { .. } => "Pagination",
        ViewKind::Badge { .. } => "Badge",
        ViewKind::DatePicker { .. } => "DatePicker",
        ViewKind::ColorPicker { .. } => "ColorPicker",
        ViewKind::Select { .. } => "Select",
        ViewKind::CommandPalette { .. } => "CommandPalette",
        ViewKind::Diff { .. } => "Diff",
        ViewKind::FontPicker { .. } => "FontPicker",
        ViewKind::GradientPicker { .. } => "GradientPicker",
        ViewKind::CurveEditor { .. } => "CurveEditor",
        ViewKind::Svg { .. } => "Svg",
        ViewKind::Image { .. } => "Image",
        ViewKind::AssetImage { .. } => "AssetImage",
        ViewKind::Button { .. } => "Button",
        ViewKind::SelectionItem { .. } => "SelectionItem",
        ViewKind::Checkbox { .. } => "Checkbox",
        ViewKind::Switch { .. } => "Switch",
        ViewKind::TextField { .. } => "TextField",
        ViewKind::TextArea { .. } => "TextArea",
        ViewKind::TableColumnTrack { .. } => "TableColumnTrack",
    }
}

pub(crate) fn inspector_node_label(node: &crate::view::ViewNode) -> String {
    let markdown_label = match &node.kind {
        crate::view::ViewKind::Markdown { spans } => Some(markdown_plain_text(spans)),
        _ => None,
    };
    let value = node
        .accessibility
        .as_ref()
        .and_then(|properties| properties.name.as_deref())
        .or(match &node.kind {
            crate::view::ViewKind::Text(value)
            | crate::view::ViewKind::SelectableText(value)
            | crate::view::ViewKind::Title(value)
            | crate::view::ViewKind::Caption(value) => Some(value.as_str()),
            crate::view::ViewKind::TextSized { text, .. }
            | crate::view::ViewKind::TextWeighted { text, .. } => Some(text.as_str()),
            crate::view::ViewKind::Button { label, .. }
            | crate::view::ViewKind::Checkbox { label, .. } => Some(label.as_str()),
            crate::view::ViewKind::Switch { label, .. } => Some(label.as_str()),
            crate::view::ViewKind::TextField { placeholder, .. }
            | crate::view::ViewKind::TextArea { placeholder, .. } => Some(placeholder.as_str()),
            crate::view::ViewKind::Select { selected, .. } => Some(selected.as_str()),
            crate::view::ViewKind::SelectionItem { key, .. } => Some(key.as_str()),
            _ => None,
        })
        .or(markdown_label.as_deref())
        .unwrap_or_else(|| inspector_kind_name(&node.kind));
    let mut label = value.chars().take(48).collect::<String>();
    if value.chars().count() > 48 {
        label.push('…');
    }
    label
}

pub(crate) fn parse_rating_tooltip(text: &str) -> Option<(u8, u8)> {
    let remainder = text.strip_prefix("Rate ")?;
    let (rating, remainder) = remainder.split_once(" of ")?;
    let (maximum, _) = remainder.split_once(" stars")?;
    Some((rating.parse().ok()?, maximum.parse().ok()?))
}

pub(crate) fn rating_group_for_path(path: &crate::view::NodePath) -> crate::view::NodePath {
    let mut group = path.clone();
    group.segments.pop();
    group
}

pub(crate) fn inspector_layout_summary(kind: &crate::view::ViewKind) -> Option<String> {
    use crate::view::ViewKind;

    match kind {
        ViewKind::Stack { axis, spacing } | ViewKind::AlignedStack { axis, spacing, .. } => {
            Some(format!("{axis:?} stack  ·  spacing {spacing}"))
        }
        ViewKind::Wrap {
            item_spacing,
            line_spacing,
        } => Some(format!("wrap  ·  item {item_spacing}, line {line_spacing}")),
        ViewKind::Grid { columns, spacing } => {
            Some(format!("{columns} columns  ·  spacing {spacing}"))
        }
        ViewKind::GridSpan {
            column,
            row,
            columns,
            rows,
        } => Some(format!(
            "grid cell  ·  col {column:?} row {row:?} span {columns}×{rows}"
        )),
        ViewKind::Frame { width, height, .. } => Some(format!(
            "frame  ·  width {}  height {}",
            width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::RelativeWidth {
            width,
            min_width,
            max_width,
        } => Some(format!(
            "relative width  ·  width {:.0}%  bounds {}…{}",
            width * 100.0,
            min_width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_width.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::RelativeFrame {
            height,
            min_height,
            max_height,
        } => Some(format!(
            "relative frame  ·  height {:.0}%  bounds {}…{}",
            height * 100.0,
            min_height.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
        } => Some(format!(
            "limits  ·  w {}…{}  h {}…{}",
            min_width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_width.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            min_height.map_or_else(|| "auto".to_owned(), |value| value.to_string()),
            max_height.map_or_else(|| "auto".to_owned(), |value| value.to_string())
        )),
        ViewKind::Padding { insets } => Some(format!(
            "padding  ·  top {}  right {}  bottom {}  left {}",
            insets.top, insets.right, insets.bottom, insets.left
        )),
        ViewKind::Grow { weight } => Some(format!("grow  ·  weight {weight}")),
        ViewKind::Aligned { alignment } => Some(format!("alignment  ·  {alignment:?}")),
        ViewKind::MaxWidth { width } => Some(format!("maximum width  ·  {width}")),
        ViewKind::ScrollView {
            height,
            auto_height,
            ..
        } => Some(if *auto_height {
            "vertical scroll  ·  auto".to_owned()
        } else if *height == 0 {
            "vertical scroll  ·  fill".to_owned()
        } else {
            format!("vertical scroll  ·  height {height}")
        }),
        ViewKind::HorizontalScrollView { width, .. } => {
            Some(format!("horizontal scroll  ·  width {width}"))
        }
        ViewKind::HorizontalVirtualList {
            width,
            height,
            item_width,
            total_count,
            ..
        } => Some(format!(
            "horizontal virtual list  ·  width {}px  height {}px  item {}  total {}",
            width,
            height,
            item_width.map_or("auto".to_owned(), |value| format!("{value}px")),
            total_count
        )),
        ViewKind::VirtualList {
            height,
            row_height,
            total_count,
            start_index,
            ..
        } => Some(format!(
            "virtual list  ·  {total_count} rows  ·  row {start_index}  ·  row height {row_height}  ·  viewport {height}"
        )),
        ViewKind::SplitPane { axis, ratio, .. } => {
            Some(format!("split pane  ·  {axis:?}  ·  ratio {:.3}", ratio))
        }
        _ => None,
    }
}
