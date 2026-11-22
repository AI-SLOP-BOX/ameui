//! Type-ahead selection focus (REQ-526).
//!
//! Feeds printable keystrokes into the pure [`crate::type_ahead::TypeAhead`]
//! buffer and moves selection focus to the first row whose stable key starts
//! with the accumulated prefix. Used by the focused-selection keyboard path
//! for `VirtualList` / `AdaptiveGrid` rows (which are `SelectionItem`s with
//! stable keys). Text fields keep their own typing: this path is a no-op
//! whenever a field has focus.

use super::*;
use crate::wasm_time::Instant;

impl WidgetRenderer {
    /// Feeds one printable character into type-ahead for the focused
    /// selection group and returns the resulting focus/selection action.
    ///
    /// Returns `None` when a text field owns focus, no selection group is
    /// focused, or the accumulated prefix matches no row. The row key is used
    /// as the label proxy (focus metadata carries no separate label).
    pub(crate) fn type_ahead_selection_focus(
        &mut self,
        ch: char,
        now: Instant,
        modifiers: KeyModifiers,
        platform: crate::platform::DesktopPlatform,
    ) -> Option<(ViewId, crate::event::ActionValue)> {
        if self.has_text_focus() {
            return None;
        }
        let (targets, _) = match self.selection_targets_in_current_group() {
            Some(found) => found,
            None => {
                // No focused selection group: do not let a prefix linger into
                // a later group the user focuses.
                self.type_ahead.reset();
                return None;
            }
        };
        self.type_ahead.push(ch, now);
        let prefix = self.type_ahead.prefix().to_owned();
        let matched = crate::type_ahead::prefix_match(
            targets
                .iter()
                .enumerate()
                .map(|(index, target)| (index, &target.3)),
            &prefix,
        )?;
        let target = targets.get(matched)?.clone();
        self.apply_selection_focus_target(target, modifiers, platform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::View;

    /// Consecutive keys must accumulate into a prefix and move focus to the
    /// first prefix-matching row, not the currently focused row or the last
    /// match. Discriminating pin for REQ-526.
    #[test]
    fn consecutive_keys_move_focus_to_the_first_prefix_matching_row() {
        let view = View::VStack(vec![
            View::selection_item(
                View::Text("Alpha".to_owned()),
                "files",
                "alpha",
                "files.select",
                false,
            ),
            View::selection_item(
                View::Text("Renault".to_owned()),
                "files",
                "renault",
                "files.select",
                false,
            ),
            View::selection_item(
                View::Text("Renders".to_owned()),
                "files",
                "renders",
                "files.select",
                false,
            ),
            View::selection_item(
                View::Text("Rename".to_owned()),
                "files",
                "rename",
                "files.select",
                false,
            ),
        ]);
        let tree = view.build().expect("selection rows build").tree;
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut renderer = WidgetRenderer::new();
        renderer
            .draw(
                &mut Scene::new(),
                &tree,
                crate::app::Viewport {
                    width: 320,
                    height: 240,
                },
                &mut states,
                &Theme::light(),
                1.0,
            )
            .expect("selection rows draw");
        assert!(renderer.move_focus(false), "first row takes focus");
        assert_eq!(renderer.focused_button_id(), Some(tree.root.children[0].id));

        let start = Instant::now();
        let platform = crate::platform::DesktopPlatform::MacOs;
        // Each keystroke is ingested separately; "r" alone would already
        // match, but the final prefix "ren" must still select the *first*
        // matching row ("renault") rather than "renders"/"rename".
        let keys = ["r", "e", "n"];
        let mut last = None;
        for (offset, key) in keys.iter().enumerate() {
            last = renderer.type_ahead_selection_focus(
                key.chars().next().unwrap(),
                start + std::time::Duration::from_millis((offset * 80) as u64),
                KeyModifiers::default(),
                platform,
            );
        }
        let (target, value) = last.expect("consecutive keys emit a selection focus action");
        assert_eq!(target, tree.root.children[1].id);
        assert_eq!(
            value,
            crate::event::ActionValue::Selection {
                group: "files".to_owned(),
                key: "renault".to_owned(),
                mode: crate::event::SelectionMode::Replace,
                anchor_key: None,
            }
        );
        assert_eq!(renderer.focused_button_id(), Some(target));
    }
}
