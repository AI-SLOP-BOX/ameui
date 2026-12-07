#[path = "aot_emit_more.rs"]
mod more;

use super::{Diagnostic, diag, opt_bool, opt_f32, opt_string, opt_text_decoration, opt_u32};

#[derive(Default)]
pub(super) struct StaticViewEmitter {
    pub(super) output: String,
}

impl StaticViewEmitter {
    pub(super) fn emit_node(&mut self, node: &crate::view::ViewNode) -> Result<(), Diagnostic> {
        match &node.kind {
            crate::view::ViewKind::Text(text) => self.emit_leaf("Text", text),
            crate::view::ViewKind::Title(text) => self.emit_leaf("Title", text),
            crate::view::ViewKind::Caption(text) => self.emit_leaf("Caption", text),
            crate::view::ViewKind::SelectableText(text) => {
                self.emit_leaf("SelectableText", text);
            }
            crate::view::ViewKind::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
            } => {
                let lh = opt_u32(*line_height);
                let dec = opt_text_decoration(decoration.as_ref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::TextSized {{ text: {text:?}.to_owned(), size: {size}, role: ame_ui::view::TextRole::{role:?}, line_height: {lh}, decoration: {dec} }}"
                ));
            }
            crate::view::ViewKind::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
            } => {
                let lh = opt_u32(*line_height);
                let dec = opt_text_decoration(decoration.as_ref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::TextWeighted {{ text: {text:?}.to_owned(), size: {size}, role: ame_ui::view::TextRole::{role:?}, weight: ame_ui::view::TextWeight::{weight:?}, line_height: {lh}, decoration: {dec} }}"
                ));
            }
            crate::view::ViewKind::ProgressBar { value } => {
                self.output
                    .push_str(&format!("ame_ui::view::View::ProgressBar({value})"));
            }
            crate::view::ViewKind::Skeleton {
                width,
                height,
                radius,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Skeleton {{ width: {width}, height: {height}, radius: {radius} }}"
                ));
            }
            crate::view::ViewKind::Svg {
                source,
                width,
                height,
                fit,
                primary,
                secondary,
            } => {
                let p = opt_string(primary.as_deref());
                let s = opt_string(secondary.as_deref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::Svg {{ source: {source:?}.to_owned(), width: {width}, height: {height}, fit: ame_ui::view::ImageFit::{fit:?}, primary: {p}, secondary: {s} }}"
                ));
            }
            crate::view::ViewKind::Image {
                source,
                width,
                height,
                fit,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Image {{ source: {source:?}.to_owned(), width: {width}, height: {height}, fit: ame_ui::view::ImageFit::{fit:?} }}"
                ));
            }
            crate::view::ViewKind::AssetImage {
                asset_id,
                revision,
                width,
                height,
                fit,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::AssetImage {{ asset_id: {asset_id:?}.to_owned(), revision: {revision}, width: {width}, height: {height}, fit: ame_ui::view::ImageFit::{fit:?} }}"
                ));
            }
            crate::view::ViewKind::Card => {
                self.output.push_str("ame_ui::view::View::Card(vec![");
                self.emit_children(node)?;
                self.output.push_str("])");
            }
            crate::view::ViewKind::CardStyled {
                padding,
                spacing,
                background_color,
                border_color,
                radius,
                border,
                ..
            } => {
                let pad = opt_u32(*padding);
                let sp = opt_u32(*spacing);
                let bg = opt_string(background_color.as_deref());
                let bc = opt_string(border_color.as_deref());
                let rad = opt_f32(*radius);
                let brd = opt_bool(*border);
                self.output.push_str(&format!(
                    "ame_ui::view::View::CardStyled {{ children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str(&format!(
                    "], padding: {pad}, spacing: {sp}, hover_color: None, hover_border_color: None, hover_duration_ms: None, hover_easing: None, hover_elevation: None, hover_strength: None, hover_scale: None, background_color: {bg}, border_color: {bc}, radius: {rad}, border: {brd}, corner_smoothing: None, shadows: None }}"
                ));
            }
            crate::view::ViewKind::VStack => {
                self.emit_spaced_container("VStack", node)?;
            }
            crate::view::ViewKind::HStack => {
                self.emit_spaced_container("HStack", node)?;
            }
            crate::view::ViewKind::ForEach => {
                self.emit_spaced_container("VStack", node)?;
            }
            crate::view::ViewKind::Stack { axis: crate::view::StackAxis::Vertical, spacing } => {
                self.write_stack(&crate::view::StackAxis::Vertical, "VStack", *spacing, node)?;
            }
            crate::view::ViewKind::Stack { axis: crate::view::StackAxis::Horizontal, spacing } => {
                self.write_stack(&crate::view::StackAxis::Horizontal, "HStack", *spacing, node)?;
            }
            crate::view::ViewKind::Wrap {
                item_spacing,
                line_spacing,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Wrap {{ item_spacing: {item_spacing}, line_spacing: {line_spacing}, children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::AlignedStack {
                axis,
                spacing,
                align_items,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::AlignedStack {{ axis: ame_ui::view::StackAxis::{axis:?}, spacing: {spacing}, align_items: ame_ui::view::CrossAlignment::{align_items:?}, children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::Grid { columns, spacing } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Grid {{ columns: {columns}, spacing: {spacing}, children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::Badge { text, tone } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Badge(ame_ui::view::BadgeView::new({text:?}).tone(ame_ui::view::BadgeTone::{tone:?}))"
                ));
            }
            crate::view::ViewKind::Button {
                label, action_id, ..
            } => {
                let mut expr = format!("ame_ui::view::ButtonView::new({label:?})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Button({expr})"));
            }
            crate::view::ViewKind::TextField {
                value,
                placeholder,
                change_action_id,
                disabled,
                read_only,
                ..
            } => {
                let mut expr =
                    format!("ame_ui::view::TextFieldView::new({value:?}, {placeholder:?})");
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if *read_only {
                    expr.push_str(".read_only(true)");
                }
                if let Some(id) = change_action_id {
                    expr.push_str(&format!(".change_action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::TextField({expr})"));
            }
            crate::view::ViewKind::TextArea {
                value,
                placeholder,
                change_action_id,
                read_only,
                ..
            } => {
                let mut expr =
                    format!("ame_ui::view::TextAreaView::new({value:?}, {placeholder:?})");
                if *read_only {
                    expr.push_str(".read_only(true)");
                }
                if let Some(id) = change_action_id {
                    expr.push_str(&format!(".change_action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::TextArea({expr})"));
            }
            crate::view::ViewKind::Checkbox {
                label,
                checked,
                action_id,
                ..
            } => {
                let mut expr = format!("ame_ui::view::CheckboxView::new({label:?}, {checked})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Checkbox({expr})"));
            }
            crate::view::ViewKind::Switch {
                label,
                checked,
                disabled,
                action_id,
            } => {
                let mut expr = format!("ame_ui::view::SwitchView::new({label:?}, {checked})");
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Switch({expr})"));
            }
            crate::view::ViewKind::Slider {
                value,
                min,
                max,
                disabled,
                action_id,
                ..
            } => {
                let mut expr = format!("ame_ui::view::SliderView::new({value:?}, {min:?}, {max:?})");
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Slider({expr})"));
            }
            crate::view::ViewKind::Select {
                selected,
                options,
                action_id,
                ..
            } => {
                let mut expr = format!(
                    "ame_ui::view::SelectView::new({selected:?}, vec![{}])",
                    options
                        .iter()
                        .map(|o| format!(
                            "ame_ui::view::SelectOption::new({:?}, {:?})",
                            o.id, o.label
                        ))
                        .collect::<Vec<_>>()
                        .join(", ")
                );
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Select({expr})"));
            }
            crate::view::ViewKind::ZStack => self.emit_spaced_container("ZStack", node)?,
            crate::view::ViewKind::Center => self.emit_spaced_container("Center", node)?,
            crate::view::ViewKind::Spacer => self.emit_leaf("Spacer", ""),
            crate::view::ViewKind::ScrollView { height, .. } => {
                self.output
                    .push_str(&format!("ame_ui::view::ScrollView({height}, vec!["));
                self.emit_children(node)?;
                self.output.push_str("])");
            }
            crate::view::ViewKind::HorizontalScrollView { width, id, .. } => {
                if let Some(id) = id {
                    self.output.push_str(&format!(
                        "ame_ui::view::View::HorizontalScrollViewSynced {{ width: {width}, id: {id:?}.to_owned(), children: vec!["
                    ));
                } else {
                    self.output.push_str(&format!(
                        "ame_ui::view::View::HorizontalScrollView {{ width: {width}, children: vec!["
                    ));
                }
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::KeepAlive { selected } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::KeepAlive {{ selected: {selected}, children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::Overlay { dismiss_action_id } => {
                let base = node.children.first();
                let fg = node.children.get(1);
                let (Some(base), Some(fg)) = (base, fg) else {
                    return Err(diag("overlay requires base and foreground children"));
                };
                let dismiss = opt_string(dismiss_action_id.as_deref());
                self.output
                    .push_str("ame_ui::view::View::Overlay { base: Box::new(");
                self.emit_node(base)?;
                self.output.push_str("), foreground: Box::new(");
                self.emit_node(fg)?;
                self.output
                    .push_str(&format!("), dismiss_action_id: {dismiss} }}"));
            }
            crate::view::ViewKind::SplitPane {
                axis,
                ratio,
                action_id,
                ..
            } => {
                let (Some(first), Some(second)) = (node.children.first(), node.children.get(1))
                else {
                    return Err(diag("split_pane requires two children"));
                };
                let action = opt_string(action_id.as_deref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::SplitPane {{ axis: ame_ui::view::StackAxis::{axis:?}, ratio: {ratio:?}, animation: None, action_id: {action}, on_change: None, first: Box::new("
                ));
                self.emit_node(first)?;
                self.output.push_str("), second: Box::new(");
                self.emit_node(second)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Padding { insets } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Padding {{ insets: ame_ui::view::EdgeInsets {{ top: {}, right: {}, bottom: {}, left: {} }}, child: Box::new(",
                    insets.top, insets.right, insets.bottom, insets.left
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Grow { weight } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Grow {{ weight: {weight}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::MaxWidth { width } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::MaxWidth {{ width: {width}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Aligned { alignment } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Aligned {{ alignment: ame_ui::view::CrossAlignment::{alignment:?}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::RelativeWidth {
                width,
                min_width,
                max_width,
            } => {
                let min_w = opt_u32(*min_width);
                let max_w = opt_u32(*max_width);
                self.output.push_str(&format!(
                    "ame_ui::view::View::RelativeWidth {{ width: {width:?}, min_width: {min_w}, max_width: {max_w}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::RelativeFrame {
                height,
                min_height,
                max_height,
            } => {
                let min_h = opt_u32(*min_height);
                let max_h = opt_u32(*max_height);
                self.output.push_str(&format!(
                    "ame_ui::view::View::RelativeFrame {{ height: {height:?}, min_height: {min_h}, max_height: {max_h}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Opacity { opacity, .. } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Opacity {{ opacity: {opacity:?}, animation: None, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Offset { x, y } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Offset {{ x: {x}, y: {y}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Positioned {
                top,
                right,
                bottom,
                left,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Positioned {{ top: {}, right: {}, bottom: {}, left: {}, child: Box::new(",
                    opt_u32(*top),
                    opt_u32(*right),
                    opt_u32(*bottom),
                    opt_u32(*left),
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Cursor { name } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Cursor {{ name: {name:?}.to_owned(), child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::AnimatedVisibility => {
                self.output
                    .push_str("ame_ui::view::View::AnimatedVisibility { child: Box::new(");
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Static => {
                self.output
                    .push_str("ame_ui::view::View::Static { child: Box::new(");
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Tooltip {
                text,
                shortcut,
                delay_ms,
            } => {
                let sc = opt_string(shortcut.as_deref());
                let dl = opt_u32(*delay_ms);
                self.output.push_str(&format!(
                    "ame_ui::view::View::Tooltip {{ text: {text:?}.to_owned(), shortcut: {sc}, delay_ms: {dl}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::BackdropBlur { radius } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::BackdropBlur {{ radius: {radius}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Frame { width, height, .. } => {
                let width = opt_u32(*width);
                let height = opt_u32(*height);
                self.output.push_str(&format!(
                    "ame_ui::view::View::Frame {{ width: {width}, height: {height}, animation: None, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Conditional { branch } => {
                let condition = matches!(branch, crate::view::ConditionalBranch::Then);
                let active_child = node.children.first();
                self.output.push_str(&format!(
                    "ame_ui::view::View::If {{ condition: {condition}, then_view: Box::new("
                ));
                if condition {
                    match active_child {
                        Some(child) => self.emit_node(child)?,
                        None => self
                            .output
                            .push_str("ame_ui::view::View::Text(String::new())"),
                    }
                } else {
                    self.output
                        .push_str("ame_ui::view::View::Text(String::new())");
                }
                self.output.push_str("), else_view: ");
                if let (false, Some(child)) = (condition, active_child) {
                    self.output.push_str("Some(Box::new(");
                    self.emit_node(child)?;
                    self.output.push_str("))");
                } else {
                    self.output.push_str("None");
                }
                self.output.push_str(" }");
            }
            crate::view::ViewKind::VirtualList {
                height,
                row_height,
                overscan,
                ..
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::VirtualList {{ height: {height}, row_height: {row_height}, overscan: {overscan}, total_count: {}, start_index: 0, source_id: None, grid: None, variable_height: false, children: vec![",
                    node.children.len()
                ));
                for (i, child) in node.children.iter().enumerate() {
                    if i > 0 { self.output.push_str(", "); }
                    self.output.push_str(&format!("(ame_ui::view::StableKey::from({i}u64), "));
                    self.emit_node(child)?;
                    self.output.push(')');
                }
                self.output.push_str("] }");
            }
            crate::view::ViewKind::HorizontalVirtualList {
                width,
                height,
                item_width,
                variable_width,
                overscan,
                ..
            } => {
                let iw = opt_u32(*item_width);
                self.output.push_str(&format!(
                    "ame_ui::view::View::HorizontalVirtualList {{ width: {width}, height: {height}, item_width: {iw}, variable_width: {variable_width}, overscan: {overscan}, total_count: {}, start_index: 0, source_id: None, children: vec![",
                    node.children.len()
                ));
                for (i, child) in node.children.iter().enumerate() {
                    if i > 0 { self.output.push_str(", "); }
                    self.output.push_str(&format!("(ame_ui::view::StableKey::from({i}u64), "));
                    self.emit_node(child)?;
                    self.output.push(')');
                }
                self.output.push_str("] }");
            }
            crate::view::ViewKind::SyncScroll {
                views,
                proportional,
            } => {
                let views_lit = views.iter().map(|v| format!("{v:?}.to_owned()")).collect::<Vec<_>>().join(", ");
                self.output.push_str(&format!(
                    "ame_ui::view::View::SyncScroll {{ views: vec![{views_lit}], proportional: {proportional}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Canvas { canvas_id } => {
                self.output.push_str(&format!("ame_ui::view::View::Canvas({canvas_id:?}.to_owned())"));
            }
            crate::view::ViewKind::SelectionItem {
                group,
                key,
                action_id,
                selected,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::SelectionItem {{ group: {group:?}.to_owned(), key: {key:?}.to_owned(), action_id: {action_id:?}.to_owned(), selected: {selected}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::ContextMenu { .. }
            | crate::view::ViewKind::DropTarget { .. }
            | crate::view::ViewKind::DragSource { .. }
            | crate::view::ViewKind::GestureSurface { .. }
            | crate::view::ViewKind::Magnify { .. }
            | crate::view::ViewKind::BorderTracer { .. }
            | crate::view::ViewKind::Shimmer { .. }
            | crate::view::ViewKind::Reveal { .. }
            | crate::view::ViewKind::Tilt { .. }
            | crate::view::ViewKind::Haze { .. }
            | crate::view::ViewKind::Liquid {}
            | crate::view::ViewKind::Material { .. }
            | crate::view::ViewKind::PaintEffect { .. }
            | crate::view::ViewKind::Lottie { .. }
            | crate::view::ViewKind::LevelMeter { .. }
            | crate::view::ViewKind::AccessibleHitArea { .. }
            | crate::view::ViewKind::Scale { .. }
            | crate::view::ViewKind::ZoomLod { .. }
            | crate::view::ViewKind::Pendulum { .. }
            | crate::view::ViewKind::MotionBlur { .. }
            | crate::view::ViewKind::PageCurl { .. }
            | crate::view::ViewKind::Chain { .. }
            | crate::view::ViewKind::Collision { .. }
            | crate::view::ViewKind::Flocking { .. }
            | crate::view::ViewKind::HeightReveal { .. }
            | crate::view::ViewKind::Minimize { .. }
            | crate::view::ViewKind::RollingNumber { .. }
            | crate::view::ViewKind::ChartLine { .. }
            | crate::view::ViewKind::ProgressMorph { .. }
            | crate::view::ViewKind::Glow { .. }
            | crate::view::ViewKind::Float { .. }
            | crate::view::ViewKind::Orbit { .. }
            | crate::view::ViewKind::Radiate { .. }
            | crate::view::ViewKind::Typewriter { .. }
            | crate::view::ViewKind::HoverAction { .. }
            | crate::view::ViewKind::PointerLighting { .. } => {
                if node.children.len() == 1 {
                    self.emit_unique_child(node)?;
                } else {
                    self.emit_spaced_container("VStack", node)?;
                }
            }
            crate::view::ViewKind::Responsive { .. } => {
                if let Some(last) = node.children.last() {
                    self.emit_node(last)?;
                } else {
                    self.output.push_str("ame_ui::view::View::Spacer");
                }
            }
            crate::view::ViewKind::Markdown { spans } => {
                let text = spans.iter().map(|s| s.text.as_str()).collect::<String>();
                self.emit_leaf("Text", &text);
            }
            crate::view::ViewKind::Ledger { title, .. } => {
                self.output.push_str("ame_ui::view::View::Card(vec![");
                self.output.push_str(&format!("ame_ui::view::Title({title:?}), "));
                self.emit_children(node)?;
                self.output.push_str("])");
            }
            crate::view::ViewKind::AdaptiveGrid { spec } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Grid {{ columns: {}, spacing: {}, children: vec![",
                    spec.max_columns.max(1),
                    spec.spacing
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::GridSpan {{ column: {}, row: {}, columns: {columns}, rows: {rows}, child: Box::new(",
                    opt_u32(*column),
                    opt_u32(*row),
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::TableColumnTrack {
                index,
                width,
                header,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::TableColumnTrack {{ index: {index}, width: {}, header: {header}, child: Box::new(",
                    opt_u32(*width),
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::Knob {
                value,
                min,
                max,
                step,
                default,
                name,
                disabled,
                action_id,
            } => {
                let mut expr = format!(
                    "ame_ui::view::KnobView::new({value:?}, {min:?}, {max:?}).name({name:?}).step({step:?}).default_value({default:?})"
                );
                if *disabled {
                    expr.push_str(".disabled(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Knob({expr})"));
            }
            crate::view::ViewKind::FontPicker {
                selected,
                action_id,
            } => {
                let mut expr = format!("ame_ui::view::FontPickerView::new({selected:?})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::FontPicker({expr})"));
            }
            crate::view::ViewKind::Diff { .. } => {
                self.output.push_str("ame_ui::view::View::Diff(ame_ui::view::DiffView::new(vec![]))");
            }
            crate::view::ViewKind::GradientPicker { angle, stops, action_id } => {
                let st = stops.iter().map(|g| format!("ame_ui::view::GradientStop {{ position: {:?}, color: {:?}.to_owned() }}", g.position, g.color)).collect::<Vec<_>>().join(", ");
                let mut expr = format!("ame_ui::view::GradientPickerView::new(vec![{st}]).angle({angle:?})");
                if let Some(id) = action_id { expr.push_str(&format!(".action_id({id:?})")); }
                self.output.push_str(&format!("ame_ui::view::View::GradientPicker({expr})"));
            }
            crate::view::ViewKind::CurveEditor { points, action_id } => {
                let pts = points.iter().map(|p| format!("ame_ui::view::CurvePoint {{ x: {:?}, y: {:?} }}", p.x, p.y)).collect::<Vec<_>>().join(", ");
                let mut expr = format!("ame_ui::view::CurveEditorView::new(vec![{pts}])");
                if let Some(id) = action_id { expr.push_str(&format!(".action_id({id:?})")); }
                self.output.push_str(&format!("ame_ui::view::View::CurveEditor({expr})"));
            }
            crate::view::ViewKind::Stepper { value, step, min, max, disabled, action_id } => {
                let mut expr = format!("ame_ui::view::StepperView::new({value:?}, {step:?}, {min:?}, {max:?}).disabled({disabled:?})");
                if let Some(id) = action_id { expr.push_str(&format!(".action_id({id:?})")); }
                self.output.push_str(&format!("ame_ui::view::View::Stepper({expr})"));
            }
            crate::view::ViewKind::LayoutLimits { .. }
            | crate::view::ViewKind::ColorPicker { .. }
            | crate::view::ViewKind::DatePicker { .. }
            | crate::view::ViewKind::Accordion { .. }
            | crate::view::ViewKind::Pagination { .. }
            | crate::view::ViewKind::Timeline { .. }
            | crate::view::ViewKind::CommandPalette { .. } => {
                self.emit_tail_node(node)?;
            }
        }
        Ok(())
    }

    fn emit_leaf(&mut self, variant: &str, text: &str) {
        if variant == "Spacer" {
            self.output.push_str("ame_ui::view::View::Spacer");
            return;
        }
        self.output
            .push_str(&format!("ame_ui::view::{variant}({text:?})"));
    }

    fn emit_children(&mut self, node: &crate::view::ViewNode) -> Result<(), Diagnostic> {
        let mut first = true;
        for child in &node.children {
            if !first {
                self.output.push_str(", ");
            }
            first = false;
            self.emit_node(child)?;
        }
        Ok(())
    }

    fn write_stack(
        &mut self,
        axis: &crate::view::StackAxis,
        variant: &str,
        spacing: u32,
        node: &crate::view::ViewNode,
    ) -> Result<(), Diagnostic> {
        if spacing == 8 {
            self.emit_spaced_container(variant, node)
        } else {
            self.output.push_str(&format!(
                "ame_ui::view::View::Stack {{ axis: ame_ui::view::StackAxis::{axis:?}, spacing: {spacing}, children: vec!["
            ));
            self.emit_children(node)?;
            self.output.push_str("] }");
            Ok(())
        }
    }

    fn emit_unique_child(&mut self, node: &crate::view::ViewNode) -> Result<(), Diagnostic> {
        let Some(child) = node.children.first() else {
            return Err(diag(
                "widget requires exactly one child for static emission",
            ));
        };
        self.emit_node(child)
    }

    fn emit_spaced_container(
        &mut self,
        variant: &str,
        node: &crate::view::ViewNode,
    ) -> Result<(), Diagnostic> {
        self.output
            .push_str(&format!("ame_ui::view::{variant}(vec!["));
        self.emit_children(node)?;
        self.output.push_str("])");
        Ok(())
    }
}
