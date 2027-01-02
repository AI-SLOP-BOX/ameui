//! REQ-526: cancel queued thumbnail decodes when their rows scroll away.

use super::*;

impl WidgetRenderer {
    /// Cancel one in-flight decode by render key. Returns true when a token
    /// or an in-flight entry was actually removed.
    pub(crate) fn cancel_thumbnail(&mut self, key: &AssetRenderKey) -> bool {
        let token = self.asset_decode_tokens.remove(key);
        let in_flight = self.asset_decode_in_flight.remove(key);
        self.asset_decode_virtual_owners.remove(key);
        let had_token = token.is_some();
        if let Some(token) = token {
            token.cancel();
        }
        had_token || in_flight
    }

    /// Cancel all decodes whose item index left `before` for `after` while
    /// keeping jobs newly revealed by the scroll.
    pub(crate) fn cancel_stale_thumbnails(
        &mut self,
        before: std::ops::Range<usize>,
        after: std::ops::Range<usize>,
        in_flight: &[(usize, AssetRenderKey)],
    ) -> usize {
        let stale = crate::thumbnail_scope::stale_in_flight_keys(
            &before,
            &after,
            in_flight.iter().cloned(),
        );
        stale
            .into_iter()
            .filter(|key| self.cancel_thumbnail(key))
            .count()
    }

    /// Cancel thumbnail decodes owned by virtual-list rows that scrolled out
    /// between `before` and `after` (REQ-526). Returns the number cancelled.
    pub(crate) fn cancel_scrolled_out_thumbnails(
        &mut self,
        before: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
        after: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    ) -> usize {
        let mut cancelled = 0;
        for (list, before_range) in before {
            let after_range = after.get(list).cloned().unwrap_or(0..0);
            if &after_range == before_range {
                continue;
            }
            let in_flight: Vec<(usize, AssetRenderKey)> = self
                .asset_decode_virtual_owners
                .iter()
                .filter(|(_, (owner, _))| owner == list)
                .map(|(key, (_, index))| (*index, key.clone()))
                .collect();
            if in_flight.is_empty() {
                continue;
            }
            cancelled += self.cancel_stale_thumbnails(
                before_range.clone(),
                after_range,
                &in_flight,
            );
        }
        cancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::asset::AssetKey;

    fn key(id: &str) -> AssetRenderKey {
        AssetRenderKey {
            asset: AssetKey::new(id, 0).expect("valid asset id"),
            width: 32,
            height: 32,
            fit: crate::view::ImageFit::Fill,
        }
    }

    #[test]
    fn cancel_thumbnail_marks_token_and_clears_in_flight() {
        let mut renderer = WidgetRenderer::new();
        let render_key = key("thumb");
        let token = DecodeCancellation::default();
        renderer
            .asset_decode_tokens
            .insert(render_key.clone(), token.clone());
        renderer.asset_decode_in_flight.insert(render_key.clone());

        assert!(!token.is_cancelled());
        assert!(renderer.cancel_thumbnail(&render_key));
        assert!(token.is_cancelled(), "worker must observe the cancellation");
        assert!(!renderer.asset_decode_in_flight.contains(&render_key));
        assert!(
            !renderer.cancel_thumbnail(&render_key),
            "second cancel is a no-op"
        );
    }

    #[test]
    fn virtual_range_change_cancels_owned_in_flight_thumbnails() {
        let mut renderer = WidgetRenderer::new();
        let list = crate::view::NodePath {
            segments: vec![crate::view::NodePathSegment::Slot(0)],
        };
        let old = key("old_row");
        let kept = key("kept_row");
        let old_token = DecodeCancellation::default();
        let kept_token = DecodeCancellation::default();
        for (render_key, token, index) in [
            (&old, old_token.clone(), 0usize),
            (&kept, kept_token.clone(), 1usize),
        ] {
            renderer
                .asset_decode_tokens
                .insert(render_key.clone(), token);
            renderer
                .asset_decode_in_flight
                .insert(render_key.clone());
            renderer
                .asset_decode_virtual_owners
                .insert(render_key.clone(), (list.clone(), index));
        }
        let mut before = std::collections::HashMap::new();
        before.insert(list.clone(), 0..2);
        let mut after = std::collections::HashMap::new();
        after.insert(list.clone(), 1..3);

        assert_eq!(renderer.cancel_scrolled_out_thumbnails(&before, &after), 1);
        assert!(old_token.is_cancelled());
        assert!(!kept_token.is_cancelled());
        assert!(!renderer.asset_decode_virtual_owners.contains_key(&old));
        assert!(renderer.asset_decode_virtual_owners.contains_key(&kept));
    }

    #[test]
    fn scrolling_cancels_only_rows_that_left_visible_range() {
        let mut renderer = WidgetRenderer::new();
        let old = key("old");
        let kept = key("kept");
        let fresh = key("fresh");
        let old_token = DecodeCancellation::default();
        let kept_token = DecodeCancellation::default();
        for (item, token) in [
            (&old, old_token.clone()),
            (&kept, kept_token.clone()),
            (&fresh, DecodeCancellation::default()),
        ] {
            renderer.asset_decode_tokens.insert(item.clone(), token);
        }
        let in_flight = vec![
            (0usize, old.clone()),
            (1usize, kept.clone()),
            (2usize, fresh.clone()),
        ];

        // Visible 0..2 -> 1..3: row 0 left, row 2 newly revealed.
        let cancelled = renderer.cancel_stale_thumbnails(0..2, 1..3, &in_flight);
        assert_eq!(cancelled, 1);
        assert!(
            old_token.is_cancelled(),
            "row that left the range must be cancelled"
        );
        assert!(
            !kept_token.is_cancelled(),
            "still-visible row must keep decoding"
        );
        assert!(
            renderer.asset_decode_tokens.contains_key(&fresh),
            "newly visible row must remain registered"
        );
    }
}
