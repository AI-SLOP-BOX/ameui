use super::*;

/// A stable, typed key for an element in a dynamic collection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum StableKey {
    String(String),
    Integer(i64),
    Unsigned(u64),
}

impl From<String> for StableKey {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for StableKey {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<i64> for StableKey {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<i32> for StableKey {
    fn from(value: i32) -> Self {
        Self::Integer(i64::from(value))
    }
}

impl From<u64> for StableKey {
    fn from(value: u64) -> Self {
        Self::Unsigned(value)
    }
}

impl From<u32> for StableKey {
    fn from(value: u32) -> Self {
        Self::Unsigned(u64::from(value))
    }
}

impl From<usize> for StableKey {
    fn from(value: usize) -> Self {
        Self::Unsigned(value as u64)
    }
}

/// A persistent structural identity path, separate from transient `ViewId`s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePath {
    pub segments: Vec<NodePathSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
#[serde(deny_unknown_fields)]
pub enum NodePathSegment {
    Slot(u32),
    Key(StableKey),
    Branch(ConditionalBranch),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionalBranch {
    Then,
    Else,
}

impl NodePath {
    /// `true` if `self` is a strict prefix of `other` (an ancestor in the
    /// scene tree). The empty/root path prefixes everything.
    pub(crate) fn is_ancestor_of(&self, other: &NodePath) -> bool {
        other.segments.len() >= self.segments.len()
            && other.segments[..self.segments.len()] == self.segments[..]
    }

    fn with_segment(&self, segment: NodePathSegment) -> Self {
        let mut segments = Vec::with_capacity(self.segments.len() + 1);
        segments.extend_from_slice(&self.segments);
        segments.push(segment);
        Self { segments }
    }

    pub(crate) fn child_slot(&self, slot: u32) -> Self {
        self.with_segment(NodePathSegment::Slot(slot))
    }

    pub(crate) fn child_key(&self, key: StableKey) -> Self {
        self.with_segment(NodePathSegment::Key(key))
    }

    pub(crate) fn branch(&self, branch: ConditionalBranch) -> Self {
        self.with_segment(NodePathSegment::Branch(branch))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewBuildError {
    InvalidSvgSize {
        width: u32,
        height: u32,
    },
    InvalidImageSize {
        width: u32,
        height: u32,
    },
    DuplicateKey {
        key: StableKey,
        collection: NodePath,
    },
    UnsafeIntegerKey {
        key: StableKey,
        collection: NodePath,
    },
    InvalidTree(String),
}

impl std::fmt::Display for ViewBuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSvgSize { width, height } => write!(
                formatter,
                "SVG size must be between 1 and 4096 logical pixels per side; got {width}x{height}"
            ),
            Self::InvalidImageSize { width, height } => write!(
                formatter,
                "image size must be between 1 and 4096 logical pixels per side; got {width}x{height}"
            ),
            Self::DuplicateKey { key, collection } => {
                write!(formatter, "duplicate stable key {key:?} in {collection:?}")
            }
            Self::UnsafeIntegerKey { key, collection } => write!(
                formatter,
                "key {key:?} exceeds the interoperable JSON integer range in {collection:?}"
            ),
            Self::InvalidTree(error) => write!(formatter, "invalid view tree: {error}"),
        }
    }
}

impl std::error::Error for ViewBuildError {}

#[cfg(test)]
mod path_alloc_tests {
    use super::*;

    #[test]
    fn child_helpers_allocate_exact_capacity() {
        let root = NodePath::default();
        let a = root
            .child_slot(1)
            .child_key(StableKey::Integer(7))
            .branch(ConditionalBranch::Then);
        assert_eq!(a.segments.len(), 3);
        assert_eq!(a.segments.capacity(), 3);
        assert!(root.is_ancestor_of(&a));
    }
}
