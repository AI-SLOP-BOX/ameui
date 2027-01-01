#[path = "aot_emit_containers.rs"]
mod containers;
#[path = "aot_emit_controls.rs"]
mod controls;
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
                text_overflow,
                max_lines,
                color,
            } => {
                let lh = opt_u32(*line_height);
                let dec = opt_text_decoration(decoration.as_ref());
                let ov = match text_overflow {
                    Some(o) => format!("Some(ame_ui::view::TextOverflow::{o:?})"),
                    None => "None".to_owned(),
                };
                let ml = opt_u32(*max_lines);
                let color = opt_string(color.as_deref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::TextSized {{ text: {text:?}.to_owned(), size: {size}, role: ame_ui::view::TextRole::{role:?}, line_height: {lh}, decoration: {dec}, text_overflow: {ov}, max_lines: {ml}, color: {color} }}"
                ));
            }
            crate::view::ViewKind::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            } => {
                let lh = opt_u32(*line_height);
                let dec = opt_text_decoration(decoration.as_ref());
                let ov = match text_overflow {
                    Some(o) => format!("Some(ame_ui::view::TextOverflow::{o:?})"),
                    None => "None".to_owned(),
                };
                let ml = opt_u32(*max_lines);
                let color = opt_string(color.as_deref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::TextWeighted {{ text: {text:?}.to_owned(), size: {size}, role: ame_ui::view::TextRole::{role:?}, weight: ame_ui::view::TextWeight::{weight:?}, line_height: {lh}, decoration: {dec}, text_overflow: {ov}, max_lines: {ml}, color: {color} }}"
                ));
            }
            crate::view::ViewKind::PieMenu {
                items,
                radius,
                cancel_threshold,
                action_id,
            } => {
                let list = items
                    .iter()
                    .map(|item| format!("{item:?}.to_owned()"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let action = match action_id {
                    Some(action) => format!(".action_id({action:?}.to_owned())"),
                    None => String::new(),
                };
                self.output.push_str(&format!(
                    "ame_ui::view::View::PieMenu(ame_ui::view::PieMenuView::new([{list}]).radius({radius:?}f32).cancel_threshold({cancel_threshold:?}f32){action})"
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
                corner_radius,
                tint,
            } => {
                let cr = opt_f32(*corner_radius);
                let tint = opt_string(tint.as_deref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::Image {{ source: {source:?}.to_owned(), width: {width}, height: {height}, fit: ame_ui::view::ImageFit::{fit:?}, corner_radius: {cr}, tint: {tint} }}"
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
            crate::view::ViewKind::Badge { text, tone } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Badge(ame_ui::view::BadgeView::new({text:?}).tone(ame_ui::view::BadgeTone::{tone:?}))"
                ));
            }
            crate::view::ViewKind::Canvas { canvas_id } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Canvas({canvas_id:?}.to_owned())"
                ));
            }
            crate::view::ViewKind::NativeSurface { surface_id } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::NativeSurface({surface_id:?}.to_owned())"
                ));
            }
            crate::view::ViewKind::Markdown { spans } => {
                let text = spans.iter().map(|s| s.text.as_str()).collect::<String>();
                self.emit_leaf("Text", &text);
            }
            crate::view::ViewKind::Ledger { title, .. } => {
                self.output.push_str("ame_ui::view::View::Card(vec![");
                self.output
                    .push_str(&format!("ame_ui::view::Title({title:?}), "));
                self.emit_children(node)?;
                self.output.push_str("])");
            }
            crate::view::ViewKind::DeckSwitcher {
                config,
                header,
                dots,
                dismiss_action,
                change_action,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::DeckSwitcher {{ config: ame_ui::deck_switcher::DeckConfig {{ card_width: {:?}, card_height: {:?}, stack_offset: {:?}, side_scale_step: {:?}, min_scale: {:?}, side_dim: {:?}, axis_lock_threshold: {:?}, rubber_band: {:?}, dismiss_distance: {:?}, dismiss_velocity: {:?}, snap_velocity: {:?}, gap_close_rate: {:?}, header_height: {:?} }}, header: {:?}, dots: {:?}, dismiss_action: {:?}.map(ToOwned::to_owned), change_action: {:?}.map(ToOwned::to_owned), children: vec![",
                    config.card_width,
                    config.card_height,
                    config.stack_offset,
                    config.side_scale_step,
                    config.min_scale,
                    config.side_dim,
                    config.axis_lock_threshold,
                    config.rubber_band,
                    config.dismiss_distance,
                    config.dismiss_velocity,
                    config.snap_velocity,
                    config.gap_close_rate,
                    config.header_height,
                    header,
                    dots,
                    dismiss_action,
                    change_action
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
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
            crate::view::ViewKind::Diff { rows, mode } => {
                let rows_lit = rows
                    .iter()
                    .map(format_diff_row)
                    .collect::<Vec<_>>()
                    .join(", ");
                self.output.push_str(&format!(
                    "ame_ui::view::View::Diff(ame_ui::view::DiffView::new(vec![{rows_lit}]).mode(ame_ui::view::DiffMode::{mode:?}))"
                ));
            }
            crate::view::ViewKind::GradientPicker {
                angle,
                stops,
                action_id,
            } => {
                let st = stops
                    .iter()
                    .map(|g| {
                        format!(
                            "ame_ui::view::GradientStop {{ position: {:?}, color: {:?}.to_owned() }}",
                            g.position, g.color
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut expr =
                    format!("ame_ui::view::GradientPickerView::new(vec![{st}]).angle({angle:?})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::GradientPicker({expr})"));
            }
            crate::view::ViewKind::CurveEditor { points, action_id } => {
                let pts = points
                    .iter()
                    .map(|p| format!("ame_ui::view::CurvePoint {{ x: {:?}, y: {:?} }}", p.x, p.y))
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut expr = format!("ame_ui::view::CurveEditorView::new(vec![{pts}])");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::CurveEditor({expr})"));
            }
            crate::view::ViewKind::Stepper {
                value,
                step,
                min,
                max,
                disabled,
                action_id,
            } => {
                let mut expr = format!(
                    "ame_ui::view::StepperView::new({value:?}, {step:?}, {min:?}, {max:?}).disabled({disabled:?})"
                );
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Stepper({expr})"));
            }
            crate::view::ViewKind::Card
            | crate::view::ViewKind::CardStyled { .. }
            | crate::view::ViewKind::VStack
            | crate::view::ViewKind::HStack
            | crate::view::ViewKind::ForEach
            | crate::view::ViewKind::Stack { .. }
            | crate::view::ViewKind::Wrap { .. }
            | crate::view::ViewKind::AlignedStack { .. }
            | crate::view::ViewKind::Grid { .. }
            | crate::view::ViewKind::AdaptiveGrid { .. }
            | crate::view::ViewKind::GridSpan { .. }
            | crate::view::ViewKind::TableColumnTrack { .. }
            | crate::view::ViewKind::ZStack
            | crate::view::ViewKind::Center
            | crate::view::ViewKind::Spacer
            | crate::view::ViewKind::HorizontalScrollView { .. }
            | crate::view::ViewKind::KeepAlive { .. }
            | crate::view::ViewKind::Overlay { .. }
            | crate::view::ViewKind::Padding { .. }
            | crate::view::ViewKind::Grow { .. }
            | crate::view::ViewKind::MaxWidth { .. }
            | crate::view::ViewKind::Aligned { .. }
            | crate::view::ViewKind::RelativeWidth { .. }
            | crate::view::ViewKind::RelativeFrame { .. }
            | crate::view::ViewKind::Opacity { .. }
            | crate::view::ViewKind::Offset { .. }
            | crate::view::ViewKind::Positioned { .. }
            | crate::view::ViewKind::Cursor { .. }
            | crate::view::ViewKind::AnimatedVisibility
            | crate::view::ViewKind::Static
            | crate::view::ViewKind::Tooltip { .. }
            | crate::view::ViewKind::BackdropBlur { .. }
            | crate::view::ViewKind::Frame { .. }
            | crate::view::ViewKind::Conditional { .. }
            | crate::view::ViewKind::VirtualList { .. }
            | crate::view::ViewKind::HorizontalVirtualList { .. }
            | crate::view::ViewKind::SyncScroll { .. }
            | crate::view::ViewKind::SelectionItem { .. } => self.emit_container_node(node)?,
            crate::view::ViewKind::Button { .. }
            | crate::view::ViewKind::TextField { .. }
            | crate::view::ViewKind::TextArea { .. }
            | crate::view::ViewKind::Checkbox { .. }
            | crate::view::ViewKind::Switch { .. }
            | crate::view::ViewKind::Slider { .. }
            | crate::view::ViewKind::Select { .. }
            | crate::view::ViewKind::SplitPane { .. } => self.emit_control_node(node)?,
            crate::view::ViewKind::ScrollView { .. }
            | crate::view::ViewKind::LayoutLimits { .. }
            | crate::view::ViewKind::ColorPicker { .. }
            | crate::view::ViewKind::DatePicker { .. }
            | crate::view::ViewKind::Accordion { .. }
            | crate::view::ViewKind::Pagination { .. }
            | crate::view::ViewKind::Timeline { .. }
            | crate::view::ViewKind::CommandPalette { .. } => self.emit_tail_node(node)?,
            crate::view::ViewKind::Responsive { .. } => {
                if let Some(last) = node.children.last() {
                    self.emit_node(last)?;
                } else {
                    self.output.push_str("ame_ui::view::View::Spacer");
                }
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
            | crate::view::ViewKind::Spin { .. }
            | crate::view::ViewKind::AutoHide
            | crate::view::ViewKind::BottomSheetPanel { .. }
            | crate::view::ViewKind::ZoomLod { .. }
            | crate::view::ViewKind::Pendulum { .. }
            | crate::view::ViewKind::PressScale { .. }
            | crate::view::ViewKind::Feel { .. }
            | crate::view::ViewKind::Ripple { .. }
            | crate::view::ViewKind::DragInertia { .. }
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
        }
        Ok(())
    }

    pub(super) fn emit_leaf(&mut self, variant: &str, text: &str) {
        if variant == "Spacer" {
            self.output.push_str("ame_ui::view::View::Spacer");
            return;
        }
        self.output
            .push_str(&format!("ame_ui::view::{variant}({text:?})"));
    }

    pub(super) fn emit_children(&mut self, node: &crate::view::ViewNode) -> Result<(), Diagnostic> {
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

    pub(super) fn write_stack(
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

    pub(super) fn emit_unique_child(
        &mut self,
        node: &crate::view::ViewNode,
    ) -> Result<(), Diagnostic> {
        let Some(child) = node.children.first() else {
            return Err(super::diag(
                "widget requires exactly one child for static emission",
            ));
        };
        self.emit_node(child)
    }

    pub(super) fn emit_spaced_container(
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

fn format_diff_row(row: &crate::view::DiffRow) -> String {
    match row {
        crate::view::DiffRow::Equal {
            old_number,
            new_number,
            text,
        } => format!(
            "ame_ui::view::DiffRow::Equal {{ old_number: {old_number}, new_number: {new_number}, text: {text:?}.to_owned() }}"
        ),
        crate::view::DiffRow::Insert { new_number, line } => format!(
            "ame_ui::view::DiffRow::Insert {{ new_number: {new_number}, line: {} }}",
            format_diff_line(line)
        ),
        crate::view::DiffRow::Delete { old_number, line } => format!(
            "ame_ui::view::DiffRow::Delete {{ old_number: {old_number}, line: {} }}",
            format_diff_line(line)
        ),
    }
}

fn format_diff_line(line: &crate::view::DiffLine) -> String {
    let hl = line
        .highlights
        .iter()
        .map(|(s, l)| format!("({s}, {l})"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "ame_ui::view::DiffLine {{ text: {:?}.to_owned(), highlights: vec![{hl}] }}",
        line.text
    )
}
