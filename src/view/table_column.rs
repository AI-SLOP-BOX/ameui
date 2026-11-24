//! Column specification for a virtualized table view.

use super::*;

/// Column specification for a virtualized table view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableColumn {
    /// Column title displayed in the sticky header.
    pub title: String,
    /// Explicit width in logical pixels. When `None`, column expands to available space.
    pub width: Option<u32>,
}

impl TableColumn {
    /// Creates a column with flexible width.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            width: None,
        }
    }

    /// Sets an explicit width in logical pixels.
    pub fn width(mut self, width: u32) -> Self {
        self.width = Some(width);
        self
    }
}
