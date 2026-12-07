//! Focus-sensitive interaction state, split out of `AmeApplication`.
//!
//! These flags are mutated by several event paths (pointer, key, focus loss).
//! Keeping them in dedicated machines makes the "window lost focus" reset one
//! call instead of a list of flags that is easy to forget.

use super::*;

/// Text selection gesture state. Only one selection stroke can be active; a
/// focus loss must cancel it together with its pending click/double-click
/// bookkeeping.
#[derive(Clone, Default)]
pub(crate) struct TextSelectionMachine {
    pub(crate) selecting_text: bool,
    pub(crate) text_drag_origin: Option<(f64, f64)>,
    pub(crate) block_text_selection: bool,
    pub(crate) selection_granularity: u8,
    pub(crate) last_text_click: Option<TextClickState>,
    pub(crate) last_slider_click: Option<(
        crate::view::ViewId,
        crate::wasm_time::Instant,
        f64,
        f64,
        u8,
    )>,
}

impl TextSelectionMachine {
    /// Cancel every in-flight text gesture. Called on focus loss so no stale
    /// drag origin or suppressed-click flag survives into the next focus.
    pub(crate) fn cancel(&mut self) {
        self.selecting_text = false;
        self.text_drag_origin = None;
        self.block_text_selection = false;
        self.selection_granularity = 1;
        self.last_text_click = None;
        self.last_slider_click = None;
    }
}

/// Space-key panning and pointer capture state. Focus loss must release both,
/// otherwise the next focus starts with a phantom pan or a suppressed click.
#[derive(Clone, Default)]
pub(crate) struct PointerGestureMachine {
    pub(crate) space_pan_active: bool,
    pub(crate) suppress_scroll_stop_click: bool,
    pub(crate) native_pointer_confined: bool,
    pub(crate) last_touch_position: Option<(f64, f64)>,
    pub(crate) active_touch: Option<ActiveTouch>,
}

impl PointerGestureMachine {
    pub(crate) fn cancel(&mut self) {
        self.space_pan_active = false;
        self.suppress_scroll_stop_click = false;
        self.native_pointer_confined = false;
        self.active_touch = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_loss_cancels_text_and_pointer_gestures() {
        let mut text = TextSelectionMachine {
            selecting_text: true,
            text_drag_origin: Some((12.0, 34.0)),
            block_text_selection: true,
            selection_granularity: 2,
            last_text_click: Some(TextClickState {
                at: crate::wasm_time::Instant::now(),
                x: 1.0,
                y: 2.0,
                field_id: crate::view::ViewId(1),
                count: 1,
            }),
            last_slider_click: Some((
                crate::view::ViewId(1),
                crate::wasm_time::Instant::now(),
                1.0,
                2.0,
                0,
            )),
        };
        text.cancel();
        assert!(!text.selecting_text);
        assert!(text.text_drag_origin.is_none());
        assert!(!text.block_text_selection);
        assert!(text.last_text_click.is_none());
        assert!(text.last_slider_click.is_none());

        let mut pointer = PointerGestureMachine {
            space_pan_active: true,
            suppress_scroll_stop_click: true,
            native_pointer_confined: true,
            last_touch_position: Some((4.0, 5.0)),
            active_touch: Some(ActiveTouch {
                pointer_id: 1,
                pressure: None,
                start_x: 0.0,
                start_y: 0.0,
                last_x: 0.0,
                last_y: 0.0,
                move_delta_x: 0.0,
                move_delta_y: 0.0,
                scroll_candidate: false,
                scroll_claimed: false,
                scrolling: false,
            }),
        };
        pointer.cancel();
        assert!(!pointer.space_pan_active);
        assert!(!pointer.suppress_scroll_stop_click);
        assert!(!pointer.native_pointer_confined);
        assert!(pointer.active_touch.is_none());
    }
}
