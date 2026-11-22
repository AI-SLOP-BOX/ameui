//! REQ-526: cancel queued thumbnail decodes when their rows scroll away.

use super::*;

impl WidgetRenderer {
    /// Cancel one in-flight decode by render key. Returns true when a token
    /// or an in-flight entry was actually removed.
    #[allow(dead_code)] // host-facing; auto scroll-range wiring pending
    pub(crate) fn cancel_thumbnail(&mut self, key: &AssetRenderKey) -> bool {
        let token = self.asset_decode_tokens.remove(key);
        let in_flight = self.asset_decode_in_flight.remove(key);
        let had_token = token.is_some();
        if let Some(token) = token {
            token.cancel();
        }
        had_token || in_flight
    }

    /// Cancel all decodes whose item index left `before` for `after` while
    /// keeping jobs newly revealed by the scroll.
    #[allow(dead_code)] // host-facing; auto scroll-range wiring pending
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
