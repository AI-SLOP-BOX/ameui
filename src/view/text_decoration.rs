use serde::{Deserialize, Serialize};

/// Declarative glyph decoration for a text leaf. Real frames composite this
/// on the GPU; hosts without a wgpu adapter fall back to the CPU reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextDecoration {
    /// Linear gradient endpoints as `[r, g, b, a]` (left/top to right/bottom).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<([u8; 4], [u8; 4])>,
    /// Outline colour and logical width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<([u8; 4], f32)>,
    /// Drop shadow colour and logical `(dx, dy)` offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<([u8; 4], [f32; 2])>,
    /// Use a radial gradient instead of a linear one.
    #[serde(default)]
    pub radial: bool,
}

impl TextDecoration {
    /// A simple left-to-right two-colour gradient.
    pub fn linear(left: [u8; 4], right: [u8; 4]) -> Self {
        Self {
            gradient: Some((left, right)),
            stroke: None,
            shadow: None,
            radial: false,
        }
    }
}

