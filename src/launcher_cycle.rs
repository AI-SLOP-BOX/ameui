//! REQ-521: pure resident quick-launcher cycle (standby -> show -> 120fps
//! filter -> Escape -> standby).
//!
//! A Raycast/Spotlight-style launcher is a tray-resident process: in standby it
//! holds no GPU resources, a focus-independent global chord restores an
//! equivalent scene, rapid query keys are filtered within a 120fps frame
//! budget, and Escape immediately releases everything again. This module is the
//! headless, side-effect-free model of that cycle. It composes three already
//! pinned pure slices rather than reimplementing them:
//!
//! * [`crate::resident_lifecycle`] owns the mock surface/texture/tree-cache
//!   handles. Standby really drops them (observed through `Arc`/`Weak`
//!   witnesses); show rebuilds an equivalent scene from the retained spec.
//! * [`crate::global_hotkey`] supplies the focus-independent show chord and the
//!   [`BudgetGuard`] for the few-MB build policy.
//! * [`crate::snapshot_policy`] supplies the `PerfRecord`/`PerfReport` carrier,
//!   so each filter keypress becomes a frame with an explicit 120fps budget.
//!
//! [`LauncherCycle`] ties them into one state machine whose full cycle is
//! pinned by `tests/measurement/req521_launcher_cycle.rs`.
//!
//! HONEST SCOPE / RESIDUAL: there is no winit window, wgpu surface, Vello
//! renderer, real keyboard capture or OS hotkey registration here. Frame times
//! and binary/RSS/startup numbers are caller-supplied measurements, not samples
//! taken by this module; the resource handles are `Arc<()>` stand-ins. A host
//! still has to drive real hotkey callbacks, query edits and Escape into this
//! API and feed real CI measurements into [`LauncherCycle::evaluate_budget`].
//! Nothing here performs I/O, spawns threads or reads a clock.

use std::sync::{Arc, Weak};

use crate::{
    Shortcut,
    global_hotkey::{
        BudgetGuard, BudgetLimits, BudgetMeasurements, BudgetReport, FocusState,
        GlobalHotkeyRegistry, HotkeyEvent,
    },
    resident_lifecycle::{LifecycleState, ResidentLifecycle, ResourceSnapshot, SceneSpec},
    snapshot_policy::{PerfRecord, PerfReport},
};

/// Frame budget for the filter at 120fps: 1000ms / 120 (~8.33ms).
pub const FRAME_BUDGET_MS: f64 = 1000.0 / 120.0;

/// Default show chord of the resident launcher (Raycast/Spotlight style).
pub const DEFAULT_SHOW_HOTKEY: &str = "Cmd+Shift+Space";

/// Parse [`DEFAULT_SHOW_HOTKEY`] into the chord used by [`LauncherCycle::new`].
pub fn default_show_hotkey() -> Shortcut {
    Shortcut::parse(DEFAULT_SHOW_HOTKEY).expect("DEFAULT_SHOW_HOTKEY is a valid chord")
}

/// Weak witness of a resource handle that lived at boot. Storing a `Weak`
/// keeps the pin honest: it does not extend the allocation's life, so
/// `upgrade() == None` proves the standby release was real.
pub type ResourceWitness = Weak<()>;

/// One searchable command in the launcher palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub keywords: Vec<String>,
}

impl Command {
    pub fn new<I, S>(id: impl Into<String>, title: impl Into<String>, keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self {
            id: id.into(),
            title: title.into(),
            keywords: keywords.into_iter().map(Into::into).collect(),
        }
    }

    /// Case-insensitive substring match over the title and all keywords. An
    /// empty (or whitespace-only) query matches every command, which is the
    /// initial result list of a freshly shown launcher.
    pub fn matches(&self, query: &str) -> bool {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }
        self.title.to_ascii_lowercase().contains(&needle)
            || self
                .keywords
                .iter()
                .any(|word| word.to_ascii_lowercase().contains(&needle))
    }
}

/// One keystroke delivered to the shown launcher's query field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueryKey {
    /// A printable character appended to the query (includes `' '`).
    Char(char),
    /// Remove the last character; an empty query stays empty.
    Backspace,
}

impl QueryKey {
    pub const fn character(value: char) -> Self {
        Self::Char(value)
    }

    pub const fn backspace() -> Self {
        Self::Backspace
    }
}

impl From<char> for QueryKey {
    fn from(value: char) -> Self {
        Self::Char(value)
    }
}

/// Observable result of one filter step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterFrame {
    /// Full query after applying the key, for the next frame to build on.
    pub query: String,
    /// Matching command ids in registration (palette) order.
    pub result_ids: Vec<String>,
    /// Candidates retained by this filter pass, carried into `PerfRecord`.
    pub hits: u64,
    /// Candidates rejected by this filter pass.
    pub misses: u64,
}

/// The two phases of the resident launcher. The process never exits; only the
/// window's resources come and go (see `LifecycleState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherPhase {
    /// Tray-resident, zero live GPU resources, waiting for the global chord.
    Standby,
    /// Window shown with an equivalent scene live and the filter accepting keys.
    Shown,
}

impl LauncherPhase {
    pub const fn is_standby(self) -> bool {
        matches!(self, Self::Standby)
    }

    pub const fn is_shown(self) -> bool {
        matches!(self, Self::Shown)
    }
}

/// The single action bound to the global show chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LauncherAction {
    Show,
}

/// What a matched hotkey did. Focus is not a delivery gate; it only decides
/// whether the host must raise the window (REQ-518).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activation {
    /// True when the chord arrived unfocused, so the host must activate.
    pub activate_window: bool,
    /// True only for a real standby -> shown resource restore.
    pub restored: bool,
}

/// Cumulative counters for host diagnostics and pins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LauncherStats {
    pub show_activations: usize,
    pub filter_keys: usize,
    pub filter_frames: usize,
    pub escape_returns: usize,
}

/// The full REQ-521 cycle model.
#[derive(Debug)]
pub struct LauncherCycle {
    phase: LauncherPhase,
    lifecycle: ResidentLifecycle,
    hotkeys: GlobalHotkeyRegistry<LauncherAction>,
    commands: Vec<Command>,
    candidates: Vec<usize>,
    query: String,
    filter: PerfReport,
    boot_witnesses: Vec<ResourceWitness>,
    stats: LauncherStats,
    budget: BudgetGuard,
}

impl LauncherCycle {
    /// Build a launcher with the default show chord. The lifecycle constructor
    /// starts active; `new` immediately releases those boot resources so the
    /// model begins in standby (as a tray resident would).
    pub fn new(scene: SceneSpec, commands: Vec<Command>) -> Self {
        let lifecycle = ResidentLifecycle::new(scene);
        // Weak copies of the boot handles: they do not keep the allocations
        // alive, so a later failed `upgrade()` proves the release was real.
        let boot_witnesses: Vec<ResourceWitness> = lifecycle
            .registry()
            .witnesses()
            .into_iter()
            .map(|handle| Arc::downgrade(&handle))
            .collect();

        let mut hotkeys = GlobalHotkeyRegistry::new();
        hotkeys.register(default_show_hotkey(), LauncherAction::Show);

        let mut cycle = Self {
            phase: LauncherPhase::Shown,
            lifecycle,
            hotkeys,
            commands,
            candidates: Vec::new(),
            query: String::new(),
            filter: PerfReport::new("req521-launcher-filter"),
            boot_witnesses,
            stats: LauncherStats::default(),
            budget: BudgetGuard::new(BudgetLimits::minimal()),
        };
        cycle.reset_query();
        cycle.enter_standby();
        cycle
    }

    /// Replace the global show chord. The previous binding is removed so the
    /// launcher always has exactly one registered activation chord.
    pub fn set_show_hotkey(&mut self, shortcut: Shortcut) -> bool {
        self.hotkeys = GlobalHotkeyRegistry::new();
        self.hotkeys.register(shortcut, LauncherAction::Show)
    }

    /// Deliver a focus-independent OS hotkey event. A matching chord restores
    /// the scene from standby; a second activation while shown is idempotent
    /// and must not disturb an in-progress filter query.
    pub fn on_hotkey(&mut self, event: &HotkeyEvent, focus: FocusState) -> Option<Activation> {
        let dispatch = self.hotkeys.dispatch(event, focus)?;
        if dispatch.action != LauncherAction::Show {
            return None;
        }
        let restored = self.show();
        if restored {
            self.stats.show_activations = self.stats.show_activations.saturating_add(1);
        }
        Some(Activation {
            activate_window: dispatch.activate_window,
            restored,
        })
    }

    /// Escape while shown: clear the query, drop every GPU resource and return
    /// to standby. Returns `false` (a no-op) when already in standby.
    pub fn on_escape(&mut self) -> bool {
        if !self.to_standby() {
            return false;
        }
        self.stats.escape_returns = self.stats.escape_returns.saturating_add(1);
        true
    }

    /// Explicit boot transition from the constructor's active state into tray
    /// standby. Prefer [`Self::on_escape`] for the user-facing hide path.
    pub fn enter_standby(&mut self) -> bool {
        self.to_standby()
    }

    fn to_standby(&mut self) -> bool {
        if self.phase.is_standby() {
            return false;
        }
        self.query.clear();
        self.candidates.clear();
        let released = self.lifecycle.close_window();
        self.phase = LauncherPhase::Standby;
        released
    }

    fn show(&mut self) -> bool {
        if self.phase.is_shown() {
            return false;
        }
        self.lifecycle.show();
        self.phase = LauncherPhase::Shown;
        self.reset_query();
        true
    }

    fn reset_query(&mut self) {
        self.query.clear();
        // An empty query matches every command, in palette order.
        self.candidates = (0..self.commands.len()).collect();
    }

    /// Apply one rapid query key and record its filter frame. `frame_ms` is a
    /// caller-supplied measurement (the module never reads a clock); the record
    /// carries the 120fps budget so a report can be checked for overruns.
    /// Returns `None` when a key arrives in standby (there is no window to
    /// filter), which is itself part of the cycle contract.
    pub fn press_key(&mut self, key: QueryKey, frame_ms: f64) -> Option<FilterFrame> {
        if !self.phase.is_shown() {
            return None;
        }
        match key {
            QueryKey::Char(value) => {
                self.query.push(value);
                let commands = &self.commands;
                let query = &self.query;
                self.candidates
                    .retain(|&index| commands[index].matches(query));
            }
            QueryKey::Backspace => {
                self.query.pop();
                // Widening the query can re-admit rejected commands, so rescan.
                let commands = &self.commands;
                let query = &self.query;
                self.candidates = (0..commands.len())
                    .filter(|&index| commands[index].matches(query))
                    .collect();
            }
        }

        let result_ids = self
            .candidates
            .iter()
            .map(|&index| self.commands[index].id.clone())
            .collect();
        let hits = self.candidates.len() as u64;
        let misses = (self.commands.len() - self.candidates.len()) as u64;
        self.filter
            .push(PerfRecord::new(frame_ms, hits, misses).with_budget(FRAME_BUDGET_MS));
        self.stats.filter_keys = self.stats.filter_keys.saturating_add(1);
        self.stats.filter_frames = self.stats.filter_frames.saturating_add(1);

        Some(FilterFrame {
            query: self.query.clone(),
            result_ids,
            hits,
            misses,
        })
    }

    pub fn phase(&self) -> LauncherPhase {
        self.phase
    }

    pub fn lifecycle_state(&self) -> LifecycleState {
        self.lifecycle.state()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn result_ids(&self) -> Vec<String> {
        self.candidates
            .iter()
            .map(|&index| self.commands[index].id.clone())
            .collect()
    }

    /// All filter frames recorded so far, with their 120fps budgets.
    pub fn filter_report(&self) -> &PerfReport {
        &self.filter
    }

    pub fn stats(&self) -> LauncherStats {
        self.stats
    }

    pub fn live_resource_count(&self) -> usize {
        self.lifecycle.live_count()
    }

    pub fn resource_snapshot(&self) -> ResourceSnapshot {
        self.lifecycle.snapshot()
    }

    /// Weak witnesses of the boot handles. In standby every one must fail to
    /// upgrade; after show they must still fail (no handle resurrection).
    pub fn boot_witnesses(&self) -> Vec<ResourceWitness> {
        self.boot_witnesses.clone()
    }

    /// Strong witnesses of the currently live handles. Each has `strong_count`
    /// 2 while shown and 1 once released, so a pin can observe real drops.
    pub fn shown_witnesses(&self) -> Vec<Arc<()>> {
        self.lifecycle.registry().witnesses()
    }

    pub fn budget_guard(&self) -> &BudgetGuard {
        &self.budget
    }

    /// Compare caller-supplied build measurements with the few-MB policy.
    pub fn evaluate_budget(&self, measured: BudgetMeasurements) -> BudgetReport {
        self.budget.evaluate(measured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cycle() -> LauncherCycle {
        LauncherCycle::new(
            SceneSpec::sample(),
            vec![Command::new("a", "Alpha", ["first"])],
        )
    }

    #[test]
    fn boots_into_standby_with_really_released_handles() {
        let launcher = cycle();
        assert_eq!(launcher.phase(), LauncherPhase::Standby);
        assert_eq!(launcher.lifecycle_state(), LifecycleState::Standby);
        assert_eq!(launcher.live_resource_count(), 0);
        assert_eq!(launcher.boot_witnesses().len(), 4);
        assert!(
            launcher
                .boot_witnesses()
                .iter()
                .all(|witness| witness.upgrade().is_none())
        );
        assert!(cycle().press_key(QueryKey::character('a'), 1.0).is_none());
    }

    #[test]
    fn command_matching_and_filter_frames_are_deterministic() {
        let mut launcher = cycle();
        assert!(
            launcher
                .on_hotkey(
                    &HotkeyEvent::new("Space", default_show_hotkey().modifiers),
                    FocusState::Focused
                )
                .unwrap()
                .restored
        );
        assert_eq!(launcher.result_ids(), vec!["a".to_owned()]);

        let frame = launcher.press_key(QueryKey::character('z'), 5.0).unwrap();
        assert!(frame.result_ids.is_empty());
        assert_eq!(frame.hits, 0);
        assert_eq!(frame.misses, 1);
        assert_eq!(
            launcher.filter_report().records[0].frame_budget_ms,
            Some(FRAME_BUDGET_MS)
        );

        let frame = launcher.press_key(QueryKey::backspace(), 5.0).unwrap();
        assert_eq!(frame.query, "");
        assert_eq!(frame.result_ids, vec!["a".to_owned()]);
        assert!(launcher.on_escape());
        assert_eq!(launcher.phase(), LauncherPhase::Standby);
    }
}
