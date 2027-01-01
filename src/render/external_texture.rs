//! External WGPU texture zero-copy interop registry (`#![forbid(unsafe_code)]`).
//!
//! Allows host applications (3D engines, video decoders, camera feeds, media
//! editors) to register `Arc<wgpu::Texture>` / `wgpu::TextureView` handles into
//! Ame UI without CPU readback, track generational updates per slot, and compute
//! aspect-preserving UV/draw rects for `Viewport` / `Canvas` compositing.

#![forbid(unsafe_code)]

use crate::retained_tree::RetainedNodeId;
use std::collections::HashMap;
use std::sync::Arc;
use vello::wgpu;

/// Opaque identifier for a registered external GPU texture slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ExternalTextureId(pub u64);

/// Alpha compositing mode of an external texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExternalAlphaMode {
    #[default]
    Premultiplied,
    Straight,
    Opaque,
}

/// Content scaling policy when fitting an external texture into target bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextureFitMode {
    #[default]
    Contain,
    Cover,
    Fill,
}

/// Descriptor for an external GPU texture slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalTextureDesc {
    pub width: u32,
    pub height: u32,
    pub format: wgpu::TextureFormat,
    pub alpha_mode: ExternalAlphaMode,
    pub label: Option<String>,
}

impl ExternalTextureDesc {
    pub fn new(width: u32, height: u32, format: wgpu::TextureFormat) -> Self {
        Self {
            width,
            height,
            format,
            alpha_mode: ExternalAlphaMode::Premultiplied,
            label: None,
        }
    }

    pub fn with_alpha_mode(mut self, alpha_mode: ExternalAlphaMode) -> Self {
        self.alpha_mode = alpha_mode;
        self
    }

    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn is_valid(&self) -> bool {
        self.width > 0 && self.height > 0
    }
}

/// Registered external GPU texture entry.
pub struct ExternalTextureSlot {
    pub id: ExternalTextureId,
    pub desc: ExternalTextureDesc,
    pub texture: Option<Arc<wgpu::Texture>>,
    pub view: Option<Arc<wgpu::TextureView>>,
    pub generation: u64,
    pub dirty: bool,
    pub bound_nodes: Vec<RetainedNodeId>,
}

/// Computed normalized UV crop (`[u0, v0, u1, v1]`) and destination rect
/// (`[x, y, w, h]`) for compositing an external texture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TexturePlacement {
    pub dest_rect: [f32; 4],
    pub uv_rect: [f32; 4],
}

/// Computes aspect-preserving destination and UV rects for `src_size` inside `dst_rect`.
pub fn compute_texture_placement(
    src_width: u32,
    src_height: u32,
    dst_rect: [f32; 4],
    fit: TextureFitMode,
) -> TexturePlacement {
    let [dx, dy, dw, dh] = dst_rect;
    if src_width == 0
        || src_height == 0
        || !dx.is_finite()
        || !dy.is_finite()
        || !dw.is_finite()
        || !dh.is_finite()
        || dw <= 0.0
        || dh <= 0.0
    {
        return TexturePlacement {
            dest_rect: [
                if dx.is_finite() { dx } else { 0.0 },
                if dy.is_finite() { dy } else { 0.0 },
                0.0,
                0.0,
            ],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        };
    }

    let sw = src_width as f32;
    let sh = src_height as f32;
    let src_aspect = sw / sh;
    let dst_aspect = dw / dh;

    match fit {
        TextureFitMode::Fill => TexturePlacement {
            dest_rect: dst_rect,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        },
        TextureFitMode::Contain => {
            let (rw, rh) = if src_aspect > dst_aspect {
                (dw, dw / src_aspect)
            } else {
                (dh * src_aspect, dh)
            };
            let rx = dx + (dw - rw) * 0.5;
            let ry = dy + (dh - rh) * 0.5;
            TexturePlacement {
                dest_rect: [rx, ry, rw, rh],
                uv_rect: [0.0, 0.0, 1.0, 1.0],
            }
        }
        TextureFitMode::Cover => {
            if src_aspect > dst_aspect {
                let visible_u = dst_aspect / src_aspect;
                let pad_u = (1.0 - visible_u) * 0.5;
                TexturePlacement {
                    dest_rect: dst_rect,
                    uv_rect: [pad_u, 0.0, 1.0 - pad_u, 1.0],
                }
            } else {
                let visible_v = src_aspect / dst_aspect;
                let pad_v = (1.0 - visible_v) * 0.5;
                TexturePlacement {
                    dest_rect: dst_rect,
                    uv_rect: [0.0, pad_v, 1.0, 1.0 - pad_v],
                }
            }
        }
    }
}

/// Registry managing external `wgpu::Texture` slots for zero-copy UI compositing.
#[derive(Default)]
pub struct ExternalTextureRegistry {
    next_id: u64,
    slots: HashMap<ExternalTextureId, ExternalTextureSlot>,
}

impl ExternalTextureRegistry {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            slots: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Registers a descriptor-only slot (useful in headless/deferred setups or tests)
    /// and returns its unique [`ExternalTextureId`].
    pub fn register_desc(
        &mut self,
        desc: ExternalTextureDesc,
    ) -> Result<ExternalTextureId, &'static str> {
        if !desc.is_valid() {
            return Err("external texture dimensions must be non-zero");
        }
        let id = ExternalTextureId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.slots.insert(
            id,
            ExternalTextureSlot {
                id,
                desc,
                texture: None,
                view: None,
                generation: 1,
                dirty: true,
                bound_nodes: Vec::new(),
            },
        );
        Ok(id)
    }

    /// Registers a live `Arc<wgpu::Texture>` and creates its default `TextureView`.
    pub fn register_wgpu_texture(
        &mut self,
        texture: Arc<wgpu::Texture>,
        alpha_mode: ExternalAlphaMode,
        label: Option<String>,
    ) -> Result<ExternalTextureId, &'static str> {
        let size = texture.size();
        let desc = ExternalTextureDesc {
            width: size.width,
            height: size.height,
            format: texture.format(),
            alpha_mode,
            label,
        };
        if !desc.is_valid() {
            return Err("external wgpu texture dimensions must be non-zero");
        }
        let view = Arc::new(texture.create_view(&wgpu::TextureViewDescriptor::default()));
        let id = ExternalTextureId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.slots.insert(
            id,
            ExternalTextureSlot {
                id,
                desc,
                texture: Some(texture),
                view: Some(view),
                generation: 1,
                dirty: true,
                bound_nodes: Vec::new(),
            },
        );
        Ok(id)
    }

    /// Swaps the backing `wgpu::Texture` on an existing slot, bumping its generation.
    pub fn update_wgpu_texture(
        &mut self,
        id: ExternalTextureId,
        texture: Arc<wgpu::Texture>,
    ) -> Result<u64, &'static str> {
        let slot = self
            .slots
            .get_mut(&id)
            .ok_or("unknown external texture id")?;
        let size = texture.size();
        if size.width == 0 || size.height == 0 {
            return Err("external wgpu texture dimensions must be non-zero");
        }
        slot.desc.width = size.width;
        slot.desc.height = size.height;
        slot.desc.format = texture.format();
        slot.view = Some(Arc::new(
            texture.create_view(&wgpu::TextureViewDescriptor::default()),
        ));
        slot.texture = Some(texture);
        slot.generation = slot.generation.wrapping_add(1);
        slot.dirty = true;
        Ok(slot.generation)
    }

    /// Marks an existing slot as updated (e.g., when a swapchain/ring-buffer texture
    /// was written in-place by an external GPU pass) and bumps its generation.
    pub fn mark_updated(&mut self, id: ExternalTextureId) -> Result<u64, &'static str> {
        let slot = self
            .slots
            .get_mut(&id)
            .ok_or("unknown external texture id")?;
        slot.generation = slot.generation.wrapping_add(1);
        slot.dirty = true;
        Ok(slot.generation)
    }

    pub fn bind_node(&mut self, id: ExternalTextureId, node: RetainedNodeId) -> bool {
        let Some(slot) = self.slots.get_mut(&id) else {
            return false;
        };
        if !slot.bound_nodes.contains(&node) {
            slot.bound_nodes.push(node);
        }
        true
    }

    pub fn unbind_node(&mut self, node: RetainedNodeId) {
        for slot in self.slots.values_mut() {
            slot.bound_nodes.retain(|&n| n != node);
        }
    }

    pub fn get(&self, id: ExternalTextureId) -> Option<&ExternalTextureSlot> {
        self.slots.get(&id)
    }

    /// Drains all dirty texture IDs and their bound `RetainedNodeId`s for repaint invalidation.
    pub fn drain_dirty_nodes(&mut self) -> Vec<(ExternalTextureId, Vec<RetainedNodeId>)> {
        let mut out = Vec::new();
        for slot in self.slots.values_mut() {
            if slot.dirty {
                slot.dirty = false;
                out.push((slot.id, slot.bound_nodes.clone()));
            }
        }
        out
    }

    pub fn unregister(&mut self, id: ExternalTextureId) -> bool {
        self.slots.remove(&id).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_tracks_generations_and_dirty_nodes() {
        let mut reg = ExternalTextureRegistry::new();
        assert!(
            reg.register_desc(ExternalTextureDesc::new(
                0,
                100,
                wgpu::TextureFormat::Rgba8Unorm
            ))
            .is_err()
        );

        let id = reg
            .register_desc(
                ExternalTextureDesc::new(1920, 1080, wgpu::TextureFormat::Bgra8UnormSrgb)
                    .with_label("video-frame"),
            )
            .unwrap();
        let node = RetainedNodeId {
            index: 3,
            generation: 1,
        };
        assert!(reg.bind_node(id, node));

        let dirty = reg.drain_dirty_nodes();
        assert_eq!(dirty, vec![(id, vec![node])]);
        assert!(reg.drain_dirty_nodes().is_empty());

        let generation = reg.mark_updated(id).unwrap();
        assert_eq!(generation, 2);
        assert_eq!(reg.drain_dirty_nodes(), vec![(id, vec![node])]);

        reg.unbind_node(node);
        reg.mark_updated(id).unwrap();
        assert_eq!(reg.drain_dirty_nodes(), vec![(id, vec![])]);
        assert!(reg.unregister(id));
        assert!(reg.is_empty());
    }

    #[test]
    fn texture_placement_contain_and_cover_preserve_aspect() {
        let contain =
            compute_texture_placement(1600, 900, [0.0, 0.0, 200.0, 200.0], TextureFitMode::Contain);
        assert!((contain.dest_rect[0] - 0.0).abs() < 1e-4);
        assert!((contain.dest_rect[1] - 43.75).abs() < 1e-4);
        assert!((contain.dest_rect[2] - 200.0).abs() < 1e-4);
        assert!((contain.dest_rect[3] - 112.5).abs() < 1e-4);

        let cover =
            compute_texture_placement(1600, 900, [0.0, 0.0, 200.0, 200.0], TextureFitMode::Cover);
        assert_eq!(cover.dest_rect, [0.0, 0.0, 200.0, 200.0]);
        assert!((cover.uv_rect[0] - 0.21875).abs() < 1e-4);
        assert!((cover.uv_rect[2] - 0.78125).abs() < 1e-4);
    }
}
