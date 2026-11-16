use super::*;

#[derive(Default)]
pub(crate) struct ButtonHitIndex {
    pub(crate) cells: HashMap<(i32, i32), Vec<usize>>,
    pub(crate) oversized: Vec<usize>,
    pub(crate) by_identity: HashMap<crate::view::NodePath, usize>,
    pub(crate) by_id: HashMap<ViewId, usize>,
    pub(crate) indexed_len: Option<usize>,
}

/// Reusable uniform-grid index for non-button pointer targets. Bounds are
/// rebuilt only when the target count changes or the active frame invalidates
/// the index, so pointer moves do not allocate a temporary rectangle array.
#[derive(Default)]
pub(crate) struct RectHitIndex {
    cells: HashMap<(i32, i32), Vec<usize>>,
    oversized: Vec<usize>,
    indexed_len: Option<usize>,
}

/// Maps stable interaction identities back to current-frame metadata. Text
/// input, captured drags, and focus lookups can all hit this on event hot paths.
#[derive(Default)]
pub(crate) struct IdentityIndex {
    indices: HashMap<crate::view::NodePath, usize>,
    last_indices: HashMap<crate::view::NodePath, usize>,
    indexed_len: Option<usize>,
}

impl IdentityIndex {
    pub(crate) fn invalidate(&mut self) {
        self.indices.clear();
        self.last_indices.clear();
        self.indexed_len = None;
    }

    pub(crate) fn index_of(
        &mut self,
        len: usize,
        mut identity_at: impl FnMut(usize) -> crate::view::NodePath,
        identity: &crate::view::NodePath,
    ) -> Option<usize> {
        if self.indexed_len != Some(len) {
            self.indices.clear();
            self.last_indices.clear();
            for index in 0..len {
                // Keep the same first-match rule as the former linear scans.
                let identity = identity_at(index);
                self.indices.entry(identity.clone()).or_insert(index);
                self.last_indices.insert(identity, index);
            }
            self.indexed_len = Some(len);
        }
        self.indices.get(identity).copied()
    }

    pub(crate) fn last_index_of(
        &mut self,
        len: usize,
        identity_at: impl FnMut(usize) -> crate::view::NodePath,
        identity: &crate::view::NodePath,
    ) -> Option<usize> {
        self.index_of(len, identity_at, identity)?;
        self.last_indices.get(identity).copied()
    }
}

impl RectHitIndex {
    pub(crate) fn invalidate(&mut self) {
        self.indexed_len = None;
        self.cells.clear();
        self.oversized.clear();
    }

    pub(crate) fn candidates(
        &mut self,
        len: usize,
        mut rect_at: impl FnMut(usize) -> [f32; 4],
        x: f64,
        y: f64,
    ) -> Vec<usize> {
        if self.indexed_len != Some(len) {
            self.cells.clear();
            self.oversized.clear();
            for index in 0..len {
                let [left, top, width, height] = rect_at(index);
                let right = left + width;
                let bottom = top + height;
                if ![left, top, right, bottom].into_iter().all(f32::is_finite)
                    || width <= 0.0
                    || height <= 0.0
                {
                    continue;
                }
                let min_x = (left / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let min_y = (top / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let max_x = (right / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let max_y = (bottom / ButtonHitIndex::CELL_SIZE).floor() as i32;
                let columns = i64::from(max_x) - i64::from(min_x) + 1;
                let rows = i64::from(max_y) - i64::from(min_y) + 1;
                if columns <= 0
                    || rows <= 0
                    || columns.saturating_mul(rows) > ButtonHitIndex::MAX_CELLS_PER_BUTTON
                {
                    self.oversized.push(index);
                    continue;
                }
                for cell_y in min_y..=max_y {
                    for cell_x in min_x..=max_x {
                        self.cells.entry((cell_x, cell_y)).or_default().push(index);
                    }
                }
            }
            self.indexed_len = Some(len);
        }
        if !x.is_finite() || !y.is_finite() {
            return Vec::new();
        }
        let cell = (
            (x / f64::from(ButtonHitIndex::CELL_SIZE)).floor() as i32,
            (y / f64::from(ButtonHitIndex::CELL_SIZE)).floor() as i32,
        );
        let mut candidates = self.cells.get(&cell).cloned().unwrap_or_default();
        candidates.extend(self.oversized.iter().copied());
        candidates.sort_unstable();
        candidates.dedup();
        candidates
    }
}

impl ButtonHitIndex {
    pub(crate) const CELL_SIZE: f32 = 128.0;
    pub(crate) const MAX_CELLS_PER_BUTTON: i64 = 64;

    pub(crate) fn invalidate(&mut self) {
        self.indexed_len = None;
        self.cells.clear();
        self.oversized.clear();
        self.by_identity.clear();
        self.by_id.clear();
    }

    pub(crate) fn ensure(&mut self, bounds: &[ButtonBounds]) {
        if self.indexed_len == Some(bounds.len()) {
            return;
        }
        self.cells.clear();
        self.oversized.clear();
        self.by_identity.clear();
        self.by_id.clear();
        for (index, button) in bounds.iter().enumerate() {
            self.by_identity.insert(button.identity.clone(), index);
            // Match the previous `iter().find()` behavior if malformed input
            // ever supplies duplicate IDs: the first registered button wins.
            self.by_id.entry(button.id).or_insert(index);
            let right = button.x + button.width;
            let bottom = button.y + button.height;
            if ![button.x, button.y, right, bottom]
                .into_iter()
                .all(f32::is_finite)
                || button.width <= 0.0
                || button.height <= 0.0
            {
                continue;
            }
            let min_x = (button.x / Self::CELL_SIZE).floor() as i32;
            let min_y = (button.y / Self::CELL_SIZE).floor() as i32;
            let max_x = (right / Self::CELL_SIZE).floor() as i32;
            let max_y = (bottom / Self::CELL_SIZE).floor() as i32;
            let columns = i64::from(max_x) - i64::from(min_x) + 1;
            let rows = i64::from(max_y) - i64::from(min_y) + 1;
            if columns <= 0
                || rows <= 0
                || columns.saturating_mul(rows) > Self::MAX_CELLS_PER_BUTTON
            {
                // Giant controls are rare; keep them in a short fallback list
                // instead of expanding them into thousands of grid entries.
                self.oversized.push(index);
                continue;
            }
            for cell_y in min_y..=max_y {
                for cell_x in min_x..=max_x {
                    self.cells.entry((cell_x, cell_y)).or_default().push(index);
                }
            }
        }
        self.indexed_len = Some(bounds.len());
    }

    pub(crate) fn candidates(&mut self, bounds: &[ButtonBounds], x: f64, y: f64) -> Vec<usize> {
        self.ensure(bounds);
        if !x.is_finite() || !y.is_finite() {
            return Vec::new();
        }
        // Buttons recorded under a paint-time transform occupy different
        // cells than their laid-out (local) rects; the grid prunes on local
        // geometry alone and would drop the transformed hit, so scan instead.
        if bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            return (0..bounds.len()).collect();
        }
        let cell = (
            (x / f64::from(Self::CELL_SIZE)).floor() as i32,
            (y / f64::from(Self::CELL_SIZE)).floor() as i32,
        );
        let mut candidates = self.cells.get(&cell).cloned().unwrap_or_default();
        candidates.extend(self.oversized.iter().copied());
        candidates.sort_unstable();
        candidates.dedup();
        candidates
    }

    pub(crate) fn index_of(
        &mut self,
        bounds: &[ButtonBounds],
        identity: &crate::view::NodePath,
    ) -> Option<usize> {
        self.ensure(bounds);
        self.by_identity.get(identity).copied()
    }

    pub(crate) fn index_for_id(&mut self, bounds: &[ButtonBounds], id: ViewId) -> Option<usize> {
        self.ensure(bounds);
        self.by_id.get(&id).copied()
    }
}
