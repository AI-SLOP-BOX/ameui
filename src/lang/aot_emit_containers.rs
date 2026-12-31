use super::{Diagnostic, StaticViewEmitter, diag, opt_bool, opt_f32, opt_string, opt_u32};

fn opt_corner_radii(value: Option<[f32; 4]>) -> String {
    match value {
        Some(r) => format!("Some([{:?}, {:?}, {:?}, {:?}])", r[0], r[1], r[2], r[3]),
        None => "None".to_owned(),
    }
}

impl StaticViewEmitter {
    pub(super) fn emit_container_node(
        &mut self,
        node: &crate::view::ViewNode,
    ) -> Result<(), Diagnostic> {
        match &node.kind {
            crate::view::ViewKind::Card => {
                self.output.push_str("ame_ui::view::View::Card(vec![");
                self.emit_children(node)?;
                self.output.push_str("])");
            }
            crate::view::ViewKind::CardStyled {
                padding,
                spacing,
                hover_color,
                hover_border_color,
                hover_duration_ms,
                hover_easing,
                hover_elevation,
                hover_strength,
                hover_scale,
                background_color,
                border_color,
                radius,
                corner_radii,
                border,
                border_width,
                corner_smoothing,
                shadows,
            } => {
                let pad = opt_u32(*padding);
                let sp = opt_u32(*spacing);
                let hc = opt_string(hover_color.as_deref());
                let hbc = opt_string(hover_border_color.as_deref());
                let hdm = opt_u32(*hover_duration_ms);
                let he = opt_easing(hover_easing.as_ref());
                let hel = opt_f32(*hover_elevation);
                let hst = opt_f32(*hover_strength);
                let hsc = opt_f32(*hover_scale);
                let bg = opt_string(background_color.as_deref());
                let bc = opt_string(border_color.as_deref());
                let rad = opt_f32(*radius);
                let cr = opt_corner_radii(*corner_radii);
                let brd = opt_bool(*border);
                let bw = opt_f32(*border_width);
                let cs = opt_f32(*corner_smoothing);
                let sh = opt_shadows(shadows.as_ref());
                self.output
                    .push_str("ame_ui::view::View::CardStyled { children: vec![");
                self.emit_children(node)?;
                self.output.push_str(&format!(
                    "], padding: {pad}, spacing: {sp}, hover_color: {hc}, hover_border_color: {hbc}, hover_duration_ms: {hdm}, hover_easing: {he}, hover_elevation: {hel}, hover_strength: {hst}, hover_scale: {hsc}, background_color: {bg}, border_color: {bc}, radius: {rad}, corner_radii: {cr}, border: {brd}, border_width: {bw}, corner_smoothing: {cs}, shadows: {sh} }}"
                ));
            }
            crate::view::ViewKind::VStack => self.emit_spaced_container("VStack", node)?,
            crate::view::ViewKind::HStack => self.emit_spaced_container("HStack", node)?,
            crate::view::ViewKind::ForEach => self.emit_spaced_container("VStack", node)?,
            crate::view::ViewKind::Stack {
                axis: crate::view::StackAxis::Vertical,
                spacing,
            } => {
                self.write_stack(&crate::view::StackAxis::Vertical, "VStack", *spacing, node)?;
            }
            crate::view::ViewKind::Stack {
                axis: crate::view::StackAxis::Horizontal,
                spacing,
            } => {
                self.write_stack(
                    &crate::view::StackAxis::Horizontal,
                    "HStack",
                    *spacing,
                    node,
                )?;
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
            crate::view::ViewKind::ZStack => self.emit_spaced_container("ZStack", node)?,
            crate::view::ViewKind::Center => self.emit_spaced_container("Center", node)?,
            crate::view::ViewKind::Spacer => self.emit_leaf("Spacer", ""),
            crate::view::ViewKind::HorizontalScrollView {
                width,
                id,
                scroll_to,
                scrollbar,
                ..
            } => {
                if let Some(id) = id {
                    self.output.push_str(&format!(
                        "ame_ui::view::View::HorizontalScrollViewSynced {{ width: {width}, id: {id:?}.to_owned(), scroll_to: {scroll_to:?}, children: vec!["
                    ));
                } else {
                    self.output.push_str(&format!(
                        "ame_ui::view::View::HorizontalScrollView {{ width: {width}, scroll_to: {scroll_to:?}, children: vec!["
                    ));
                }
                self.emit_children(node)?;
                self.output.push_str(&format!(
                    "] }}.scrollbar(ame_ui::view::ScrollbarVisibility::{scrollbar:?})"
                ));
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
            crate::view::ViewKind::Opacity { opacity, animation } => {
                let anim = opt_animation(animation.as_ref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::Opacity {{ opacity: {opacity:?}, animation: {anim}, child: Box::new("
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
            crate::view::ViewKind::Frame {
                width,
                height,
                animation,
            } => {
                let width = opt_u32(*width);
                let height = opt_u32(*height);
                let anim = opt_animation(animation.as_ref());
                self.output.push_str(&format!(
                    "ame_ui::view::View::Frame {{ width: {width}, height: {height}, animation: {anim}, child: Box::new("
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
                total_count,
                start_index,
                source_id,
                grid,
                variable_height,
                scrollbar,
            } => {
                let src = opt_string(source_id.as_deref());
                let grd = opt_adaptive_grid(grid.as_ref());
                let sb = format!("ame_ui::view::ScrollbarVisibility::{scrollbar:?}");
                self.output.push_str(&format!(
                    "ame_ui::view::View::VirtualList {{ height: {height}, row_height: {row_height}, overscan: {overscan}, total_count: {total_count}, start_index: {start_index}, source_id: {src}, grid: {grd}, variable_height: {variable_height}, scrollbar: {sb}, children: vec!["
                ));
                for (i, child) in node.children.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.output
                        .push_str(&format!("(ame_ui::view::StableKey::from({i}u64), "));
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
                total_count,
                start_index,
                source_id,
                scrollbar,
            } => {
                let iw = opt_u32(*item_width);
                let src = opt_string(source_id.as_deref());
                let sb = format!("ame_ui::view::ScrollbarVisibility::{scrollbar:?}");
                self.output.push_str(&format!(
                    "ame_ui::view::View::HorizontalVirtualList {{ width: {width}, height: {height}, item_width: {iw}, variable_width: {variable_width}, overscan: {overscan}, total_count: {total_count}, start_index: {start_index}, source_id: {src}, scrollbar: {sb}, children: vec!["
                ));
                for (i, child) in node.children.iter().enumerate() {
                    if i > 0 {
                        self.output.push_str(", ");
                    }
                    self.output
                        .push_str(&format!("(ame_ui::view::StableKey::from({i}u64), "));
                    self.emit_node(child)?;
                    self.output.push(')');
                }
                self.output.push_str("] }");
            }
            crate::view::ViewKind::SyncScroll {
                views,
                proportional,
            } => {
                let views_lit = views
                    .iter()
                    .map(|v| format!("{v:?}.to_owned()"))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.output.push_str(&format!(
                    "ame_ui::view::View::SyncScroll {{ views: vec![{views_lit}], proportional: {proportional}, child: Box::new("
                ));
                self.emit_unique_child(node)?;
                self.output.push_str(") }");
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
            _ => unreachable!("non-container ViewKind routed to emit_container_node"),
        }
        Ok(())
    }
}

fn opt_easing(easing: Option<&crate::view::Easing>) -> String {
    match easing {
        Some(e) => format!("Some(ame_ui::view::Easing::{e:?})"),
        None => "None".to_owned(),
    }
}

fn opt_animation(anim: Option<&crate::view::AnimationSpec>) -> String {
    let Some(spec) = anim else {
        return "None".to_owned();
    };
    let keyframes = spec
        .keyframes
        .iter()
        .map(|k| {
            format!(
                "ame_ui::view::Keyframe {{ at_ms: {}, value: {:?}, easing: {} }}",
                k.at_ms,
                k.value,
                opt_easing(k.easing.as_ref())
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "Some(ame_ui::view::AnimationSpec {{ duration_ms: {}, easing: ame_ui::view::Easing::{:?}, keyframes: vec![{}], delay_ms: {} }})",
        spec.duration_ms, spec.easing, keyframes, spec.delay_ms
    )
}

fn opt_shadows(shadows: Option<&crate::view::ShadowEffects>) -> String {
    let Some(effects) = shadows else {
        return "None".to_owned();
    };
    let inner = match &effects.inner {
        Some(i) => format!(
            "Some(ame_ui::view::InnerShadowSpec {{ color: {:?}.to_owned(), blur: {:?}, offset: {:?} }})",
            i.color, i.blur, i.offset
        ),
        None => "None".to_owned(),
    };
    let soft = match &effects.soft {
        Some(s) => format!(
            "Some(ame_ui::view::SoftShadowSpec {{ key_offset: {:?}, key_blur: {:?}, key_alpha: {}, ambient_blur: {:?}, ambient_alpha: {} }})",
            s.key_offset, s.key_blur, s.key_alpha, s.ambient_blur, s.ambient_alpha
        ),
        None => "None".to_owned(),
    };
    format!("Some(ame_ui::view::ShadowEffects {{ inner: {inner}, soft: {soft} }})")
}

fn opt_adaptive_grid(grid: Option<&crate::view::AdaptiveGridSpec>) -> String {
    let Some(g) = grid else {
        return "None".to_owned();
    };
    format!(
        "Some(ame_ui::view::AdaptiveGridSpec {{ min_item_width: {}, max_item_width: {}, max_columns: {}, spacing: {} }})",
        g.min_item_width,
        opt_u32(g.max_item_width),
        g.max_columns,
        g.spacing
    )
}

#[cfg(test)]
mod corner_radii_tests {
    use super::opt_corner_radii;

    #[test]
    fn opt_corner_radii_emits_valid_f32_literals() {
        assert_eq!(
            opt_corner_radii(Some([8.0, 8.0, 0.0, 0.0])),
            "Some([8.0, 8.0, 0.0, 0.0])"
        );
        assert_eq!(
            opt_corner_radii(Some([1.5, 2.25, 0.0, 4.0])),
            "Some([1.5, 2.25, 0.0, 4.0])"
        );
        assert_eq!(opt_corner_radii(None), "None");
    }
}
