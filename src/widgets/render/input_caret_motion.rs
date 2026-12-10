use super::*;

impl WidgetRenderer {
    /// REQ-456: last painted caret-bar x (headless pins observe glides here).
    #[doc(hidden)]
    pub fn painted_caret_x(&self, id: ViewId) -> Option<f32> {
        let field = self
            .text_field_bounds
            .iter()
            .find(|bounds| bounds.id == id)?;
        let now = self.animation_now();
        field.editor.with(|state| {
            let motion = state.caret_paint_motion.as_ref()?;
            let elapsed = now.saturating_duration_since(motion.started).as_millis() as u64;
            Some(motion.origin_x + motion.motion.sample(elapsed))
        })
    }

    /// Whether a text field still has a painted caret glide to finish. The
    /// harness uses this to bypass scene caching while the bar is moving.
    pub(crate) fn caret_motion_is_active(&self) -> bool {
        self.text_field_bounds.iter().any(|field| {
            field.editor.with(|state| {
                state
                    .caret_paint_motion
                    .as_ref()
                    .is_some_and(|motion| !motion.painted_settled)
            })
        })
    }
}

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn register_text_input_metadata(
        &mut self,
        node: &ViewNode,
        value: &str,
        multiline: bool,
        disabled: bool,
        read_only: bool,
        password: bool,
        editor_font_size: f32,
        editor: State<TextEditorState>,
        x: f32,
        y: f32,
        bounds: &crate::layout::LayoutBox,
    ) {
        if self.preserve_interaction_metadata {
            return;
        }
        super::drag_value::register_scrub_target(self, node, value, x, y, &bounds.size);
        self.text_field_bounds.push(TextFieldBounds {
            id: node.id,
            identity: node.identity.clone(),
            value: value.to_owned(),
            multiline,
            editable: !disabled && !read_only,
            autofocus: matches!(
                &node.kind,
                ViewKind::TextField {
                    autofocus: true,
                    ..
                }
            ),
            password,
            allow_reveal: password
                && matches!(
                    &node.kind,
                    ViewKind::TextField {
                        allow_reveal: true,
                        ..
                    }
                ),
            font_size: editor_font_size,
            editor,
            x,
            y,
            width: bounds.size.width,
            height: bounds.size.height,
            clips: self.active_clips.clone(),
            paint_transform: self.paint_transform,
        });
        if !disabled {
            self.focus_order.push(FocusTarget {
                id: node.id,
                identity: node.identity.clone(),
                is_text_field: true,
                is_slider: false,
                is_split_pane: false,
                is_drag_source: false,
                is_pagination: false,
                is_timeline: false,
            });
        }
    }
}
