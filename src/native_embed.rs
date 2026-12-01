//! REQ-704: native child window (WebView / external surface) layout rect sync contract.

use std::collections::HashMap;

/// Logical and physical bounds for an embedded native child view (e.g. WebView).
#[derive(Debug, Clone, PartialEq)]
pub struct NativeEmbedBounds {
    pub slot_id: String,
    pub logical_rect: [f32; 4],
    pub physical_rect: [i32; 4],
    pub visible: bool,
}

/// Diffable registry tracking native child window placements across frames so
/// hosts only invoke OS move/resize/show APIs when bounds actually change.
#[derive(Debug, Default, Clone)]
pub struct NativeEmbedRegistry {
    slots: HashMap<String, NativeEmbedBounds>,
}

impl NativeEmbedRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Converts logical `[x, y, width, height]` to physical pixels using
    /// `scale_factor` and returns `Some(bounds)` only if the slot's placement
    /// or visibility changed since the previous frame.
    pub fn sync_slot(
        &mut self,
        slot_id: impl Into<String>,
        logical_rect: [f32; 4],
        scale_factor: f32,
        visible: bool,
    ) -> Option<NativeEmbedBounds> {
        let slot_id = slot_id.into();
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let clamp_pos = |v: f32| {
            if v.is_finite() {
                (v * scale).round() as i32
            } else {
                0
            }
        };
        let clamp_dim = |v: f32| {
            if v.is_finite() && v > 0.0 {
                (v * scale).round().max(1.0) as i32
            } else {
                0
            }
        };
        let next = NativeEmbedBounds {
            slot_id: slot_id.clone(),
            logical_rect,
            physical_rect: [
                clamp_pos(logical_rect[0]),
                clamp_pos(logical_rect[1]),
                clamp_dim(logical_rect[2]),
                clamp_dim(logical_rect[3]),
            ],
            visible: visible && logical_rect[2] > 0.0 && logical_rect[3] > 0.0,
        };
        if self.slots.get(&slot_id) == Some(&next) {
            return None;
        }
        self.slots.insert(slot_id, next.clone());
        Some(next)
    }

    pub fn remove_slot(&mut self, slot_id: &str) -> bool {
        self.slots.remove(slot_id).is_some()
    }

    pub fn get(&self, slot_id: &str) -> Option<&NativeEmbedBounds> {
        self.slots.get(slot_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_embed_registry_scales_and_deduplicates_child_window_updates() {
        let mut reg = NativeEmbedRegistry::new();
        let first = reg
            .sync_slot("oauth_webview", [10.0, 20.0, 300.0, 200.0], 2.0, true)
            .expect("first sync emits bounds");
        assert_eq!(first.physical_rect, [20, 40, 600, 400]);
        assert!(first.visible);

        // Identical frame produces no redundant OS move/resize call.
        assert_eq!(
            reg.sync_slot("oauth_webview", [10.0, 20.0, 300.0, 200.0], 2.0, true),
            None
        );

        let hidden = reg
            .sync_slot("oauth_webview", [10.0, 20.0, 300.0, 200.0], 2.0, false)
            .expect("visibility change emits");
        assert!(!hidden.visible);
    }
}
