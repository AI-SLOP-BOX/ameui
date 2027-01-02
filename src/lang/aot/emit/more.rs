use super::*;

impl StaticViewEmitter {
    pub(super) fn emit_tail_node(
        &mut self,
        node: &crate::view::ViewNode,
    ) -> Result<(), Diagnostic> {
        match &node.kind {
            crate::view::ViewKind::LayoutLimits {
                min_width,
                max_width,
                min_height,
                max_height,
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::LayoutLimits {{ min_width: {min_width:?}, max_width: {max_width:?}, min_height: {min_height:?}, max_height: {max_height:?}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
            }
            crate::view::ViewKind::ColorPicker { color, action_id } => {
                let mut expr = format!("ame_ui::view::ColorPickerView::new({color:?})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::ColorPicker({expr})"));
            }
            crate::view::ViewKind::DatePicker { date, action_id } => {
                let mut expr = format!("ame_ui::view::DatePickerView::new({date:?})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::DatePicker({expr})"));
            }
            crate::view::ViewKind::Accordion { header, expanded } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::Accordion(ame_ui::view::AccordionView::new({header:?}, "
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(&format!(").expanded({expanded:?}))"));
            }
            crate::view::ViewKind::Pagination {
                page,
                total_pages,
                action_id,
            } => {
                let mut expr =
                    format!("ame_ui::view::PaginationView::new({page:?}, {total_pages:?})");
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Pagination({expr})"));
            }
            crate::view::ViewKind::Timeline {
                playhead,
                duration,
                height,
                ruler_height,
                header_indent,
                axis,
                time_signature_changes,
                zoom,
                offset,
                markers,
                loop_region,
                loop_gesture_band,
                selection,
                interaction_actions,
                disabled,
                action_id,
            } => {
                let mut expr = format!(
                    "ame_ui::view::TimelineView::new({playhead:?}, {duration:?}, {height:?}).ruler_height({ruler_height:?}).header_indent({header_indent:?}).disabled({disabled:?})"
                );
                match axis {
                    crate::view::TimelineTimeAxis::Seconds => {}
                    crate::view::TimelineTimeAxis::Beats {
                        bpm,
                        numerator,
                        denominator,
                    } => {
                        expr.push_str(&format!(
                            ".time_signature({bpm:?}, {numerator:?}, {denominator:?})"
                        ));
                    }
                    crate::view::TimelineTimeAxis::BeatsDomain {
                        numerator,
                        denominator,
                    } => {
                        expr.push_str(&format!(".beats_domain({numerator:?}, {denominator:?})"));
                    }
                }
                if !time_signature_changes.is_empty() {
                    let changes = time_signature_changes
                        .iter()
                        .map(|c| format!("({:?}, {:?}, {:?})", c.beat, c.numerator, c.denominator))
                        .collect::<Vec<_>>()
                        .join(", ");
                    expr.push_str(&format!(".time_signature_changes(vec![{changes}])"));
                }
                if let Some(z) = zoom {
                    expr.push_str(&format!(".zoom({z:?})"));
                }
                if let Some(o) = offset {
                    expr.push_str(&format!(".offset({o:?})"));
                }
                if !markers.is_empty() {
                    let items = markers
                        .iter()
                        .map(|m| {
                            let mut item = format!(
                                "ame_ui::view::TimelineMarker::new({:?}, {:?})",
                                m.time, m.label
                            );
                            if let Some(end) = m.end {
                                item.push_str(&format!(".with_end({end:?})"));
                            }
                            if let Some(color) = &m.color {
                                item.push_str(&format!(".with_color({color:?})"));
                            }
                            item
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    expr.push_str(&format!(".markers(vec![{items}])"));
                }
                if let Some((start, end)) = loop_region {
                    expr.push_str(&format!(".loop_region({start:?}, {end:?})"));
                }
                if *loop_gesture_band {
                    expr.push_str(".loop_gesture_band(true)");
                }
                if let Some((start, end)) = selection {
                    expr.push_str(&format!(".selection({start:?}, {end:?})"));
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                for (interaction, id) in interaction_actions {
                    expr.push_str(&format!(
                        ".interaction_action(ame_ui::view::TimelineInteraction::{interaction:?}, {id:?})"
                    ));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::Timeline({expr})"));
            }
            crate::view::ViewKind::ScrollView {
                height,
                auto_height,
                follow_bottom,
                scroll_to,
                scrollbar,
                ..
            } => {
                let effective_height = if *auto_height { u32::MAX } else { *height };
                self.output.push_str(&format!(
                    "ame_ui::view::View::ScrollView {{ height: {effective_height}, follow_bottom: {follow_bottom}, scroll_to: {scroll_to:?}, children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
                if *scrollbar != crate::view::ScrollbarVisibility::Auto {
                    self.output.push_str(&format!(
                        ".scrollbar(ame_ui::view::ScrollbarVisibility::{scrollbar:?})"
                    ));
                }
            }
            crate::view::ViewKind::CommandPalette {
                commands,
                action_id,
                placeholder,
                autofocus,
            } => {
                let items = commands
                    .iter()
                    .map(|c| {
                        let mut entry =
                            format!("ame_ui::view::CommandEntry::new({:?}, {:?})", c.id, c.label);
                        if let Some(hint) = &c.hint {
                            entry.push_str(&format!(".with_hint({hint:?})"));
                        }
                        if c.disabled {
                            entry.push_str(".with_disabled(true)");
                        }
                        if let Some(cat) = &c.category {
                            entry.push_str(&format!(".with_category({cat:?})"));
                        }
                        if let Some(icon) = &c.icon {
                            entry.push_str(&format!(".with_icon({icon:?})"));
                        }
                        entry
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut expr = format!("ame_ui::view::CommandPaletteView::new(vec![{items}])");
                if let Some(ph) = placeholder {
                    expr.push_str(&format!(".placeholder({ph:?})"));
                }
                if *autofocus {
                    expr.push_str(".autofocus(true)");
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::CommandPalette({expr})"));
            }
            _ => {
                unreachable!("all ViewKind variants are matched exhaustively in StaticViewEmitter")
            }
        }
        Ok(())
    }
}
