use super::clipboard::{ClipboardCommand, clipboard_command};
use super::*;

use crate::{
    event::{AmeEvent, KeyModifiers},
    view::{ButtonView, CheckboxView, TextAreaView, View},
};
use winit::dpi::PhysicalSize;

struct RecordingApp {
    events: Vec<AmeEvent>,
}

#[derive(Default)]
struct MemoryClipboard {
    text: Option<String>,
    fail_writes: bool,
    html: Option<String>,
    rtf: Option<String>,
}

impl ClipboardAccess for MemoryClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Ok(self.text.clone())
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        if self.fail_writes {
            return Err("clipboard is read-only".to_owned());
        }
        self.text = Some(text);
        Ok(())
    }

    fn get_html(&mut self) -> Result<Option<String>, String> {
        Ok(self.html.clone())
    }

    fn set_html(&mut self, html: String) -> Result<(), String> {
        if self.fail_writes {
            return Err("clipboard is read-only".to_owned());
        }
        self.html = Some(html);
        Ok(())
    }

    fn get_rtf(&mut self) -> Result<Option<String>, String> {
        Ok(self.rtf.clone())
    }

    fn set_rtf(&mut self, rtf: String) -> Result<(), String> {
        if self.fail_writes {
            return Err("clipboard is read-only".to_owned());
        }
        self.rtf = Some(rtf);
        Ok(())
    }
}

impl App for RecordingApp {
    fn on_event(&mut self, event: &AmeEvent) {
        self.events.push(event.clone());
    }
}

fn lay_out_single_canvas<A: App>(
    app: &mut AmeApplication<A>,
    canvas_id: &str,
) -> crate::app::CanvasBounds {
    let tree = View::Canvas(canvas_id.to_owned())
        .frame(Some(120), Some(80))
        .build()
        .expect("canvas tree builds")
        .tree;
    let mut scene = vello::Scene::new();
    app.widgets
        .draw_with_canvas(
            &mut scene,
            &tree,
            crate::app::Viewport {
                width: 300,
                height: 200,
            },
            &mut app.view_state,
            &crate::theme::Theme::default(),
            1.0,
            |_, _, _| {},
        )
        .expect("canvas lays out");
    app.widgets
        .canvas_bounds(canvas_id)
        .expect("canvas bounds recorded")
}

struct RecordingCanvasScrollApp {
    events: Vec<crate::app::CanvasScrollEvent>,
    consume: bool,
}

impl App for RecordingCanvasScrollApp {
    fn on_canvas_scroll(&mut self, _canvas_id: &str, event: crate::app::CanvasScrollEvent) -> bool {
        self.events.push(event);
        self.consume
    }
}

struct RecordingCanvasGestureApp {
    events: Vec<crate::app::CanvasGestureEvent>,
    consume: bool,
}

impl App for RecordingCanvasGestureApp {
    fn on_canvas_gesture(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasGestureEvent,
    ) -> bool {
        self.events.push(event);
        self.consume
    }
}

struct RecordingCanvasKeyboardApp {
    keys: Vec<crate::app::CanvasKeyEvent>,
    focus: Vec<bool>,
}

impl App for RecordingCanvasKeyboardApp {
    fn on_canvas_pointer_event(
        &mut self,
        _canvas_id: &str,
        event: crate::app::CanvasPointerEvent,
    ) -> bool {
        event.phase == crate::app::CanvasPointerPhase::Down
    }

    fn on_canvas_focus_changed(&mut self, _canvas_id: &str, focused: bool) {
        self.focus.push(focused);
    }

    fn on_canvas_key_event(&mut self, _canvas_id: &str, event: crate::app::CanvasKeyEvent) -> bool {
        self.keys.push(event);
        true
    }
}

#[path = "tests/grp01.rs"]
mod grp01;
#[path = "tests/grp01b.rs"]
mod grp01b;
#[path = "tests/grp01c.rs"]
mod grp01c;
#[path = "tests/grp02.rs"]
mod grp02;
#[path = "tests/grp02b.rs"]
mod grp02b;
