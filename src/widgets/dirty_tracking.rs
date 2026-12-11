use super::*;
use crate::dirty_region::{DirtyRect, DirtyRegion, should_repaint, track_dirty, union_dirty};
use crate::layout::LayoutBox;

impl WidgetRenderer {
    /// Computes the coalesced dirty region between the previous frame and the
    /// current retained `layout_tree` bounds using [`crate::dirty_region`].
    pub(crate) fn collect_abs_bounds(
        &self,
        layout: &LayoutTree,
        node: &crate::view::ViewNode,
        parent_x: f32,
        parent_y: f32,
        out: &mut HashMap<crate::view::NodePath, [f32; 4]>,
    ) {
        if let Some(&layout_id) = self.layout_nodes.get(&node.id)
            && let Ok(box_layout) = layout.layout(layout_id)
        {
            let abs_x = parent_x + box_layout.location.x;
            let abs_y = parent_y + box_layout.location.y;
            out.insert(
                node.identity.clone(),
                [abs_x, abs_y, box_layout.size.width, box_layout.size.height],
            );
            for child in &node.children {
                self.collect_abs_bounds(layout, child, abs_x, abs_y, out);
            }
        }
    }

    pub(crate) fn update_dirty_region_from_layout(
        &mut self,
        layout: &LayoutTree,
        root: &crate::view::ViewNode,
        origin_x: f32,
        origin_y: f32,
    ) {
        let mut current = HashMap::with_capacity(self.layout_nodes.len());
        self.collect_abs_bounds(layout, root, origin_x, origin_y, &mut current);
        let mut region = DirtyRegion::empty();
        for (identity, &new_b) in &current {
            let new_rect = DirtyRect::new(
                f64::from(new_b[0]),
                f64::from(new_b[1]),
                f64::from(new_b[2]),
                f64::from(new_b[3]),
            );
            let old_rect =
                self.prev_dirty_frame_bounds
                    .get(identity)
                    .map_or_else(DirtyRect::default, |&b| {
                        DirtyRect::new(
                            f64::from(b[0]),
                            f64::from(b[1]),
                            f64::from(b[2]),
                            f64::from(b[3]),
                        )
                    });
            region = union_dirty(region, track_dirty(old_rect, new_rect));
        }
        for (identity, &old_b) in &self.prev_dirty_frame_bounds {
            if !current.contains_key(identity) {
                let old_rect = DirtyRect::new(
                    f64::from(old_b[0]),
                    f64::from(old_b[1]),
                    f64::from(old_b[2]),
                    f64::from(old_b[3]),
                );
                region = union_dirty(region, track_dirty(old_rect, DirtyRect::default()));
            }
        }
        self.last_dirty_region = region;
        self.prev_dirty_frame_bounds = current;
    }

    /// Coalesced dirty region from the most recently painted frame.
    pub fn last_dirty_region(&self) -> &DirtyRegion {
        &self.last_dirty_region
    }

    /// True when layout geometry changed compared to the previous frame.
    pub fn frame_needs_repaint(&self) -> bool {
        should_repaint(&self.last_dirty_region)
    }

    /// Number of unchanged subtrees skipped via `dirty_region` culling in the last paint.
    /// Drops retained offscreen textures and cached scenes when entering standby.
    pub(crate) fn clear_standby_resources(&mut self) {
        self.backdrop_blur_images.clear();
        self.liquid_glass_backdrops.clear();
        self.glass_swell_springs.clear();
        self.cached_scene = Scene::new();
        self.scene_cache_valid = false;
        self.prologue_cache_valid = false;
        self.tree_metadata_valid = false;
        self.cached_declarative_effects.clear();
        self.cached_declarative_media.clear();
        self.node_scene_cache.clear();
        self.node_scene_recency.clear();
        self.canvas_scene_cache.clear();
        self.canvas_revision_cache.clear();
        self.last_painted_tree = None;
    }

    /// Invalidates a single canvas slot's cached scene and revision (#111).
    pub fn invalidate_canvas(&mut self, canvas_id: &str) {
        self.canvas_scene_cache.remove(canvas_id);
        self.canvas_revision_cache.remove(canvas_id);
        self.scene_cache_valid = false;
    }

    pub fn dirty_region_skipped_nodes(&self) -> usize {
        self.dirty_region_skipped_nodes
    }

    /// True when `bounds` lies completely outside `last_dirty_region`.
    pub(crate) fn prune_stale_layout_nodes(
        &mut self,
        layout: &mut LayoutTree,
    ) -> Result<(), String> {
        let generation = self.layout_walk_generation;
        let removed_paths: Vec<_> = self
            .retained_layout_nodes
            .iter()
            .filter(|(_, (_, stamp))| *stamp != generation)
            .map(|(path, _)| path.clone())
            .collect();
        for path in removed_paths {
            if let Some((node, _)) = self.retained_layout_nodes.remove(&path) {
                layout.remove(node)?;
            }
        }
        Ok(())
    }

    pub(crate) fn node_outside_dirty_region(
        &self,
        parent_x: f32,
        parent_y: f32,
        bounds: &LayoutBox,
    ) -> bool {
        let rects = self.last_dirty_region.rects();
        if rects.is_empty() {
            return true;
        }
        let x0 = f64::from(parent_x + bounds.location.x);
        let y0 = f64::from(parent_y + bounds.location.y);
        let x1 = x0 + f64::from(bounds.size.width);
        let y1 = y0 + f64::from(bounds.size.height);
        !rects.iter().any(|r| {
            let rx1 = r.x + r.width;
            let ry1 = r.y + r.height;
            x0 < rx1 && x1 > r.x && y0 < ry1 && y1 > r.y
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::app::Viewport;
    use crate::lang::compile;
    use crate::testing::UiTestHarness;

    #[test]
    fn dirty_region_tracks_unchanged_and_moved_frames() {
        let src = r#"
app DirtyProbe {
  window { title: "D" size: 320, 160 min_size: 200, 100 }
  bind expanded: Bool = false;
  action toggle { expanded = !expanded; }
  view {
    HStack(spacing: 12) {
      VStack(spacing: 4) {
        Text("Static Sidebar")
      }
      VStack(spacing: 8) {
        Button("Toggle Layout Branch", action: toggle)
        If(expanded) {
          Text("On")
        } else {
          Text("Off")
        }
      }
    }
  }
}
"#;
        let runtime = compile("dirty_probe.ame", src).expect("compiles");
        let mut harness = UiTestHarness::new(
            runtime,
            Viewport {
                width: 320,
                height: 160,
            },
        )
        .expect("harness");
        // First frame transitions from empty -> populated bounds.
        assert!(harness.renderer().frame_needs_repaint());

        // Re-rendering the exact same state produces an empty dirty region.
        harness.refresh().expect("refresh");
        assert!(
            !harness.renderer().frame_needs_repaint(),
            "unchanged frame must not report dirty bounds"
        );

        // Toggling state inserts a new child and changes layout bounds -> dirty.
        let btn = harness.find_button("Toggle Layout Branch").expect("button");
        assert!(harness.click_button(btn).expect("click"));
        assert!(
            harness.renderer().frame_needs_repaint(),
            "layout change must produce a non-empty dirty region"
        );
        let total_area: f64 = harness
            .renderer()
            .last_dirty_region()
            .rects()
            .iter()
            .map(|r| r.area())
            .sum();
        assert!(total_area > 0.0);
        assert!(
            harness.renderer().dirty_region_skipped_nodes() > 0,
            "unchanged subtrees outside dirty_region should replay cached scenes"
        );
    }
}
