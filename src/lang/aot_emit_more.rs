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
                disabled,
                action_id,
                ..
            } => {
                let mut expr = format!(
                    "ame_ui::view::TimelineView::new({playhead:?}, {duration:?}, {height:?}).disabled({disabled:?})"
                );
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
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
            } => {
                self.output.push_str(&format!(
                    "ame_ui::view::View::ScrollView {{ height: {height}, auto_height: {auto_height}, follow_bottom: {follow_bottom}, scroll_to: {scroll_to:?}, scrollbar: ame_ui::view::ScrollbarVisibility::{scrollbar:?}, children: vec!["
                ));
                self.emit_children(node)?;
                self.output.push_str("] }");
            }
            crate::view::ViewKind::CommandPalette {
                commands,
                action_id,
                placeholder,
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
                        entry
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut expr = format!("ame_ui::view::CommandPaletteView::new(vec![{items}])");
                if let Some(ph) = placeholder {
                    expr.push_str(&format!(".placeholder({ph:?})"));
                }
                if let Some(id) = action_id {
                    expr.push_str(&format!(".action_id({id:?})"));
                }
                self.output
                    .push_str(&format!("ame_ui::view::View::CommandPalette({expr})"));
            }
            _ => unreachable!("all ViewKind variants are matched exhaustively in StaticViewEmitter"),
        }
        Ok(())
    }
}
