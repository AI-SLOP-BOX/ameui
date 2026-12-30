use super::*;
use crate::app::{CanvasAccessibilityAction, CanvasItemRole};

pub(crate) fn step_canvas_item_focus(
    items_len: usize,
    current: Option<usize>,
    backwards: bool,
) -> Option<usize> {
    if items_len == 0 {
        return None;
    }
    Some(match current {
        None => {
            if backwards {
                items_len - 1
            } else {
                0
            }
        }
        Some(idx) if idx >= items_len => {
            if backwards {
                items_len - 1
            } else {
                0
            }
        }
        Some(idx) => {
            if backwards {
                if idx == 0 { items_len - 1 } else { idx - 1 }
            } else {
                (idx + 1) % items_len
            }
        }
    })
}

pub(crate) fn map_accesskit_action_to_canvas(
    action: accesskit::Action,
    data: Option<&accesskit::ActionData>,
) -> Option<CanvasAccessibilityAction> {
    match action {
        accesskit::Action::Focus => Some(CanvasAccessibilityAction::Focus),
        accesskit::Action::Click => Some(CanvasAccessibilityAction::Click),
        accesskit::Action::Increment => Some(CanvasAccessibilityAction::Increment),
        accesskit::Action::Decrement => Some(CanvasAccessibilityAction::Decrement),
        accesskit::Action::SetValue => match data {
            Some(accesskit::ActionData::Value(text)) => {
                Some(CanvasAccessibilityAction::SetValue(text.to_string()))
            }
            Some(accesskit::ActionData::NumericValue(num)) => {
                Some(CanvasAccessibilityAction::SetValue(num.to_string()))
            }
            _ => None,
        },
        _ => None,
    }
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn handle_canvas_accessibility_action(
        &mut self,
        request: &accesskit::ActionRequest,
    ) -> bool {
        let Some((canvas_id, item_index)) = self
            .widgets
            .canvas_item_a11y_targets
            .get(&request.target_node)
            .cloned()
        else {
            return false;
        };
        let items = self.app.canvas_accessibility_items(&canvas_id);
        let Some(item) = items.get(item_index).cloned() else {
            return false;
        };
        let Some(mapped) = map_accesskit_action_to_canvas(request.action, request.data.as_ref())
        else {
            return false;
        };
        if matches!(mapped, CanvasAccessibilityAction::Focus) {
            if self.widgets.clear_focus() {
                self.notify_text_focus_transitions();
            }
            self.ime_composing = false;
            self.last_ime_commit_at = None;
            self.widgets.focused_canvas_item = Some((canvas_id.clone(), item_index));
            self.canvas_pointer_focus = Some(canvas_id.clone());
        }
        let handled = self
            .app
            .on_canvas_item_action(&canvas_id, item_index, &item, mapped);
        if (handled || matches!(request.action, accesskit::Action::Focus))
            && let Some(window) = &self.window
        {
            window.request_redraw();
        }
        true
    }

    pub(crate) fn handle_focused_canvas_item_key(
        &mut self,
        key: &str,
        pressed: bool,
        shift: bool,
    ) -> bool {
        if !pressed {
            return false;
        }
        let active_canvas = self
            .widgets
            .focused_canvas_item
            .as_ref()
            .map(|(id, _)| id.clone())
            .or_else(|| self.canvas_pointer_focus.clone());
        let Some(canvas_id) = active_canvas else {
            return false;
        };
        let items = self.app.canvas_accessibility_items(&canvas_id);
        if items.is_empty() {
            return false;
        }
        if key == "Named(Tab)" {
            let current = self
                .widgets
                .focused_canvas_item
                .as_ref()
                .filter(|(id, _)| id == &canvas_id)
                .map(|(_, idx)| *idx);
            if let Some(next_idx) = step_canvas_item_focus(items.len(), current, shift)
                && let Some(item) = items.get(next_idx)
            {
                self.widgets.focused_canvas_item = Some((canvas_id.clone(), next_idx));
                let _ = self.app.on_canvas_item_action(
                    &canvas_id,
                    next_idx,
                    item,
                    CanvasAccessibilityAction::Focus,
                );
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                return true;
            }
            return false;
        }

        let Some((focused_id, idx)) = self.widgets.focused_canvas_item.clone() else {
            return false;
        };
        if focused_id != canvas_id {
            return false;
        }
        let Some(item) = items.get(idx).cloned() else {
            return false;
        };
        let action = match (key, item.role) {
            (
                "Named(Enter)" | "Named(Space)",
                CanvasItemRole::Button | CanvasItemRole::CheckBox,
            ) => Some(CanvasAccessibilityAction::Click),
            ("Named(ArrowUp)" | "Named(ArrowRight)", CanvasItemRole::Slider) => {
                Some(CanvasAccessibilityAction::Increment)
            }
            ("Named(ArrowDown)" | "Named(ArrowLeft)", CanvasItemRole::Slider) => {
                Some(CanvasAccessibilityAction::Decrement)
            }
            _ => None,
        };
        if let Some(action) = action {
            let handled = self
                .app
                .on_canvas_item_action(&canvas_id, idx, &item, action);
            if handled && let Some(window) = &self.window {
                window.request_redraw();
            }
            return handled;
        }
        false
    }
}

pub(crate) fn draw_focused_canvas_item_ring_for<A: App + ?Sized>(
    widgets: &WidgetRenderer,
    app: &A,
    scene: &mut vello::Scene,
    theme: &crate::theme::Theme,
) {
    let Some((canvas_id, idx)) = &widgets.focused_canvas_item else {
        return;
    };
    let Some(slot) = widgets.canvas_bounds(canvas_id) else {
        return;
    };
    let items = app.canvas_accessibility_items(canvas_id);
    let Some(item) = items.get(*idx) else {
        return;
    };
    draw_canvas_item_focus_ring_rect(
        scene,
        f64::from(slot.x + item.x),
        f64::from(slot.y + item.y),
        f64::from(item.width.max(1.0)),
        f64::from(item.height.max(1.0)),
        theme,
    );
}

pub(crate) fn draw_canvas_item_focus_ring_rect(
    scene: &mut vello::Scene,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    theme: &crate::theme::Theme,
) {
    let rect = vello::kurbo::RoundedRect::new(x, y, x + width, y + height, 4.0);
    scene.stroke(
        &vello::kurbo::Stroke::new(2.0),
        vello::kurbo::Affine::IDENTITY,
        theme.accent,
        None,
        &rect,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::CanvasAccessibilityItem;
    use crate::view::View;

    struct CanvasA11yTestApp {
        clicks: usize,
        slider_value: i32,
        focused_labels: Vec<String>,
    }

    impl App for CanvasA11yTestApp {
        fn view(&mut self) -> View {
            View::canvas("mixer")
        }

        fn canvas_accessibility_items(&self, canvas_id: &str) -> Vec<CanvasAccessibilityItem> {
            if canvas_id != "mixer" {
                return Vec::new();
            }
            vec![
                CanvasAccessibilityItem {
                    label: "Mute".into(),
                    role: CanvasItemRole::Button,
                    x: 10.0,
                    y: 12.0,
                    width: 48.0,
                    height: 24.0,
                    value: None,
                    selected: None,
                    tooltip: None,
                    action: None,
                },
                CanvasAccessibilityItem {
                    label: "Gain".into(),
                    role: CanvasItemRole::Slider,
                    x: 70.0,
                    y: 12.0,
                    width: 80.0,
                    height: 24.0,
                    value: Some(format!("{} dB", self.slider_value)),
                    selected: None,
                    tooltip: None,
                    action: None,
                },
            ]
        }

        fn on_canvas_item_action(
            &mut self,
            _canvas_id: &str,
            _item_index: usize,
            item: &CanvasAccessibilityItem,
            action: CanvasAccessibilityAction,
        ) -> bool {
            match action {
                CanvasAccessibilityAction::Focus => {
                    self.focused_labels.push(item.label.clone());
                    true
                }
                CanvasAccessibilityAction::Click => {
                    self.clicks += 1;
                    true
                }
                CanvasAccessibilityAction::Increment => {
                    self.slider_value += 1;
                    true
                }
                CanvasAccessibilityAction::Decrement => {
                    self.slider_value -= 1;
                    true
                }
                CanvasAccessibilityAction::SetValue(v) => {
                    if let Ok(parsed) = v.parse::<i32>() {
                        self.slider_value = parsed;
                        true
                    } else {
                        false
                    }
                }
            }
        }
    }

    #[test]
    fn stale_canvas_item_focus_step_stays_in_bounds() {
        assert_eq!(step_canvas_item_focus(2, Some(5), false), Some(0));
        assert_eq!(step_canvas_item_focus(2, Some(5), true), Some(1));
        assert_eq!(step_canvas_item_focus(0, Some(1), false), None);
        for backwards in [false, true] {
            let next = step_canvas_item_focus(3, Some(9), backwards).expect("next item");
            assert!(next < 3);
        }
    }

    #[test]
    fn canvas_a11y_items_support_activation_slider_increment_and_tab_focus_ring() {
        let state_context = StateContext::default();
        let view_state = state_context.view_state_store();
        let mut app = AmeApplication::new(
            CanvasA11yTestApp {
                clicks: 0,
                slider_value: -6,
                focused_labels: Vec::new(),
            },
            state_context.clone(),
            view_state,
        );
        let built = app.app.view().build().expect("view builds");
        let mut scene = vello::Scene::new();
        app.widgets
            .draw(
                &mut scene,
                &built.tree,
                Viewport {
                    width: 320,
                    height: 120,
                },
                &mut app.view_state,
                &crate::theme::Theme::dark(),
                1.0,
            )
            .expect("canvas draws");
        let mut canvas_items = HashMap::new();
        canvas_items.insert(
            "mixer".to_owned(),
            app.app.canvas_accessibility_items("mixer"),
        );
        let update = app
            .widgets
            .accessibility_tree_update(&built.tree, "Mixer", &canvas_items);

        let button_node_id = update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Mute"))
            .map(|(id, _)| *id)
            .expect("Mute node exists");
        let slider_node_id = update
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some("Gain"))
            .map(|(id, _)| *id)
            .expect("Gain node exists");

        app.handle_accessibility_action(accesskit::ActionRequest {
            action: accesskit::Action::Click,
            target_tree: accesskit::TreeId::ROOT,
            target_node: button_node_id,
            data: None,
        });
        assert_eq!(app.app.clicks, 1);

        app.handle_accessibility_action(accesskit::ActionRequest {
            action: accesskit::Action::Increment,
            target_tree: accesskit::TreeId::ROOT,
            target_node: slider_node_id,
            data: None,
        });
        assert_eq!(app.app.slider_value, -5);

        let mut next_items = HashMap::new();
        next_items.insert(
            "mixer".to_owned(),
            app.app.canvas_accessibility_items("mixer"),
        );
        let next_update = app
            .widgets
            .accessibility_tree_update(&built.tree, "Mixer", &next_items);
        let gain_node = next_update
            .nodes
            .iter()
            .find(|(id, _)| *id == slider_node_id)
            .map(|(_, node)| node)
            .expect("Gain node present");
        assert_eq!(gain_node.value(), Some("-5 dB"));

        app.canvas_pointer_focus = Some("mixer".to_owned());
        assert!(app.handle_focused_canvas_item_key("Named(Tab)", true, false));
        assert_eq!(
            app.widgets.focused_canvas_item,
            Some(("mixer".to_owned(), 0))
        );
        assert!(app.handle_focused_canvas_item_key("Named(Tab)", true, false));
        assert_eq!(
            app.widgets.focused_canvas_item,
            Some(("mixer".to_owned(), 1))
        );
        assert_eq!(app.app.focused_labels, vec!["Mute", "Gain"]);

        let mut ring_scene = vello::Scene::new();
        draw_focused_canvas_item_ring_for(
            &app.widgets,
            &app.app,
            &mut ring_scene,
            &crate::theme::Theme::dark(),
        );
        assert!(!ring_scene.encoding().is_empty());
    }
}
