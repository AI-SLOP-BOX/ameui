use super::*;
use crate::dirty_region::{DirtyRect, DirtyRegion, should_repaint, track_dirty, union_dirty};

impl WidgetRenderer {
    /// Computes the coalesced dirty region between the previous frame and the
    /// current retained `layout_tree` bounds using [`crate::dirty_region`].
    pub(crate) fn update_dirty_region_from_inspector(&mut self) {
        if !self.layout_tree_valid {
            return;
        }
        let mut current = HashMap::with_capacity(self.retained_layout_nodes.len());
        for (identity, &(taffy_id, _)) in &self.retained_layout_nodes {
            if let Ok(box_layout) = self.layout_tree.layout(taffy_id) {
                current.insert(
                    identity.clone(),
                    [
                        box_layout.location.x,
                        box_layout.location.y,
                        box_layout.size.width,
                        box_layout.size.height,
                    ],
                );
            }
        }
        let mut region = DirtyRegion::empty();
        for (identity, &new_b) in &current {
            let new_rect = DirtyRect::new(
                f64::from(new_b[0]),
                f64::from(new_b[1]),
                f64::from(new_b[2]),
                f64::from(new_b[3]),
            );
            let old_rect = self.prev_dirty_frame_bounds.get(identity).map_or_else(
                DirtyRect::default,
                |&b| DirtyRect::new(f64::from(b[0]), f64::from(b[1]), f64::from(b[2]), f64::from(b[3])),
            );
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
    VStack(spacing: 8) {
      Button("Toggle", action: toggle)
      If(expanded) {
        Text("Extra Content")
      }
    }
  }
}
"#;
        let runtime = compile("dirty_probe.ame", src).expect("compiles");
        let mut harness =
            UiTestHarness::new(runtime, Viewport { width: 320, height: 160 }).expect("harness");
        // First frame transitions from empty -> populated bounds.
        assert!(harness.renderer().frame_needs_repaint());

        // Re-rendering the exact same state produces an empty dirty region.
        harness.refresh().expect("refresh");
        assert!(
            !harness.renderer().frame_needs_repaint(),
            "unchanged frame must not report dirty bounds"
        );

        // Toggling state inserts a new child and changes layout bounds -> dirty.
        let btn = harness.find_button("Toggle").expect("button");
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
    }
}
