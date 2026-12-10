//! Syntax-only declarations for the `.ame` docking DSL (REQ-545).
//!
//! Declared inside the widget module so both the layout parser (which builds
//! them) and the docking lowering (which consumes them) can reach them without
//! widening the `lower` module's public surface.

use crate::lang::{Expr, Widget};
use crate::view::StackAxis;

/// One `.ame` `DockWorkspace { ... }` block.
#[derive(Debug, Clone)]
pub(crate) struct DockWorkspaceDecl {
    /// Optional `String` binding holding a serialized layout. When present and
    /// non-empty, a saved layout overrides the inline topology.
    pub(crate) layout_binding: Option<String>,
    /// Host action emitted for interactive dock changes.
    pub(crate) action: String,
    /// Inline topology declared in the view.
    pub(crate) root: DockNodeDecl,
}

/// A declared node of the docking tree.
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub(crate) enum DockNodeDecl {
    /// A pane that owns a single generated tab group.
    Pane(DockPaneDecl),
    /// A tab group (`DockTabs`) holding one or more panes.
    Tabs {
        id: String,
        active: Expr,
        panes: Vec<DockPaneDecl>,
    },
    /// A resizable two-way split (`DockSplit`).
    Split {
        id: String,
        axis: StackAxis,
        ratio: Expr,
        first: Box<DockNodeDecl>,
        second: Box<DockNodeDecl>,
    },
}

/// A declared content panel (`DockPane`).
#[derive(Debug, Clone)]
pub(crate) struct DockPaneDecl {
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) content: Widget,
}
