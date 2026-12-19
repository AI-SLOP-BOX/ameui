use super::*;

pub(super) struct TextInputMetadata<'a> {
    pub(super) node: &'a ViewNode,
    pub(super) value: &'a str,
    pub(super) multiline: bool,
    pub(super) disabled: bool,
    pub(super) read_only: bool,
    pub(super) password: bool,
    pub(super) editor_font_size: f32,
    pub(super) editor: State<TextEditorState>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) bounds: &'a crate::layout::LayoutBox,
}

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
    pub(super) fn register_text_input_metadata(&mut self, meta: TextInputMetadata<'_>) {
        let TextInputMetadata {
            node,
            value,
            multiline,
            disabled,
            read_only,
            password,
            editor_font_size,
            editor,
            x,
            y,
            bounds,
        } = meta;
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
