use super::*;

/// Rust-only callbacks attached while a declarative view is lowered.
pub(crate) type MarkerRangeCallback = Box<dyn FnMut(usize, f64, f64)>;

#[derive(Default)]
pub struct ActionRegistry {
    pub(crate) actions: HashMap<ViewId, Box<dyn FnMut(PressEvent)>>,
    pub(crate) button_press_handling: HashMap<ViewId, ButtonPressHandling>,
    pub(crate) text_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) text_submissions: HashMap<ViewId, Box<dyn FnMut()>>,
    pub(crate) text_submission_values: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) text_focus_changes: HashMap<ViewId, Box<dyn FnMut(bool)>>,
    pub(crate) checkbox_changes: HashMap<ViewId, Box<dyn FnMut(bool)>>,
    pub(crate) slider_changes: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    pub(crate) slider_releases: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    pub(crate) timeline_scrubs: HashMap<ViewId, Box<dyn FnMut(f64)>>,
    pub(crate) timeline_zooms: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    pub(crate) timeline_pans: HashMap<ViewId, Box<dyn FnMut(f64)>>,
    pub(crate) timeline_navigations: HashMap<ViewId, Box<dyn FnMut(f32, f64)>>,
    pub(crate) timeline_marker_moves: HashMap<ViewId, Box<dyn FnMut(usize, f64)>>,
    pub(crate) timeline_marker_range_changes: HashMap<ViewId, MarkerRangeCallback>,
    pub(crate) timeline_marker_adds: HashMap<ViewId, Box<dyn FnMut(f64)>>,
    pub(crate) timeline_marker_deletes: HashMap<ViewId, Box<dyn FnMut(usize)>>,
    pub(crate) timeline_loop_changes: HashMap<ViewId, Box<dyn FnMut(f64, f64)>>,
    pub(crate) timeline_selection_changes: HashMap<ViewId, Box<dyn FnMut(f64, f64)>>,
    pub(crate) color_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) color_releases: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) date_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) stepper_changes: HashMap<ViewId, Box<dyn FnMut(f32)>>,
    pub(crate) select_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) palette_queries: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) font_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) gradient_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) curve_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) palette_selections: HashMap<ViewId, Box<dyn FnMut(String)>>,
    pub(crate) split_pane_changes: HashMap<ViewId, Box<dyn FnMut(f32)>>,
}

impl ActionRegistry {
    pub(crate) fn is_empty(&self) -> bool {
        self.actions.is_empty()
            && self.text_changes.is_empty()
            && self.text_submissions.is_empty()
            && self.text_submission_values.is_empty()
            && self.text_focus_changes.is_empty()
            && self.checkbox_changes.is_empty()
            && self.slider_changes.is_empty()
            && self.slider_releases.is_empty()
            && self.timeline_scrubs.is_empty()
            && self.timeline_zooms.is_empty()
            && self.timeline_pans.is_empty()
            && self.timeline_navigations.is_empty()
            && self.timeline_marker_moves.is_empty()
            && self.timeline_marker_range_changes.is_empty()
            && self.timeline_marker_adds.is_empty()
            && self.timeline_marker_deletes.is_empty()
            && self.timeline_loop_changes.is_empty()
            && self.timeline_selection_changes.is_empty()
            && self.color_changes.is_empty()
            && self.color_releases.is_empty()
            && self.date_changes.is_empty()
            && self.stepper_changes.is_empty()
            && self.select_changes.is_empty()
            && self.palette_queries.is_empty()
            && self.font_changes.is_empty()
            && self.gradient_changes.is_empty()
            && self.curve_changes.is_empty()
            && self.palette_selections.is_empty()
            && self.split_pane_changes.is_empty()
    }

    pub fn press_handling(&self, id: ViewId) -> ButtonPressHandling {
        self.button_press_handling
            .get(&id)
            .copied()
            .unwrap_or_default()
    }

    pub fn invoke(&mut self, id: ViewId, event: PressEvent) -> bool {
        if let Some(action) = self.actions.get_mut(&id) {
            action(event);
            true
        } else {
            false
        }
    }

    /// Runs a text field's focus/blur callback with the new focused state.
    pub fn invoke_text_focus_change(&mut self, id: ViewId, focused: bool) -> bool {
        if let Some(action) = self.text_focus_changes.get_mut(&id) {
            action(focused);
            true
        } else {
            false
        }
    }

    pub fn invoke_text_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.text_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_text_submit(&mut self, id: ViewId) -> bool {
        self.invoke_text_submit_with_value(id, None)
    }

    pub fn invoke_text_submit_with_value(&mut self, id: ViewId, value: Option<String>) -> bool {
        let mut invoked = false;
        if let Some(action) = self.text_submissions.get_mut(&id) {
            action();
            invoked = true;
        }
        if let Some(action) = self.text_submission_values.get_mut(&id) {
            action(value.unwrap_or_default());
            invoked = true;
        }
        invoked
    }

    pub fn invoke_checkbox_change(&mut self, id: ViewId, checked: bool) -> bool {
        if let Some(action) = self.checkbox_changes.get_mut(&id) {
            action(checked);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's scrub callback with the new playhead time.
    pub fn invoke_timeline_scrub(&mut self, id: ViewId, time: f64) -> bool {
        if let Some(action) = self.timeline_scrubs.get_mut(&id) {
            action(time);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's zoom callback with the new zoom in px/sec.
    pub fn invoke_timeline_zoom(&mut self, id: ViewId, zoom: f32) -> bool {
        if let Some(action) = self.timeline_zooms.get_mut(&id) {
            action(zoom);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's pan callback with the new pan offset in axis units
    /// (seconds, or beats in beats-domain mode).
    pub fn invoke_timeline_pan(&mut self, id: ViewId, offset: f64) -> bool {
        if let Some(action) = self.timeline_pans.get_mut(&id) {
            action(offset);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's navigation callback with the new zoom and pan offset.
    pub fn invoke_timeline_navigation(&mut self, id: ViewId, zoom: f32, offset: f64) -> bool {
        if let Some(action) = self.timeline_navigations.get_mut(&id) {
            action(zoom, offset);
            true
        } else {
            false
        }
    }

    /// Runs a curve editor's change callback with the JSON points string.
    pub fn invoke_curve_change(&mut self, id: ViewId, json: String) -> bool {
        if let Some(action) = self.curve_changes.get_mut(&id) {
            action(json);
            true
        } else {
            false
        }
    }

    /// Runs a gradient picker's change callback with the CSS gradient string.
    pub fn invoke_gradient_change(&mut self, id: ViewId, css: String) -> bool {
        if let Some(action) = self.gradient_changes.get_mut(&id) {
            action(css);
            true
        } else {
            false
        }
    }

    /// Runs a font picker's change callback with the chosen family name.
    pub fn invoke_font_change(&mut self, id: ViewId, family: String) -> bool {
        if let Some(action) = self.font_changes.get_mut(&id) {
            action(family);
            true
        } else {
            false
        }
    }

    /// Runs a command palette's query callback with the new query text.
    pub fn invoke_palette_query(&mut self, id: ViewId, query: String) -> bool {
        if let Some(action) = self.palette_queries.get_mut(&id) {
            action(query);
            true
        } else {
            false
        }
    }

    /// Runs a command palette's selection callback with the chosen command id.
    pub fn invoke_palette_selection(&mut self, id: ViewId, command_id: String) -> bool {
        if let Some(action) = self.palette_selections.get_mut(&id) {
            action(command_id);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's marker move callback with marker index and the updated position.
    pub fn invoke_timeline_marker_move(&mut self, id: ViewId, index: usize, time: f64) -> bool {
        if let Some(action) = self.timeline_marker_moves.get_mut(&id) {
            action(index, time);
            true
        } else {
            false
        }
    }

    pub fn invoke_timeline_marker_range_change(
        &mut self,
        id: ViewId,
        index: usize,
        start: f64,
        end: f64,
    ) -> bool {
        if let Some(action) = self.timeline_marker_range_changes.get_mut(&id) {
            action(index, start, end);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's marker add callback with the requested position.
    pub fn invoke_timeline_marker_add(&mut self, id: ViewId, time: f64) -> bool {
        if let Some(action) = self.timeline_marker_adds.get_mut(&id) {
            action(time);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's marker delete callback with the marker index.
    pub fn invoke_timeline_marker_delete(&mut self, id: ViewId, index: usize) -> bool {
        if let Some(action) = self.timeline_marker_deletes.get_mut(&id) {
            action(index);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's loop region callback with updated (start, end) positions.
    pub fn invoke_timeline_loop_change(&mut self, id: ViewId, start: f64, end: f64) -> bool {
        if let Some(action) = self.timeline_loop_changes.get_mut(&id) {
            action(start, end);
            true
        } else {
            false
        }
    }

    /// Runs a timeline's selection callback with updated (start, end) positions.
    pub fn invoke_timeline_selection_change(&mut self, id: ViewId, start: f64, end: f64) -> bool {
        if let Some(action) = self.timeline_selection_changes.get_mut(&id) {
            action(start, end);
            true
        } else {
            false
        }
    }

    /// Runs the slider's release/commit callback once per gesture end.
    pub fn invoke_slider_release(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.slider_releases.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_slider_change(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.slider_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_stepper_change(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.stepper_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_date_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.date_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_color_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.color_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    /// Runs the color picker's release/commit callback once per gesture end.
    pub fn invoke_color_release(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.color_releases.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_select_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.select_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }

    pub fn invoke_split_pane_change(&mut self, id: ViewId, value: f32) -> bool {
        if let Some(action) = self.split_pane_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }
}

pub struct BuiltView {
    pub tree: ViewTree,
    pub actions: ActionRegistry,
}

impl View {
    pub fn build(self) -> Result<BuiltView, ViewBuildError> {
        let mut next_id = 0;
        let mut actions = ActionRegistry::default();
        let root = builder::build_node(self, &mut next_id, &mut actions, &NodePath::default())?;
        let tree = ViewTree {
            version: ViewTree::CURRENT_VERSION,
            root,
        };
        tree.validate_built().map_err(ViewBuildError::InvalidTree)?;
        Ok(BuiltView { tree, actions })
    }
}
