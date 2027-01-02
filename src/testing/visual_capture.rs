use super::*;

impl<A: App> UiTestHarness<A> {
    /// Measure a node in logical layout coordinates and report its direct
    /// parent plus nearest enclosing layout container. This turns visual
    /// balance checks into repeatable assertions without opening a native
    /// window or inferring coordinates from screenshots.
    pub fn layout_metrics(&self, id: ViewId) -> Option<LayoutMetrics> {
        fn find<A: App>(
            harness: &UiTestHarness<A>,
            node: &crate::view::ViewNode,
            parent_origin: [f32; 2],
            parent_bounds: Option<[f32; 4]>,
            alignment_reference_bounds: Option<[f32; 4]>,
            target: ViewId,
        ) -> Option<LayoutMetrics> {
            let local = harness.renderer.layout_bounds(node.id)?;
            let bounds = [
                parent_origin[0] + local[0],
                parent_origin[1] + local[1],
                local[2],
                local[3],
            ];
            if node.id == target {
                let center = [bounds[0] + bounds[2] * 0.5, bounds[1] + bounds[3] * 0.5];
                let parent_center_delta = parent_bounds.map(|parent| {
                    [
                        center[0] - (parent[0] + parent[2] * 0.5),
                        center[1] - (parent[1] + parent[3] * 0.5),
                    ]
                });
                let alignment_center_delta = alignment_reference_bounds.map(|reference| {
                    [
                        center[0] - (reference[0] + reference[2] * 0.5),
                        center[1] - (reference[1] + reference[3] * 0.5),
                    ]
                });
                return Some(LayoutMetrics {
                    bounds,
                    center,
                    parent_bounds,
                    parent_center_delta,
                    alignment_reference_bounds,
                    alignment_center_delta,
                });
            }
            let child_alignment_reference = if is_alignment_container(&node.kind) {
                Some(bounds)
            } else {
                alignment_reference_bounds
            };
            node.children.iter().find_map(|child| {
                find(
                    harness,
                    child,
                    [bounds[0], bounds[1]],
                    Some(bounds),
                    child_alignment_reference,
                    target,
                )
            })
        }

        find(
            self,
            &self.tree.root,
            self.renderer.layout_origin()?,
            None,
            None,
            id,
        )
    }

    /// Find direct-child geometry that exceeds its parent's computed box.
    /// Scroll-view content is excluded because extending beyond its viewport
    /// is the intended behavior there.
    pub fn layout_overflows(&self) -> Vec<LayoutOverflow> {
        fn kind_action_id(kind: &crate::view::ViewKind) -> Option<String> {
            let value = serde_json::to_value(kind).ok()?;
            let fields = value.get("value")?;
            ["action_id", "change_action_id", "submit_action_id"]
                .into_iter()
                .find_map(|key| {
                    fields
                        .get(key)
                        .and_then(|id| id.as_str())
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                })
        }
        fn node_action_id(node: &crate::view::ViewNode) -> Option<String> {
            kind_action_id(&node.kind)
        }
        fn first_action_descendant<'a>(
            node: &'a crate::view::ViewNode,
        ) -> Option<&'a crate::view::ViewNode> {
            if node_action_id(node).is_some() {
                return Some(node);
            }
            node.children.iter().find_map(first_action_descendant)
        }
        fn visit<A: App>(
            harness: &UiTestHarness<A>,
            parent: &crate::view::ViewNode,
            ancestor_action: Option<&str>,
            output: &mut Vec<LayoutOverflow>,
        ) {
            let parent_bounds = harness.renderer.layout_bounds(parent.id);
            let scroll_parent = matches!(
                parent.kind,
                crate::view::ViewKind::ScrollView { .. }
                    | crate::view::ViewKind::HorizontalScrollView { .. }
                    | crate::view::ViewKind::VirtualList { .. }
                    | crate::view::ViewKind::HorizontalVirtualList { .. }
                    | crate::view::ViewKind::Responsive { .. }
            );
            for child in &parent.children {
                if !scroll_parent
                    && let (Some(parent_bounds), Some(child_bounds)) =
                        (parent_bounds, harness.renderer.layout_bounds(child.id))
                {
                    let overflow_x = (-child_bounds[0])
                        .max(child_bounds[0] + child_bounds[2] - parent_bounds[2])
                        .max(0.0);
                    let overflow_y = (-child_bounds[1])
                        .max(child_bounds[1] + child_bounds[3] - parent_bounds[3])
                        .max(0.0);
                    let horizontal = overflow_x > 1.0;
                    let vertical = overflow_y > 1.0;
                    if horizontal || vertical {
                        let identified = first_action_descendant(child);
                        let identity_node = identified.unwrap_or(child);
                        let action_id = identified
                            .and_then(node_action_id)
                            .or_else(|| node_action_id(parent))
                            .or_else(|| ancestor_action.map(str::to_owned));
                        output.push(LayoutOverflow {
                            parent: parent.id,
                            node: child.id,
                            horizontal,
                            vertical,
                            overflow_x,
                            overflow_y,
                            action_id,
                            label: Some(crate::widgets::inspector_node_label(identity_node)),
                            kind: Some(
                                crate::widgets::inspector_kind_name(&identity_node.kind)
                                    .to_string(),
                            ),
                        });
                    }
                }
                let child_ancestor_action = node_action_id(parent);
                visit(
                    harness,
                    child,
                    child_ancestor_action.as_deref().or(ancestor_action),
                    output,
                );
            }
        }
        let mut output = Vec::new();
        visit(self, &self.tree.root, None, &mut output);
        output
    }

    /// Report nodes whose layout rectangles are cut by an active paint clip.
    /// This is separate from [`Self::layout_overflows`]: a node can fit its
    /// parent and still be clipped by a scroll viewport or another clip layer.
    pub fn paint_clips(&mut self) -> Result<Vec<PaintClip>, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let clips = self
            .renderer
            .accessibility_clip_diagnostics()
            .into_iter()
            .map(|(node, bounds, visible_bounds)| PaintClip {
                node,
                bounds,
                visible_bounds,
            })
            .collect();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        Ok(clips)
    }

    /// Nodes painted on the most recent frame while accessibility capture
    /// was on. Bounds are in logical viewport coordinates and the label is
    /// the exact text the renderer drew (empty for non-text nodes).
    pub fn painted_nodes(&mut self) -> Result<Vec<PaintedNode>, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let nodes = self
            .renderer
            .measured_paint_nodes()
            .into_iter()
            .map(|(id, bounds, label)| PaintedNode { id, bounds, label })
            .collect();
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        Ok(nodes)
    }

    /// Number of exit-presence ghosts the renderer is currently retaining.
    /// A vanishing subtree stays painted as a fading ghost when the app
    /// declares `accessibility { exit_retention: true }`.
    pub fn presence_record_count(&self) -> usize {
        self.renderer.presence_record_count()
    }

    /// Invoke an accessibility action on one node, mirroring the native
    /// runtime's handling: focus moves keyboard focus, click activates
    /// buttons/checkboxes/selects/selection items at the node's center,
    /// increment/decrement step a slider, and SetValue replaces the text
    /// field's contents. Returns `false` when the node does not exist or
    /// the action does not apply to its kind.
    pub fn invoke_accessibility_action(
        &mut self,
        id: ViewId,
        action: AccessibilityAction,
    ) -> Result<bool, UiTestError> {
        self.renderer.set_accessibility_enabled(true);
        let draw_result = self.draw_current();
        let result = self.invoke_accessibility_action_inner(id, action);
        self.renderer.set_accessibility_enabled(false);
        let restore_result = self.draw_current();
        draw_result?;
        restore_result?;
        result
    }

    /// Sample the snapshot pixel at a logical-pixel position. Coordinates
    /// outside the viewport are clamped to the edge, matching how the
    /// renderer clips content.
    pub fn pixel_at(&mut self, x: f32, y: f32) -> Result<[u8; 4], UiTestError> {
        let snapshot = self.capture_snapshot()?;
        let scale = self.scale_factor;
        let px = ((x * scale).floor().max(0.0) as u32).min(snapshot.width().saturating_sub(1));
        let py = ((y * scale).floor().max(0.0) as u32).min(snapshot.height().saturating_sub(1));
        Ok(snapshot.get_pixel(px, py).0)
    }

    /// Sample every pixel in the logical rectangle `[x, y, width, height)`.
    /// Returns the shared color when all sampled pixels agree; otherwise an
    /// error naming the first disagreeing pixel. Sampling steps are aligned
    /// to physical pixels, so the rectangle is exact.
    pub fn uniform_rect(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> Result<[u8; 4], UiTestError> {
        let snapshot = self.capture_snapshot()?;
        let scale = self.scale_factor;
        let left = (x * scale).floor().max(0.0) as u32;
        let top = (y * scale).floor().max(0.0) as u32;
        let right = ((x + width) * scale).ceil().max(0.0) as u32;
        let bottom = ((y + height) * scale).ceil().max(0.0) as u32;
        let right = right.min(snapshot.width());
        let bottom = bottom.min(snapshot.height());
        let mut first = None;
        for py in top..bottom {
            for px in left..right {
                let pixel = snapshot.get_pixel(px, py).0;
                match first {
                    None => first = Some(pixel),
                    Some(expected) if pixel != expected => {
                        return Err(UiTestError::Assertion(format!(
                            "uniform_rect mismatch at ({px}, {py}): expected {expected:?}, found {pixel:?}"
                        )));
                    }
                    _ => {}
                }
            }
        }
        first.ok_or_else(|| UiTestError::Assertion("uniform_rect sampled no pixels".to_owned()))
    }

    /// Assert that two logical pixel positions differ by at least one
    /// channel. Useful for verifying that distinct elements painted at
    /// those positions are actually distinguishable.
    pub fn distinct_pixel(&mut self, a: (f32, f32), b: (f32, f32)) -> Result<(), UiTestError> {
        let pa = self.pixel_at(a.0, a.1)?;
        let pb = self.pixel_at(b.0, b.1)?;
        if pa == pb {
            return Err(UiTestError::Assertion(format!(
                "distinct_pixel expected different colors at {a:?} and {b:?}, both were {pa:?}"
            )));
        }
        Ok(())
    }

    pub(crate) fn invoke_accessibility_action_inner(
        &mut self,
        id: ViewId,
        action: AccessibilityAction,
    ) -> Result<bool, UiTestError> {
        let kind = self.tree.node(id).map(|node| node.kind.clone());
        let Some(kind) = kind else {
            return Ok(false);
        };
        match action {
            AccessibilityAction::Focus => Ok(self.renderer.focus_accessibility_node(id)),
            AccessibilityAction::Click => {
                let Some((x, y)) = self.renderer.accessibility_node_center(id) else {
                    return Ok(false);
                };
                match kind {
                    crate::view::ViewKind::Button { disabled: true, .. }
                    | crate::view::ViewKind::Checkbox { disabled: true, .. }
                    | crate::view::ViewKind::Switch { disabled: true, .. } => Ok(false),
                    crate::view::ViewKind::Button { .. }
                    | crate::view::ViewKind::Checkbox { .. }
                    | crate::view::ViewKind::Switch { .. }
                    | crate::view::ViewKind::AccessibleHitArea { .. } => {
                        self.click(x, y)?;
                        Ok(true)
                    }
                    crate::view::ViewKind::Select { .. } => {
                        let (changed, value) = self.renderer.activate_select_at(x, y);
                        if let Some((target, value)) = value {
                            self.renderer.invalidate_paint_cache();
                            self.actions.invoke_select_change(target, value.clone());
                            if let Some(action) = crate::event::action_invoked(
                                &self.tree,
                                target,
                                crate::event::ActionKind::SelectChange,
                                Some(crate::event::ActionValue::Text(value)),
                            ) {
                                self.app.on_event(&action);
                            }
                        }
                        if changed {
                            self.rebuild()?;
                        }
                        Ok(changed)
                    }
                    crate::view::ViewKind::SelectionItem { action_id, key, .. } => {
                        self.app.on_event(&crate::event::AmeEvent::ActionInvoked {
                            target: id,
                            action_id,
                            value: Some(crate::event::ActionValue::Text(key.clone())),
                        });
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            AccessibilityAction::Increment | AccessibilityAction::Decrement => {
                let crate::view::ViewKind::Slider {
                    value, min, max, ..
                } = kind
                else {
                    return Ok(false);
                };
                let direction = if action == AccessibilityAction::Increment {
                    1.0
                } else {
                    -1.0
                };
                if !value.is_finite() || !min.is_finite() || !max.is_finite() {
                    return Ok(false);
                }
                let (lo, hi) = (min.min(max), min.max(max));
                let step = ((hi - lo) / 100.0).max(f32::EPSILON);
                let next = (value + direction * step).clamp(lo, hi);
                self.notify_slider_change(id, next);
                self.actions.invoke_slider_release(id, next);
                self.rebuild()?;
                Ok(true)
            }
            AccessibilityAction::SetValue(text) => {
                // Only text inputs accept a text replacement; the native
                // runtime is equally unconditional, but a harness that
                // reports success must not dispatch a change for nodes that
                // cannot represent it.
                if !matches!(
                    kind,
                    crate::view::ViewKind::TextField { .. }
                        | crate::view::ViewKind::TextArea { .. }
                ) {
                    return Ok(false);
                }
                if !self.renderer.focus_accessibility_node(id) {
                    return Ok(false);
                }
                self.renderer.cancel_preedit();
                self.notify_text_change(id, text);
                self.rebuild()?;
                Ok(true)
            }
        }
    }
}
