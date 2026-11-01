//! Measured geometry retained by the interactive layout inspector.

use super::*;

#[derive(Clone)]
pub(super) struct InspectorNodeBounds {
    pub(super) id: ViewId,
    pub(super) identity: crate::view::NodePath,
    pub(super) kind: &'static str,
    pub(super) label: String,
    pub(super) layout: Option<String>,
    pub(super) accessibility: Option<String>,
    pub(super) depth: usize,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) paint_x: f32,
    pub(super) paint_y: f32,
    pub(super) paint_width: f32,
    pub(super) paint_height: f32,
    pub(super) ink_center: Option<Point>,
    pub(super) clip_x: f32,
    pub(super) clip_y: f32,
    pub(super) clip_width: f32,
    pub(super) clip_height: f32,
    pub(super) is_clipped: bool,
    pub(super) is_overflow: bool,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone)]
pub(super) struct InspectorInkCenterCache {
    pub(super) identity: crate::view::NodePath,
    pub(super) signature: u64,
    pub(super) center: Option<Point>,
}

#[derive(Clone, Copy)]
pub(super) struct InspectorPanelBounds {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) rows_y: f32,
    pub(super) row_height: f32,
    pub(super) visible_rows: usize,
}

#[derive(Clone, Copy)]
pub(super) struct InspectorCompareButtonBounds {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}
