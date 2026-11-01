//! Pointer and touch scrolling, scroll synchronization, and inertial motion.

use std::time::Duration;

use super::*;

#[derive(Clone)]
pub(super) struct ScrollBounds {
    pub(super) identity: crate::view::NodePath,
    pub(super) id: Option<String>,
    pub(super) motion: State<ScrollMotion>,
    pub(super) sync_group: Option<crate::view::NodePath>,
    pub(super) sync_proportional: bool,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) max_offset: f32,
    pub(super) horizontal: bool,
    pub(super) inset: f32,
    pub(super) clips: Vec<ClipBounds>,
}

#[derive(Clone, Copy)]
pub(super) struct ScrollThumbGeometry {
    pub(super) track_start: f32,
    pub(super) track_extent: f32,
    pub(super) thumb_start: f32,
    pub(super) thumb_extent: f32,
}

#[derive(Clone)]
pub(super) struct ActiveScrollThumbDrag {
    pub(super) identity: crate::view::NodePath,
    pub(super) grab_offset: f32,
    pub(super) track_page_click: bool,
}

#[derive(Clone)]
pub(super) struct ScrollSyncMembership {
    pub(super) group: crate::view::NodePath,
    pub(super) proportional: bool,
    view_ids: HashSet<String>,
}

pub(super) fn scrollbar_inset(theme: &Theme) -> f32 {
    if theme.scrollbar_inset.is_finite() {
        theme.scrollbar_inset.clamp(0.0, 32.0)
    } else {
        2.0
    }
}

struct VirtualListScrollTarget {
    total_count: usize,
    row_height: u32,
    row_heights: Option<std::sync::Arc<[u32]>>,
    grid: Option<crate::view::AdaptiveGridSpec>,
}

#[derive(Clone, Copy)]
pub(super) struct ScrollAxisLock {
    horizontal: bool,
    last_event: Instant,
}

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct ScrollMotion {
    pub(super) offset: f32,
    pub(super) velocity: f32,
    /// Elastic visual displacement beyond the logical scroll range.
    pub(super) overscroll: f32,
    pub(super) spring_velocity: f32,
    pub(super) overscroll_held: bool,
    pub(super) last_max_offset: f32,
    pub(super) last_command: Option<i64>,
    pub(super) animation_from: f32,
    pub(super) animation_target: Option<f32>,
    pub(super) animation_started: Option<Instant>,
    pub(super) animation_duration_ms: u32,
}

pub(super) fn collect_scroll_sync_map(
    root: &ViewNode,
) -> HashMap<crate::view::NodePath, ScrollSyncMembership> {
    fn visit(
        node: &ViewNode,
        inherited: Option<ScrollSyncMembership>,
        output: &mut HashMap<crate::view::NodePath, ScrollSyncMembership>,
    ) {
        let active = match &node.kind {
            ViewKind::SyncScroll {
                views,
                proportional,
            } => Some(ScrollSyncMembership {
                group: node.identity.clone(),
                proportional: *proportional,
                view_ids: views.iter().cloned().collect(),
            }),
            _ => inherited,
        };
        if let Some(active) = &active {
            let id = match &node.kind {
                ViewKind::ScrollView { id, .. } | ViewKind::HorizontalScrollView { id, .. } => {
                    id.as_deref()
                }
                ViewKind::VirtualList { source_id, .. } => source_id.as_deref(),
                _ => None,
            };
            if id.is_some_and(|id| active.view_ids.contains(id)) {
                output.insert(node.identity.clone(), active.clone());
            }
        }
        for child in &node.children {
            visit(child, active.clone(), output);
        }
    }

    let mut output = HashMap::new();
    visit(root, None, &mut output);
    output
}

pub(super) fn scroll_thumb_geometry(bounds: &ScrollBounds) -> Option<ScrollThumbGeometry> {
    let (viewport_extent, max_offset) = if bounds.horizontal {
        (bounds.width, bounds.max_offset)
    } else {
        (bounds.height, bounds.max_offset)
    };
    if !viewport_extent.is_finite()
        || !max_offset.is_finite()
        || viewport_extent <= 32.0
        || max_offset <= 0.0
    {
        return None;
    }
    let track_extent = viewport_extent - 10.0;
    let content_extent = viewport_extent + max_offset;
    if !content_extent.is_finite() || content_extent <= 0.0 {
        return None;
    }
    let thumb_extent = (track_extent * viewport_extent / content_extent)
        .clamp(18.0_f32.min(track_extent), track_extent);
    let travel = (track_extent - thumb_extent).max(0.0);
    let offset = finite_scroll_offset(bounds.motion.get().offset, max_offset);
    let track_start = if bounds.horizontal {
        bounds.x + 5.0
    } else {
        bounds.y + 5.0
    };
    Some(ScrollThumbGeometry {
        track_start,
        track_extent,
        thumb_start: track_start + travel * (offset / max_offset).clamp(0.0, 1.0),
        thumb_extent,
    })
}

#[cfg(test)]
pub(super) fn paint_scroll_thumb(scene: &mut Scene, bounds: &ScrollBounds, theme: &Theme) {
    paint_scroll_thumb_with_state(scene, bounds, theme, 0.0);
}

fn paint_scroll_thumb_with_state(
    scene: &mut Scene,
    bounds: &ScrollBounds,
    theme: &Theme,
    hover_amount: f32,
) {
    let Some(geometry) = scroll_thumb_geometry(bounds) else {
        return;
    };
    let hover_amount = hover_amount.clamp(0.0, 1.0);
    // Keep the painted thumb within the existing 10px pointer-capture strip;
    // user theme values outside this range must not create an ungrabbable bar.
    let idle_width = finite_theme_value(theme.scrollbar_width, 1.0, 10.0, 3.0);
    let hover_width = finite_theme_value(theme.scrollbar_hover_width, idle_width, 10.0, 7.0);
    let thumb_width = idle_width + (hover_width - idle_width) * hover_amount;
    let inset = bounds.inset.max(0.0);
    let idle_opacity = if theme.scrollbar_auto_hide {
        0.0
    } else {
        finite_theme_value(theme.scrollbar_opacity, 0.0, 1.0, 0.42)
    };
    let hover_opacity = finite_theme_value(theme.scrollbar_hover_opacity, 0.0, 1.0, 0.88);
    let opacity = idle_opacity + (hover_opacity - idle_opacity) * hover_amount;
    let (left, top, right, bottom) = if bounds.horizontal {
        (
            geometry.thumb_start,
            bounds.y + bounds.height - 1.0 - inset - thumb_width,
            geometry.thumb_start + geometry.thumb_extent,
            bounds.y + bounds.height - 1.0 - inset,
        )
    } else {
        (
            // Keep the vertical thumb inside the viewport: ScrollView clips
            // painting and pointer input to these bounds, so an outside rail
            // can look present yet be impossible to grab near a parent edge.
            bounds.x + bounds.width - 1.0 - inset - thumb_width,
            geometry.thumb_start,
            bounds.x + bounds.width - 1.0 - inset,
            geometry.thumb_start + geometry.thumb_extent,
        )
    };
    let thumb = RoundedRect::new(
        f64::from(left),
        f64::from(top),
        f64::from(right),
        f64::from(bottom),
        f64::from(thumb_width * 0.5),
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.secondary_text.with_alpha(opacity),
        None,
        &thumb,
    );
}

fn finite_theme_value(value: f32, minimum: f32, maximum: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(minimum, maximum)
    } else {
        fallback
    }
}

impl WidgetRenderer {
    pub(super) fn paint_scrollbar_thumb(
        &mut self,
        scene: &mut Scene,
        bounds: &ScrollBounds,
        theme: &Theme,
    ) {
        let hover_amount = self.sample_scrollbar_hover(&bounds.identity);
        paint_scroll_thumb_with_state(scene, bounds, theme, hover_amount);
    }
}

pub(super) fn scroll_thumb_contains(bounds: &ScrollBounds, x: f64, y: f64) -> bool {
    if !bounds.clips.iter().all(|clip| contains_clip(clip, x, y)) {
        return false;
    }
    let Some(geometry) = scroll_thumb_geometry(bounds) else {
        return false;
    };
    if bounds.horizontal {
        x >= f64::from(geometry.thumb_start)
            && x <= f64::from(geometry.thumb_start + geometry.thumb_extent)
            && y >= f64::from(bounds.y + bounds.height - bounds.inset - 10.0)
            && y <= f64::from(bounds.y + bounds.height - bounds.inset + 2.0)
    } else {
        y >= f64::from(geometry.thumb_start)
            && y <= f64::from(geometry.thumb_start + geometry.thumb_extent)
            && x >= f64::from(bounds.x + bounds.width - bounds.inset - 10.0)
            && x <= f64::from(bounds.x + bounds.width - bounds.inset)
    }
}

pub(super) fn scroll_track_contains(bounds: &ScrollBounds, x: f64, y: f64) -> bool {
    if !bounds.clips.iter().all(|clip| contains_clip(clip, x, y)) {
        return false;
    }
    let Some(geometry) = scroll_thumb_geometry(bounds) else {
        return false;
    };
    if bounds.horizontal {
        x >= f64::from(geometry.track_start)
            && x <= f64::from(geometry.track_start + geometry.track_extent)
            && y >= f64::from(bounds.y + bounds.height - bounds.inset - 10.0)
            && y <= f64::from(bounds.y + bounds.height - bounds.inset + 2.0)
    } else {
        y >= f64::from(geometry.track_start)
            && y <= f64::from(geometry.track_start + geometry.track_extent)
            && x >= f64::from(bounds.x + bounds.width - bounds.inset - 10.0)
            && x <= f64::from(bounds.x + bounds.width - bounds.inset)
    }
}

impl WidgetRenderer {
    /// Returns the largest vertical scroll range and its viewport height. The
    /// measurement CLI uses this as the page-level scroll target when no
    /// explicit scroll ID is supplied.
    pub(crate) fn primary_vertical_scroll_metrics(&self) -> Option<(f32, f32)> {
        self.scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))
            .map(|bounds| (bounds.height, bounds.max_offset))
    }

    pub(crate) fn primary_vertical_scroll_offset(&self) -> Option<f32> {
        self.scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))
            .map(|bounds| bounds.motion.get().offset)
    }

    pub(crate) fn request_primary_horizontal_scroll(&mut self, offset: f32) -> Option<(f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            animation_target: None,
            animation_started: None,
            ..previous
        });
        self.last_animation_tick = Some(Instant::now());
        self.propagate_synced_scroll(&bounds, bounds.motion.get());
        self.invalidate_paint_cache();
        Some((bounds.width, bounds.max_offset))
    }

    /// Sets the largest vertical scroll view to an absolute logical offset.
    pub(crate) fn request_primary_vertical_scroll(&mut self, offset: f32) -> Option<(f32, f32)> {
        let bounds = self
            .scroll_bounds
            .iter()
            .filter(|bounds| !bounds.horizontal)
            .max_by(|left, right| left.max_offset.total_cmp(&right.max_offset))?
            .clone();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let previous = bounds.motion.get();
        bounds.motion.set(ScrollMotion {
            offset: target,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            animation_target: None,
            animation_started: None,
            ..previous
        });
        self.last_animation_tick = Some(Instant::now());
        self.propagate_synced_scroll(&bounds, bounds.motion.get());
        self.invalidate_paint_cache();
        Some((bounds.height, bounds.max_offset))
    }

    /// Applies an imperative request to the currently mounted scroll view with
    /// a matching public ID. The active bounds provide the authoritative clamp.
    pub(crate) fn request_scroll(&mut self, id: &str, offset: f32, duration_ms: u32) -> bool {
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.id.as_deref() == Some(id))
            .cloned()
        else {
            return false;
        };
        let previous = bounds.motion.get();
        let target = finite_scroll_offset(offset, bounds.max_offset);
        let now = Instant::now();
        let next = if duration_ms == 0 || target == previous.offset {
            ScrollMotion {
                offset: target,
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                last_max_offset: bounds.max_offset,
                animation_target: None,
                animation_started: None,
                ..previous
            }
        } else {
            ScrollMotion {
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                animation_from: previous.offset,
                animation_target: Some(target),
                animation_started: Some(now),
                animation_duration_ms: duration_ms,
                last_max_offset: bounds.max_offset,
                ..previous
            }
        };
        bounds.motion.set(next);
        self.last_animation_tick = Some(now);
        if next.animation_target.is_none() {
            self.propagate_synced_scroll(&bounds, next);
        }
        self.invalidate_paint_cache();
        true
    }

    /// Reveals a mounted descendant by adjusting the requested scroll viewport
    /// to the nearest edge that keeps the target visible.
    pub(crate) fn request_ensure_visible(
        &mut self,
        id: &str,
        target: crate::view::ViewId,
        duration_ms: u32,
    ) -> bool {
        fn locate(
            node: &crate::view::ViewNode,
            layout_tree: &crate::layout::LayoutTree,
            layout_nodes: &HashMap<crate::view::ViewId, taffy::NodeId>,
            origin: (f32, f32),
            requested_scroll: &str,
            nearest_scroll: Option<(String, f32, f32)>,
            target: crate::view::ViewId,
        ) -> Option<(String, f32, f32, f32, f32, f32, f32)> {
            let layout = layout_tree.layout(*layout_nodes.get(&node.id)?).ok()?;
            let x = origin.0 + layout.location.x;
            let y = origin.1 + layout.location.y;
            let scroll_id = match &node.kind {
                ViewKind::ScrollView { id, .. } | ViewKind::HorizontalScrollView { id, .. } => {
                    id.as_deref()
                }
                ViewKind::VirtualList { source_id, .. } => source_id.as_deref(),
                _ => None,
            };
            let nearest_scroll = if let Some(scroll_id) = scroll_id
                && scroll_id == requested_scroll
            {
                Some((scroll_id.to_owned(), x, y))
            } else {
                nearest_scroll
            };
            if node.id == target {
                let (scroll_id, scroll_x, scroll_y) = nearest_scroll?;
                return Some((
                    scroll_id,
                    scroll_x,
                    scroll_y,
                    x,
                    y,
                    layout.size.width,
                    layout.size.height,
                ));
            }
            node.children.iter().find_map(|child| {
                locate(
                    child,
                    layout_tree,
                    layout_nodes,
                    (x, y),
                    requested_scroll,
                    nearest_scroll.clone(),
                    target,
                )
            })
        }

        let Some(tree) = self.last_painted_tree.as_ref() else {
            return false;
        };
        let Some((_, scroll_x, scroll_y, target_x, target_y, target_width, target_height)) = locate(
            &tree.root,
            &self.layout_tree,
            &self.layout_nodes,
            (0.0, 0.0),
            id,
            None,
            target,
        ) else {
            // The target may be absent because a virtualized row is not mounted yet.
            return false;
        };
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.id.as_deref() == Some(id))
            .cloned()
        else {
            return false;
        };

        let (target_start, target_extent, viewport_extent) = if bounds.horizontal {
            (target_x - scroll_x, target_width, bounds.width)
        } else {
            (target_y - scroll_y, target_height, bounds.height)
        };
        let current = finite_scroll_offset(bounds.motion.get().offset, bounds.max_offset);
        // Layout positions are unscrolled content coordinates; align only when
        // the target crosses an edge so already visible content does not jump.
        let visible_start = current;
        let visible_end = current + viewport_extent;
        let next = if target_start < visible_start {
            target_start
        } else if target_start + target_extent > visible_end {
            target_start + target_extent - viewport_extent
        } else {
            return true;
        };
        self.request_scroll(id, next.max(0.0), duration_ms)
    }

    /// Reveals a virtual-list item by index without requiring its row node to
    /// exist in the mounted window yet.
    pub(crate) fn request_ensure_index_visible(
        &mut self,
        id: &str,
        index: usize,
        duration_ms: u32,
    ) -> bool {
        fn find_list(
            node: &crate::view::ViewNode,
            source_id: &str,
        ) -> Option<VirtualListScrollTarget> {
            if let ViewKind::VirtualList {
                row_height,
                row_heights,
                grid,
                total_count,
                source_id: Some(id),
                ..
            } = &node.kind
                && id == source_id
            {
                return Some(VirtualListScrollTarget {
                    total_count: *total_count,
                    row_height: *row_height,
                    row_heights: row_heights.clone(),
                    grid: *grid,
                });
            }
            node.children
                .iter()
                .find_map(|child| find_list(child, source_id))
        }

        let Some(tree) = self.last_painted_tree.as_ref() else {
            return false;
        };
        let Some(list) = find_list(&tree.root, id) else {
            return false;
        };
        if index >= list.total_count {
            return false;
        }
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| bounds.id.as_deref() == Some(id) && !bounds.horizontal)
            .cloned()
        else {
            return false;
        };

        let (target_start, target_extent) = if let Some(grid) = list.grid {
            let columns = render::adaptive_grid_column_count(
                bounds.width,
                grid.min_item_width,
                grid.max_columns,
                grid.spacing,
                list.total_count,
            );
            let row = index / columns;
            let row_start = (row as u64)
                .saturating_mul(u64::from(list.row_height).saturating_add(u64::from(grid.spacing)));
            (row_start as f32, list.row_height as f32)
        } else {
            let metrics = if let Some(heights) = &list.row_heights {
                crate::layout::VirtualListMetrics::new(heights)
            } else {
                crate::layout::VirtualListMetrics::uniform(list.total_count, list.row_height)
            };
            let Some(metrics) = metrics else {
                return false;
            };
            let start = metrics.offset_of(index) as f32;
            let extent = list
                .row_heights
                .as_ref()
                .and_then(|heights| heights.get(index))
                .copied()
                .unwrap_or(list.row_height) as f32;
            (start, extent)
        };
        let current = finite_scroll_offset(bounds.motion.get().offset, bounds.max_offset);
        let visible_end = current + bounds.height;
        let next = if target_start < current {
            target_start
        } else if target_start + target_extent > visible_end {
            target_start + target_extent - bounds.height
        } else {
            return true;
        };
        self.request_scroll(id, next.max(0.0), duration_ms)
    }

    /// Returns whether a touch starting here can be claimed by a scroll viewport.
    pub fn touch_scrollable_at(&mut self, x: f64, y: f64) -> bool {
        if self.scroll_bounds.iter().rev().any(|bounds| {
            bounds.max_offset > 0.0
                && x >= f64::from(bounds.x)
                && y >= f64::from(bounds.y)
                && x < f64::from(bounds.x + bounds.width)
                && y < f64::from(bounds.y + bounds.height)
                && bounds
                    .clips
                    .iter()
                    .all(|clip| super::contains_clip(clip, x, y))
        }) {
            return true;
        }

        // Copy only the topmost matching multiline field so the text measurement
        // can use the mutable cache after the bounds list borrow has ended.
        let field = self
            .text_field_bounds
            .iter()
            .rev()
            .find(|field| {
                field.multiline
                    && x >= f64::from(field.x)
                    && y >= f64::from(field.y)
                    && x < f64::from(field.x + field.width)
                    && y < f64::from(field.y + field.height)
                    && field
                        .clips
                        .iter()
                        .all(|clip| super::contains_clip(clip, x, y))
            })
            .cloned();
        field.is_some_and(|field| {
            self.text_area_content_height(
                &field.value,
                (field.width - 24.0).max(1.0),
                self.theme.typography.input_size as f32,
            ) > (field.height - 24.0).max(1.0)
        })
    }

    /// Scrolls the topmost scroll view beneath the pointer by the supplied pixel delta.
    pub fn scroll_at(&mut self, x: f64, y: f64, delta_y: f64) -> bool {
        self.scroll_at_with_precision(x, y, delta_y, false)
    }

    /// Starts a captured drag when the pointer is over a visible scroll thumb.
    pub fn begin_scroll_thumb_drag(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| scroll_thumb_contains(bounds, x, y))
            .cloned()
        else {
            return false;
        };
        let Some(geometry) = scroll_thumb_geometry(&bounds) else {
            return false;
        };
        let pointer_axis = (if bounds.horizontal { x } else { y }) as f32;
        self.active_scroll_thumb = Some(ActiveScrollThumbDrag {
            identity: bounds.identity,
            grab_offset: pointer_axis - geometry.thumb_start,
            track_page_click: false,
        });
        true
    }

    /// Starts a thumb drag or pages the list when the scrollbar track is clicked.
    /// A track click is captured through pointer-up so it cannot activate a view underneath.
    pub fn begin_scrollbar_pointer(&mut self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .rev()
            .find(|bounds| {
                scroll_thumb_contains(bounds, x, y) || scroll_track_contains(bounds, x, y)
            })
            .cloned()
        else {
            return false;
        };
        if scroll_thumb_contains(&bounds, x, y) {
            return self.begin_scroll_thumb_drag(x, y);
        }
        let Some(geometry) = scroll_thumb_geometry(&bounds) else {
            return false;
        };
        let pointer_axis = (if bounds.horizontal { x } else { y }) as f32;
        if !pointer_axis.is_finite() {
            return false;
        }
        let thumb_end = geometry.thumb_start + geometry.thumb_extent;
        let page_direction = if pointer_axis < geometry.thumb_start {
            -1.0
        } else if pointer_axis > thumb_end {
            1.0
        } else {
            return self.begin_scroll_thumb_drag(x, y);
        };
        let previous = bounds.motion.get();
        let page_extent = if bounds.horizontal {
            bounds.width
        } else {
            bounds.height
        };
        let next_offset = finite_scroll_offset(
            previous.offset + page_direction * (page_extent * 0.9).max(1.0),
            bounds.max_offset,
        );
        if next_offset.to_bits() != previous.offset.to_bits() {
            let next = ScrollMotion {
                offset: next_offset,
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                last_max_offset: bounds.max_offset,
                animation_target: None,
                animation_started: None,
                ..previous
            };
            bounds.motion.set(next);
            self.propagate_synced_scroll(&bounds, next);
            self.invalidate_paint_cache();
        }
        self.active_scroll_thumb = Some(ActiveScrollThumbDrag {
            identity: bounds.identity,
            grab_offset: 0.0,
            track_page_click: true,
        });
        true
    }

    pub fn is_scroll_thumb_drag_active(&self) -> bool {
        self.active_scroll_thumb
            .as_ref()
            .is_some_and(|active| !active.track_page_click)
    }

    /// Updates a captured scroll-thumb drag, clamping at both ends of the range.
    pub fn update_scroll_thumb_drag(&mut self, x: f64, y: f64) -> bool {
        let Some(active) = self.active_scroll_thumb.clone() else {
            return false;
        };
        if active.track_page_click {
            return false;
        }
        let Some(bounds) = self
            .scroll_bounds
            .iter()
            .find(|bounds| bounds.identity == active.identity)
            .cloned()
        else {
            self.active_scroll_thumb = None;
            return false;
        };
        let Some(geometry) = scroll_thumb_geometry(&bounds) else {
            return false;
        };
        let travel = (geometry.track_extent - geometry.thumb_extent).max(0.0);
        if travel <= 0.0 {
            return false;
        }
        let pointer_axis = (if bounds.horizontal { x } else { y }) as f32;
        if !pointer_axis.is_finite() {
            return false;
        }
        let progress =
            ((pointer_axis - active.grab_offset - geometry.track_start) / travel).clamp(0.0, 1.0);
        let next_offset = finite_scroll_offset(progress * bounds.max_offset, bounds.max_offset);
        let previous = bounds.motion.get();
        if (next_offset - previous.offset).abs() <= f32::EPSILON {
            return false;
        }
        let next = ScrollMotion {
            offset: next_offset,
            velocity: 0.0,
            overscroll: 0.0,
            spring_velocity: 0.0,
            overscroll_held: false,
            last_max_offset: bounds.max_offset,
            animation_target: None,
            animation_started: None,
            ..previous
        };
        bounds.motion.set(next);
        self.propagate_synced_scroll(&bounds, next);
        self.invalidate_paint_cache();
        true
    }

    pub fn end_scroll_thumb_drag(&mut self) -> bool {
        self.active_scroll_thumb.take().is_some()
    }

    /// Moves the innermost vertical scroll region under the pointer by a page.
    /// If it is already at that edge, the remaining page movement bubbles to its parent.
    pub fn page_scroll_at(&mut self, x: f64, y: f64, direction: i32) -> bool {
        if !x.is_finite() || !y.is_finite() || direction == 0 {
            return false;
        }
        let focused = self.focused_identity().cloned();
        let mut candidates = Vec::new();
        if let Some(focused) = focused {
            candidates.extend(
                self.scroll_bounds
                    .iter()
                    .rev()
                    .filter(|bounds| {
                        !bounds.horizontal
                            && focused.segments.starts_with(&bounds.identity.segments)
                    })
                    .cloned(),
            );
        }
        if candidates.is_empty() {
            candidates.extend(
                self.scroll_bounds
                    .iter()
                    .rev()
                    .filter(|bounds| {
                        !bounds.horizontal
                            && x >= f64::from(bounds.x)
                            && y >= f64::from(bounds.y)
                            && x < f64::from(bounds.x + bounds.width)
                            && y < f64::from(bounds.y + bounds.height)
                            && bounds
                                .clips
                                .iter()
                                .all(|clip| super::contains_clip(clip, x, y))
                    })
                    .cloned(),
            );
        }
        for bounds in candidates {
            let previous = bounds.motion.get();
            let page = (bounds.height * 0.9).max(1.0);
            let next_offset = finite_scroll_offset(
                previous.offset + page * direction.signum() as f32,
                bounds.max_offset,
            );
            if next_offset.to_bits() == previous.offset.to_bits() {
                continue;
            }
            let next = ScrollMotion {
                offset: next_offset,
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                last_max_offset: bounds.max_offset,
                ..previous
            };
            bounds.motion.set(next);
            self.propagate_synced_scroll(&bounds, next);
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    /// Applies a scroll delta and optionally estimates touchpad momentum.
    pub fn scroll_at_with_precision(
        &mut self,
        x: f64,
        y: f64,
        delta_y: f64,
        precise: bool,
    ) -> bool {
        self.scroll_at_with_axes(x, y, 0.0, delta_y, precise)
    }

    pub fn scroll_at_with_axes(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
    ) -> bool {
        self.scroll_at_with_axes_kind(x, y, delta_x, delta_y, precise, false)
    }

    pub fn touch_scroll_at_with_axes(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    ) -> bool {
        self.scroll_at_with_axes_kind(x, y, delta_x, delta_y, true, true)
    }

    fn scroll_at_with_axes_kind(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
        touch_drag: bool,
    ) -> bool {
        let (delta_x, delta_y) = self.lock_scroll_axis(delta_x, delta_y);
        let delta_y = delta_y * f64::from(self.scroll_physics.delta_scale);
        let delta_x = delta_x * f64::from(self.scroll_physics.delta_scale);
        let text_area = self
            .text_field_bounds
            .iter()
            .rev()
            .find(|field| {
                field.multiline
                    && x >= f64::from(field.x)
                    && y >= f64::from(field.y)
                    && x < f64::from(field.x + field.width)
                    && y < f64::from(field.y + field.height)
            })
            .cloned();
        if let Some(field) = text_area {
            let content_height = self.text_area_content_height(
                &field.value,
                field.width - 24.0,
                self.theme.typography.input_size as f32,
            );
            let max_offset = (content_height - (field.height - 24.0).max(1.0)).max(0.0);
            let previous = field.editor.get().vertical_scroll;
            let next = finite_scroll_offset(previous - delta_y as f32, max_offset);
            if next != previous {
                field.editor.update(|editor| editor.vertical_scroll = next);
                self.invalidate_paint_cache();
                return true;
            }
        }
        let now = Instant::now();
        let mut remaining_x = delta_x;
        let mut remaining_y = delta_y;
        let mut consumed = false;
        // Try nested scroll regions from the inside out. When an inner region
        // reaches an edge, pass only the unconsumed delta to its parent.
        for bounds in self.scroll_bounds.iter().rev().filter(|bounds| {
            x >= f64::from(bounds.x)
                && y >= f64::from(bounds.y)
                && x < f64::from(bounds.x + bounds.width)
                && y < f64::from(bounds.y + bounds.height)
        }) {
            let scroll_delta = if bounds.horizontal {
                &mut remaining_x
            } else {
                &mut remaining_y
            };
            if *scroll_delta == 0.0 {
                continue;
            }
            let previous = bounds.motion.get();
            let requested = previous.offset + previous.overscroll - *scroll_delta as f32;
            let next_offset = finite_scroll_offset(requested, bounds.max_offset);
            let raw_overscroll = requested - next_offset;
            let extent = if bounds.horizontal {
                bounds.width
            } else {
                bounds.height
            };
            let next_overscroll = elastic_overscroll(raw_overscroll, extent);
            let actual_delta =
                next_offset + next_overscroll - previous.offset - previous.overscroll;
            if actual_delta == 0.0 {
                continue;
            }
            *scroll_delta += f64::from(actual_delta);
            consumed = true;
            let velocity = if precise {
                let elapsed = self
                    .last_scroll_event
                    .map(|last| now.duration_since(last).as_secs_f32())
                    .filter(|seconds| *seconds > 0.0 && *seconds < 0.15)
                    .unwrap_or(1.0 / 60.0);
                let blend = self.scroll_physics.velocity_blend;
                let retained = 1.0 - blend;
                ((if previous.velocity.is_finite() {
                    previous.velocity
                } else {
                    0.0
                }) * retained
                    + actual_delta / elapsed * blend)
                    .clamp(
                        -self.scroll_physics.max_velocity,
                        self.scroll_physics.max_velocity,
                    )
            } else {
                0.0
            };
            bounds.motion.set(ScrollMotion {
                offset: next_offset,
                velocity,
                overscroll: next_overscroll,
                spring_velocity: 0.0,
                overscroll_held: touch_drag && next_overscroll != 0.0,
                animation_target: None,
                animation_started: None,
                ..previous
            });
            self.propagate_synced_scroll(
                bounds,
                ScrollMotion {
                    offset: next_offset,
                    velocity,
                    overscroll: next_overscroll,
                    spring_velocity: 0.0,
                    overscroll_held: touch_drag && next_overscroll != 0.0,
                    animation_target: None,
                    animation_started: None,
                    ..previous
                },
            );
        }
        if !consumed {
            return false;
        }
        self.last_scroll_event = Some(now);
        self.last_animation_tick = Some(now);
        true
    }

    pub(super) fn propagate_synced_scroll(
        &self,
        source: &ScrollBounds,
        source_motion: ScrollMotion,
    ) {
        let Some(group) = &source.sync_group else {
            return;
        };
        let progress = if source.sync_proportional && source.max_offset > 0.0 {
            (source_motion.offset / source.max_offset).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let velocity_progress = if source.sync_proportional && source.max_offset > 0.0 {
            source_motion.velocity / source.max_offset
        } else {
            0.0
        };
        let source_extent = if source.horizontal {
            source.width
        } else {
            source.height
        };
        let overscroll_progress = if source.sync_proportional && source_extent > 0.0 {
            source_motion.overscroll / source_extent
        } else {
            0.0
        };
        // Scroll offsets are axis-local. Only synchronize peers on the same axis;
        // horizontal scroll groups must not write a vertical list's offset.
        for peer in self.scroll_bounds.iter().filter(|peer| {
            peer.sync_group.as_ref() == Some(group)
                && peer.identity != source.identity
                && peer.horizontal == source.horizontal
        }) {
            let previous = peer.motion.get();
            let offset = if source.sync_proportional {
                progress * peer.max_offset
            } else {
                source_motion.offset.min(peer.max_offset)
            };
            let overscroll = if source.sync_proportional {
                overscroll_progress
                    * if peer.horizontal {
                        peer.width
                    } else {
                        peer.height
                    }
            } else {
                source_motion.overscroll
            };
            peer.motion.set(ScrollMotion {
                offset: finite_scroll_offset(offset, peer.max_offset),
                velocity: if source.sync_proportional {
                    velocity_progress * peer.max_offset
                } else {
                    source_motion.velocity
                },
                overscroll: elastic_overscroll(overscroll, peer.height),
                spring_velocity: if source.sync_proportional {
                    source_motion.spring_velocity / source.height.max(1.0) * peer.height
                } else {
                    source_motion.spring_velocity
                },
                overscroll_held: source_motion.overscroll_held,
                last_max_offset: peer.max_offset,
                animation_target: None,
                animation_started: None,
                ..previous
            });
        }
    }

    fn lock_scroll_axis(&mut self, delta_x: f64, delta_y: f64) -> (f64, f64) {
        if delta_x == 0.0 && delta_y == 0.0 {
            return (delta_x, delta_y);
        }
        let now = Instant::now();
        let prior_lock = self.scroll_axis_lock.filter(|lock| {
            now.saturating_duration_since(lock.last_event) <= std::time::Duration::from_millis(160)
        });
        let horizontal = if let Some(lock) = prior_lock {
            let current = if lock.horizontal {
                delta_x.abs()
            } else {
                delta_y.abs()
            };
            let other = if lock.horizontal {
                delta_y.abs()
            } else {
                delta_x.abs()
            };
            if other > current * 1.6 && other >= 4.0 {
                !lock.horizontal
            } else {
                lock.horizontal
            }
        } else {
            delta_x.abs() > delta_y.abs()
        };
        self.scroll_axis_lock = Some(ScrollAxisLock {
            horizontal,
            last_event: now,
        });
        if horizontal {
            (delta_x, 0.0)
        } else {
            (0.0, delta_y)
        }
    }

    /// Reports whether a held pointer drag is close enough to a scroll edge to
    /// keep the native event loop ticking while the pointer stays still.
    pub fn has_drag_autoscroll_candidate(&self) -> bool {
        let Some(drag) = self
            .pending_pointer_drag
            .as_ref()
            .filter(|drag| drag.active)
        else {
            return false;
        };
        self.scroll_bounds
            .iter()
            .rev()
            .any(|bounds| scroll_edge_speed(bounds, drag.current_x, drag.current_y).is_some())
    }

    /// Advances edge scrolling for an active pointer drag. The rate scales
    /// with proximity to the edge and is independent of display refresh rate.
    pub fn advance_drag_autoscroll(&mut self, now: Instant) -> bool {
        let Some(drag) = self
            .pending_pointer_drag
            .as_ref()
            .filter(|drag| drag.active)
        else {
            self.last_drag_autoscroll_tick = None;
            return false;
        };
        let (x, y) = (drag.current_x, drag.current_y);
        let elapsed = self
            .last_drag_autoscroll_tick
            .replace(now)
            .map(|last| now.duration_since(last).as_secs_f32().clamp(0.0, 0.05))
            .unwrap_or(0.0);
        if elapsed <= 0.0 {
            return false;
        }
        for bounds in self.scroll_bounds.iter().rev() {
            let Some(speed) = scroll_edge_speed(bounds, x, y) else {
                continue;
            };
            let motion = bounds.motion.get();
            let next = finite_scroll_offset(motion.offset + speed * elapsed, bounds.max_offset);
            if next == motion.offset {
                continue;
            }
            bounds.motion.set(ScrollMotion {
                offset: next,
                velocity: 0.0,
                ..motion
            });
            self.last_animation_tick = Some(now);
            self.invalidate_paint_cache();
            return true;
        }
        false
    }

    /// Releases rubber-band displacement after the active finger lifts.
    pub fn end_touch_scroll(&mut self) -> bool {
        let mut released = false;
        for bounds in &self.scroll_bounds {
            let motion = bounds.motion.get();
            if motion.overscroll_held {
                bounds.motion.set(ScrollMotion {
                    overscroll_held: false,
                    ..motion
                });
                released = true;
            }
        }
        if released {
            self.last_animation_tick = Some(Instant::now());
            self.invalidate_paint_cache();
        }
        released
    }

    /// Advances touchpad glides and rubber-band springs with frame-rate
    /// independent motion.
    pub fn advance_scroll_animations(&mut self, now: Instant) -> bool {
        let Some(last) = self.last_animation_tick.replace(now) else {
            return false;
        };
        let elapsed = now.duration_since(last).as_secs_f32().clamp(0.0, 0.05);
        if elapsed == 0.0 {
            return false;
        }
        let decay = (-elapsed / self.scroll_physics.decay_seconds).exp();
        let mut changed = false;
        let mut synchronized_updates = Vec::new();
        for bounds in &self.scroll_bounds {
            let mut motion = bounds.motion.get();
            if let (Some(target), Some(started)) =
                (motion.animation_target, motion.animation_started)
            {
                let duration =
                    Duration::from_millis(u64::from(motion.animation_duration_ms.max(1)));
                let progress = (now.duration_since(started).as_secs_f32() / duration.as_secs_f32())
                    .clamp(0.0, 1.0);
                let eased = progress * progress * (3.0 - 2.0 * progress);
                motion.offset = finite_scroll_offset(
                    motion.animation_from + (target - motion.animation_from) * eased,
                    bounds.max_offset,
                );
                motion.velocity = 0.0;
                motion.overscroll = 0.0;
                motion.spring_velocity = 0.0;
                if progress >= 1.0 {
                    motion.animation_target = None;
                    motion.animation_started = None;
                }
                bounds.motion.set(motion);
                synchronized_updates.push((bounds.identity.clone(), motion));
                changed = true;
                continue;
            }
            let velocity = if motion.velocity.is_finite() {
                motion.velocity
            } else {
                0.0
            };
            let mut motion_changed = false;
            if !motion.overscroll_held && velocity.abs() >= self.scroll_physics.stop_velocity {
                let proposed = motion.offset + velocity * elapsed;
                let clamped = finite_scroll_offset(proposed, bounds.max_offset);
                motion.offset = clamped;
                if clamped != proposed {
                    let extent = if bounds.horizontal {
                        bounds.width
                    } else {
                        bounds.height
                    };
                    motion.overscroll = elastic_overscroll(proposed - clamped, extent);
                    motion.spring_velocity = velocity;
                    motion.velocity = 0.0;
                } else {
                    motion.velocity = velocity * decay;
                }
                motion_changed = true;
            } else if !motion.overscroll_held && motion.velocity != 0.0 {
                motion.velocity = 0.0;
                motion_changed = true;
            }

            if !motion.overscroll_held && motion.overscroll != 0.0 {
                // Critically damped spring returns to rest without oscillation.
                const SPRING_OMEGA: f32 = 14.0;
                const SPRING_DAMPING: f32 = 28.0;
                let acceleration = -SPRING_OMEGA * SPRING_OMEGA * motion.overscroll
                    - SPRING_DAMPING * motion.spring_velocity;
                motion.spring_velocity += acceleration * elapsed;
                motion.overscroll += motion.spring_velocity * elapsed;
                if motion.overscroll.abs() < 0.15 && motion.spring_velocity.abs() < 3.0 {
                    motion.overscroll = 0.0;
                    motion.spring_velocity = 0.0;
                }
                motion_changed = true;
            }
            if motion_changed {
                bounds.motion.set(motion);
                synchronized_updates.push((bounds.identity.clone(), motion));
                changed = true;
            }
        }
        for (identity, motion) in synchronized_updates {
            if let Some(source) = self
                .scroll_bounds
                .iter()
                .find(|bounds| bounds.identity == identity)
                .cloned()
            {
                self.propagate_synced_scroll(&source, motion);
            }
        }
        changed
    }

    pub fn has_active_scroll_animation(&self) -> bool {
        self.scroll_bounds.iter().any(|bounds| {
            let motion = bounds.motion.get();
            motion.animation_target.is_some()
                || (!motion.overscroll_held
                    && motion.velocity.is_finite()
                    && motion.velocity.abs() >= self.scroll_physics.stop_velocity)
                || (!motion.overscroll_held && motion.overscroll.abs() >= 0.15)
        })
    }

    /// Stops an in-flight scroll glide when the user presses inside that
    /// scroll region. Returns true when the press should only stop motion and
    /// must not activate the content underneath it.
    pub fn stop_scroll_animation_at(&mut self, x: f64, y: f64) -> bool {
        let mut stopped = false;
        for bounds in self.scroll_bounds.iter().rev().filter(|bounds| {
            x >= f64::from(bounds.x)
                && y >= f64::from(bounds.y)
                && x < f64::from(bounds.x + bounds.width)
                && y < f64::from(bounds.y + bounds.height)
        }) {
            let motion = bounds.motion.get();
            let moving = (motion.velocity.is_finite()
                && motion.velocity.abs() >= self.scroll_physics.stop_velocity)
                || motion.overscroll.abs() >= 0.15
                || motion.animation_target.is_some();
            if !moving {
                continue;
            }
            bounds.motion.set(ScrollMotion {
                velocity: 0.0,
                overscroll: 0.0,
                spring_velocity: 0.0,
                overscroll_held: false,
                animation_target: None,
                animation_started: None,
                ..motion
            });
            stopped = true;
        }
        if stopped {
            self.last_animation_tick = None;
            self.invalidate_paint_cache();
        }
        stopped
    }
}

fn scroll_edge_speed(bounds: &ScrollBounds, x: f64, y: f64) -> Option<f32> {
    if bounds.max_offset <= 0.0
        || x < f64::from(bounds.x)
        || y < f64::from(bounds.y)
        || x >= f64::from(bounds.x + bounds.width)
        || y >= f64::from(bounds.y + bounds.height)
        || !bounds
            .clips
            .iter()
            .all(|clip| super::contains_clip(clip, x, y))
    {
        return None;
    }
    let (start, span, coordinate) = if bounds.horizontal {
        (bounds.x, bounds.width, x as f32)
    } else {
        (bounds.y, bounds.height, y as f32)
    };
    let band = (span * 0.12).clamp(18.0, 56.0).min(span * 0.5);
    if band <= 0.0 {
        return None;
    }
    let leading_distance = coordinate - start;
    let trailing_distance = start + span - coordinate;
    let (direction, distance) = if leading_distance < band {
        (-1.0, leading_distance)
    } else if trailing_distance < band {
        (1.0, trailing_distance)
    } else {
        return None;
    };
    let proximity = (1.0 - (distance / band).clamp(0.0, 1.0)).powi(2);
    let signed_speed = direction * 900.0 * proximity;
    let offset = bounds.motion.get().offset;
    if (signed_speed < 0.0 && offset <= 0.0) || (signed_speed > 0.0 && offset >= bounds.max_offset)
    {
        None
    } else {
        Some(signed_speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(max_offset: f32, horizontal: bool) -> ScrollBounds {
        ScrollBounds {
            identity: crate::view::NodePath { segments: vec![] },
            id: Some("list".to_owned()),
            motion: StateContext::default().state(ScrollMotion::default()),
            sync_group: None,
            sync_proportional: false,
            x: 12.0,
            y: 18.0,
            width: 240.0,
            height: 180.0,
            max_offset,
            horizontal,
            inset: 2.0,
            clips: Vec::new(),
        }
    }

    #[test]
    fn controller_scrolls_immediately_and_animates_to_a_clamped_target() {
        let mut renderer = WidgetRenderer::default();
        let bounds = bounds(120.0, false);
        let motion = bounds.motion.clone();
        renderer.scroll_bounds.push(bounds);

        assert!(renderer.request_scroll("list", 80.0, 0));
        assert_eq!(motion.get().offset, 80.0);

        assert!(renderer.request_scroll("list", 500.0, 1_000));
        assert_eq!(motion.get().animation_target, Some(120.0));
        let started = motion.get().animation_started.expect("animation starts");
        assert!(renderer.advance_scroll_animations(started + Duration::from_millis(500)));
        let midpoint = motion.get().offset;
        assert!(midpoint > 80.0 && midpoint < 120.0);
        assert!(renderer.advance_scroll_animations(started + Duration::from_millis(1_000)));
        assert_eq!(motion.get().offset, 120.0);
        assert_eq!(motion.get().animation_target, None);
    }

    #[test]
    fn overflowing_scroll_view_paints_a_thumb_for_both_axes() {
        for horizontal in [false, true] {
            let mut scene = Scene::new();
            let bounds = bounds(640.0, horizontal);

            paint_scroll_thumb(&mut scene, &bounds, &Theme::dark());

            assert_eq!(scene.encoding().draw_tags.len(), 1);
        }
    }

    #[test]
    fn scroll_view_without_overflow_paints_no_thumb() {
        let mut scene = Scene::new();
        paint_scroll_thumb(&mut scene, &bounds(0.0, false), &Theme::light());

        assert!(scene.encoding().draw_tags.is_empty());
    }
}
