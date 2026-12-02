//! Native demo of Ame's canvas HOST INPUT hooks.
//!
//! An audit found these hooks fully wired in the runtime but exercised by no
//! example: on_canvas_pointer_event / on_canvas_scroll / on_canvas_gesture /
//! on_canvas_focus_changed / on_canvas_key_event / on_canvas_ime_event /
//! canvas_ime_cursor_area / canvas_accessibility_items. This example implements
//! all of them on one canvas and paints the resulting state, giving a real
//! host a copy-paste reference.

use ame_ui::{
    app::{
        App, AppEventSender, CanvasAccessibilityItem, CanvasBounds, CanvasContext, CanvasGestureEvent,
        CanvasImeEvent, CanvasItemRole, CanvasKeyEvent, CanvasPointerEvent, CanvasScrollEvent,
        Viewport, WindowConfig,
    },
    view::{View, ViewTree},
};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct CanvasInputApp {
    value: Rc<RefCell<i32>>,
    log: Rc<RefCell<Vec<String>>>,
    focused: Rc<RefCell<bool>>,
    ime: Rc<RefCell<String>>,
    _sender: Option<AppEventSender>,
}

impl CanvasInputApp {
    fn note(&self, what: &str) {
        let mut log = self.log.borrow_mut();
        log.push(what.to_owned());
        if log.len() > 6 {
            log.remove(0);
        }
    }
}

impl App for CanvasInputApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame — Canvas host input hooks".to_owned(),
            ..WindowConfig::default()
        }
    }

    fn on_event_loop_ready(&mut self, sender: AppEventSender) {
        self._sender = Some(sender);
    }

    fn view(&mut self) -> View {
        View::canvas("input-canvas")
    }

    fn on_canvas_pointer_event(&mut self, id: &str, event: CanvasPointerEvent) -> bool {
        if id != "input-canvas" {
            return false;
        }
        self.note(&format!("pointer {:?}", event.phase));
        true
    }

    fn on_canvas_scroll(&mut self, id: &str, event: CanvasScrollEvent) -> bool {
        if id != "input-canvas" {
            return false;
        }
        let delta = event.delta_y.round() as i32;
        *self.value.borrow_mut() += delta;
        self.note(&format!("scroll {delta:+}"));
        true
    }

    fn on_canvas_gesture(&mut self, id: &str, event: CanvasGestureEvent) -> bool {
        if id != "input-canvas" {
            return false;
        }
        self.note(&format!("gesture {:?}", event.gesture));
        true
    }

    fn on_canvas_focus_changed(&mut self, id: &str, focused: bool) {
        if id == "input-canvas" {
            *self.focused.borrow_mut() = focused;
            self.note(&format!("focus {focused}"));
        }
    }

    fn on_canvas_key_event(&mut self, id: &str, event: CanvasKeyEvent) -> bool {
        if id != "input-canvas" || !event.pressed {
            return false;
        }
        if event.key == "ArrowUp" {
            *self.value.borrow_mut() += 1;
        } else if event.key == "ArrowDown" {
            *self.value.borrow_mut() -= 1;
        } else {
            return false;
        }
        self.note(&format!("key {}", event.key));
        true
    }

    fn on_canvas_ime_event(&mut self, id: &str, event: CanvasImeEvent) -> bool {
        if id != "input-canvas" {
            return false;
        }
        match &event {
            CanvasImeEvent::Preedit { text, .. } => {
                *self.ime.borrow_mut() = format!("[{text}]");
            }
            CanvasImeEvent::Commit(text) => {
                *self.ime.borrow_mut() = text.clone();
            }
        }
        self.note("ime event");
        true
    }

    fn canvas_ime_cursor_area(&self, id: &str) -> Option<(f64, f64, f64, f64)> {
        (id == "input-canvas").then_some((12.0, 12.0, 200.0, 28.0))
    }

    fn canvas_accessibility_items(&self, id: &str) -> Vec<CanvasAccessibilityItem> {
        if id != "input-canvas" {
            return Vec::new();
        }
        vec![CanvasAccessibilityItem {
            label: "Value".to_owned(),
            role: CanvasItemRole::Label,
            x: 12.0,
            y: 12.0,
            width: 120.0,
            height: 28.0,
            value: Some(self.value.borrow().to_string()),
            selected: None,
            tooltip: None,
            action: None,
        }]
    }

    fn draw_canvas(
        &mut self,
        canvas_id: &str,
        scene: &mut vello::Scene,
        bounds: CanvasBounds,
        context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
        if canvas_id != "input-canvas" {
            return;
        }
        let value = *self.value.borrow();
        let focused = *self.focused.borrow();
        let ime = self.ime.borrow().clone();
        let log = self.log.borrow().clone();
        let color = vello::peniko::Color::from_rgba8(240, 240, 245, 255);
        context.draw_text(
            scene,
            &bounds,
            &format!("Value: {value}  focused: {focused}  ime: {ime}"),
            f64::from(bounds.x) + 16.0,
            f64::from(bounds.y) + 32.0,
            18.0,
            color,
            None,
        );
        for (index, line) in log.iter().enumerate() {
            context.draw_text(
                scene,
                &bounds,
                line,
                f64::from(bounds.x) + 16.0,
                f64::from(bounds.y) + 64.0 + index as f64 * 22.0,
                13.0,
                color,
                None,
            );
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run(CanvasInputApp::default())
}
