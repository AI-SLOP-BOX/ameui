//! Multi-window tear-off tabs and dock-zone topology (`#![forbid(unsafe_code)]`).
//!
//! Manages dragging tabs between existing windows, splitting/docking into
//! edge zones (`Left`/`Right`/`Top`/`Bottom`), detaching into new floating
//! windows, and rolling back cleanly on cancel.

#![forbid(unsafe_code)]

use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockZone {
    Center,
    Left,
    Right,
    Top,
    Bottom,
    NewFloatingWindow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabDescriptor {
    pub id: TabId,
    pub title: String,
    pub route: String,
    pub closable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WindowFrame {
    pub id: WindowId,
    pub bounds: [f32; 4],
    pub tabs: Vec<TabDescriptor>,
    pub active_tab: Option<TabId>,
}

impl WindowFrame {
    pub fn tab_bar_rect(&self) -> [f32; 4] {
        [self.bounds[0], self.bounds[1], self.bounds[2], 36.0]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct TearOffPreview {
    pub target_window: Option<WindowId>,
    pub dock_zone: DockZone,
    pub ghost_bounds: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct TearOffSession {
    pub source_window: WindowId,
    pub tab: TabDescriptor,
    pub pointer_screen: [f32; 2],
    pub preview: TearOffPreview,
}

/// Multi-window tab topology supporting tear-off, merge, and edge docking.
#[derive(Debug, Default)]
pub struct WindowTopology {
    next_window_id: u64,
    windows: HashMap<WindowId, WindowFrame>,
    z_order: Vec<WindowId>,
    active_tear_off: Option<TearOffSession>,
}

impl WindowTopology {
    pub fn new() -> Self {
        Self {
            next_window_id: 1,
            windows: HashMap::new(),
            z_order: Vec::new(),
            active_tear_off: None,
        }
    }

    pub fn create_window(&mut self, bounds: [f32; 4], tabs: Vec<TabDescriptor>) -> WindowId {
        let id = WindowId(self.next_window_id);
        self.next_window_id += 1;
        let active_tab = tabs.first().map(|t| t.id);
        self.windows.insert(
            id,
            WindowFrame {
                id,
                bounds,
                tabs,
                active_tab,
            },
        );
        self.z_order.push(id);
        id
    }

    pub fn window(&self, id: WindowId) -> Option<&WindowFrame> {
        self.windows.get(&id)
    }

    pub fn window_count(&self) -> usize {
        self.windows.len()
    }

    pub fn active_tear_off(&self) -> Option<&TearOffSession> {
        self.active_tear_off.as_ref()
    }

    pub fn begin_tear_off(
        &mut self,
        source_window: WindowId,
        tab_id: TabId,
        pointer_screen: [f32; 2],
    ) -> Result<(), &'static str> {
        if self.active_tear_off.is_some() {
            return Err("tear-off session already active");
        }
        let win = self
            .windows
            .get(&source_window)
            .ok_or("unknown source window")?;
        let tab = win
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .cloned()
            .ok_or("tab not found in source window")?;
        self.active_tear_off = Some(TearOffSession {
            source_window,
            tab,
            pointer_screen,
            preview: TearOffPreview {
                target_window: None,
                dock_zone: DockZone::NewFloatingWindow,
                ghost_bounds: [pointer_screen[0], pointer_screen[1], 640.0, 420.0],
            },
        });
        let _ = self.update_tear_off(pointer_screen);
        Ok(())
    }

    pub fn update_tear_off(&mut self, pointer_screen: [f32; 2]) -> Option<TearOffPreview> {
        let session = self.active_tear_off.as_mut()?;
        session.pointer_screen = pointer_screen;
        let [px, py] = pointer_screen;

        let mut hit: Option<(WindowId, DockZone, [f32; 4])> = None;
        for &wid in self.z_order.iter().rev() {
            let Some(win) = self.windows.get(&wid) else {
                continue;
            };
            let [wx, wy, ww, wh] = win.bounds;
            if px >= wx && py >= wy && px < wx + ww && py < wy + wh {
                let edge_x = (ww * 0.2).max(24.0);
                let edge_y = (wh * 0.2).max(24.0);
                let (zone, ghost) = if py <= wy + 36.0 {
                    (DockZone::Center, [wx, wy, ww, 36.0])
                } else if px < wx + edge_x {
                    (DockZone::Left, [wx, wy, ww * 0.5, wh])
                } else if px >= wx + ww - edge_x {
                    (DockZone::Right, [wx + ww * 0.5, wy, ww * 0.5, wh])
                } else if py < wy + edge_y {
                    (DockZone::Top, [wx, wy, ww, wh * 0.5])
                } else if py >= wy + wh - edge_y {
                    (DockZone::Bottom, [wx, wy + wh * 0.5, ww, wh * 0.5])
                } else {
                    (DockZone::Center, win.bounds)
                };
                hit = Some((wid, zone, ghost));
                break;
            }
        }

        session.preview = match hit {
            Some((wid, zone, ghost_bounds)) => TearOffPreview {
                target_window: Some(wid),
                dock_zone: zone,
                ghost_bounds,
            },
            None => TearOffPreview {
                target_window: None,
                dock_zone: DockZone::NewFloatingWindow,
                ghost_bounds: [px, py, 640.0, 420.0],
            },
        };
        Some(session.preview.clone())
    }

    pub fn cancel_tear_off(&mut self) -> bool {
        self.active_tear_off.take().is_some()
    }

    /// Commits the active tear-off, returning the destination `WindowId`.
    pub fn commit_tear_off(&mut self) -> Result<WindowId, &'static str> {
        let session = self
            .active_tear_off
            .take()
            .ok_or("no active tear-off session")?;

        // No-op if dropped back onto its own window's Center zone.
        if session.preview.target_window == Some(session.source_window)
            && session.preview.dock_zone == DockZone::Center
        {
            return Ok(session.source_window);
        }

        // Remove tab from source window (and close source window if it becomes empty).
        if let Some(src) = self.windows.get_mut(&session.source_window) {
            src.tabs.retain(|t| t.id != session.tab.id);
            if src.active_tab == Some(session.tab.id) {
                src.active_tab = src.tabs.first().map(|t| t.id);
            }
        }
        let src_empty = self
            .windows
            .get(&session.source_window)
            .is_some_and(|w| w.tabs.is_empty());
        if src_empty {
            self.windows.remove(&session.source_window);
            self.z_order.retain(|&id| id != session.source_window);
        }

        match (session.preview.target_window, session.preview.dock_zone) {
            (Some(target_id), DockZone::Center) => {
                if let Some(target) = self.windows.get_mut(&target_id) {
                    target.active_tab = Some(session.tab.id);
                    target.tabs.push(session.tab);
                    Ok(target_id)
                } else {
                    Ok(self.create_window(session.preview.ghost_bounds, vec![session.tab]))
                }
            }
            (
                Some(target_id),
                zone @ (DockZone::Left | DockZone::Right | DockZone::Top | DockZone::Bottom),
            ) => {
                if let Some(target) = self.windows.get_mut(&target_id) {
                    let [tx, ty, tw, th] = target.bounds;
                    target.bounds = match zone {
                        DockZone::Left => [tx + tw * 0.5, ty, tw * 0.5, th],
                        DockZone::Right => [tx, ty, tw * 0.5, th],
                        DockZone::Top => [tx, ty + th * 0.5, tw, th * 0.5],
                        DockZone::Bottom => [tx, ty, tw, th * 0.5],
                        _ => target.bounds,
                    };
                }
                Ok(self.create_window(session.preview.ghost_bounds, vec![session.tab]))
            }
            _ => Ok(self.create_window(session.preview.ghost_bounds, vec![session.tab])),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tear_off_detaches_to_new_window_and_merges_back() {
        let mut topo = WindowTopology::new();
        let w1 = topo.create_window(
            [0.0, 0.0, 800.0, 600.0],
            vec![
                TabDescriptor {
                    id: TabId(1),
                    title: "Main".into(),
                    route: "/".into(),
                    closable: false,
                },
                TabDescriptor {
                    id: TabId(2),
                    title: "Inspector".into(),
                    route: "/inspect".into(),
                    closable: true,
                },
            ],
        );

        topo.begin_tear_off(w1, TabId(2), [100.0, 10.0]).unwrap();
        let preview = topo.update_tear_off([950.0, 200.0]).unwrap();
        assert_eq!(preview.dock_zone, DockZone::NewFloatingWindow);

        let w2 = topo.commit_tear_off().unwrap();
        assert_ne!(w1, w2);
        assert_eq!(topo.window_count(), 2);
        assert_eq!(topo.window(w1).unwrap().tabs.len(), 1);
        assert_eq!(topo.window(w2).unwrap().tabs.len(), 1);

        // Merge w2's only tab back into w1's tab bar; w2 closes automatically.
        topo.begin_tear_off(w2, TabId(2), [960.0, 210.0]).unwrap();
        let merge_preview = topo.update_tear_off([120.0, 12.0]).unwrap();
        assert_eq!(merge_preview.target_window, Some(w1));
        assert_eq!(merge_preview.dock_zone, DockZone::Center);
        let dest = topo.commit_tear_off().unwrap();
        assert_eq!(dest, w1);
        assert_eq!(topo.window_count(), 1);
        assert_eq!(topo.window(w1).unwrap().tabs.len(), 2);
    }
}
