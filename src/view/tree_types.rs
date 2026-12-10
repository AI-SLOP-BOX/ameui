use super::*;

/// REQ-449: inner border shadow; `blur` is the inward falloff and `offset`
/// shifts the band like a light source (finite inputs only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InnerShadowSpec {
    /// `#RRGGBB` color of the shadow; invalid strings fall back to black.
    pub color: String,
    /// Blur radius in logical pixels (`0` is a hard 1px inset edge).
    pub blur: f32,
    /// Directional offset `(x, y)` in logical pixels.
    #[serde(default)]
    pub offset: [f32; 2],
}

impl InnerShadowSpec {
    pub fn new(color: impl Into<String>, blur: f32, offset: [f32; 2]) -> Self {
        Self {
            color: color.into(),
            blur,
            offset,
        }
    }
}

/// REQ-449: a two-layer physical soft shadow (a tight Key Light layer plus a
/// wide, faint Ambient Light layer), both painted behind a surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SoftShadowSpec {
    /// Key light direction `(x, y)` in logical pixels.
    pub key_offset: [f32; 2],
    /// Key light blur radius in logical pixels.
    pub key_blur: f32,
    /// Key light opacity (0..=255).
    pub key_alpha: u8,
    /// Ambient light blur radius in logical pixels (wider than the key).
    pub ambient_blur: f32,
    /// Ambient light opacity (0..=255, fainter than the key).
    pub ambient_alpha: u8,
}

impl SoftShadowSpec {
    pub fn new(
        key_offset: [f32; 2],
        key_blur: f32,
        key_alpha: u8,
        ambient_blur: f32,
        ambient_alpha: u8,
    ) -> Self {
        Self {
            key_offset,
            key_blur,
            key_alpha,
            ambient_blur,
            ambient_alpha,
        }
    }
}

/// REQ-449: the optional shadow treatment attached to a Card/Surface node.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ShadowEffects {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inner: Option<InnerShadowSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soft: Option<SoftShadowSpec>,
}

pub(crate) fn responsive_selected_child_index(
    breakpoint: u32,
    regular_breakpoint: Option<u32>,
    has_compact: bool,
    has_regular: bool,
    child_count: usize,
    width: f32,
) -> usize {
    let compact_index = 0;
    let regular_index = usize::from(has_compact);
    let wide_index = child_count.saturating_sub(1);
    if has_compact && width < breakpoint as f32 {
        compact_index
    } else if has_regular && regular_breakpoint.is_some_and(|threshold| width < threshold as f32) {
        regular_index
    } else {
        wide_index
    }
}

/// A conservative snapshot diff. Event callbacks are runtime-local and deliberately
/// excluded; the new snapshot's action registry must still replace the old one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDiff {
    pub from_version: u32,
    pub to_version: u32,
    pub requires_full_rebuild: bool,
    pub changes: Vec<NodeChange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeChange {
    pub identity: NodePath,
    pub kind: NodeChangeKind,
    pub layout_dirty: bool,
    pub paint_dirty: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeChangeKind {
    Inserted,
    Removed,
    Moved,
    Updated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedViewTreeVersion {
    pub found: u32,
    pub supported: u32,
}

impl std::fmt::Display for UnsupportedViewTreeVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "unsupported Ame UI tree version {}; this runtime supports version {}",
            self.found, self.supported
        )
    }
}

impl std::error::Error for UnsupportedViewTreeVersion {}
