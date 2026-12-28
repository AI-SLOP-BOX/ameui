//! REQ-518: pure OS-global-hotkey registration + size/cold-start budget guard.
//!
//! Two independent, side-effect-free slices live here:
//!
//! 1. [`GlobalHotkeyRegistry`] models an OS-level global-shortcut registration
//!    table. A registered chord is matched against an incoming [`HotkeyEvent`]
//!    (key + modifier mask) and yields its bound action. The event arrives from
//!    the OS hotkey sink rather than the focused window's key dispatcher, so
//!    delivery does **not** depend on window focus: a hidden or inactive app
//!    still receives it. [`FocusState`] is carried on the call only so the
//!    returned [`HotkeyDispatch`] can flag that an unfocused activation must
//!    also restore the window (the REQ-517 -> 518 -> 521 resident cycle).
//!
//! 2. [`BudgetGuard`] compares measured `minimal`-build values (binary size,
//!    idle memory, cold-start time) against configured limits and reports which
//!    metrics, if any, are over budget. It performs no measurement itself — CI
//!    supplies the numbers — which keeps the pass/fail rule directly pin-able.
//!
//! HONEST SCOPE / RESIDUAL: this is the pure policy + matching slice only. There
//! is no real OS hotkey registration here (no `RegisterHotKey`, `EventTap` or
//! `XGrabKey` ffi), no key-capture daemon, no actual binary/RSS/startup sampling
//! and no CI job. A host must feed real OS hotkey callbacks into
//! [`GlobalHotkeyRegistry::dispatch`] and real measurements into
//! [`BudgetGuard::evaluate`]; until then only the tests below exercise these
//! paths. Nothing in this module performs I/O, spawns threads or reads a clock.

use crate::{KeyModifiers, Shortcut};

// ---------------------------------------------------------------------------
// Global hotkey matcher (modifiers + key, focus-independent dispatch)
// ---------------------------------------------------------------------------

/// Whether the application window currently owns keyboard focus.
///
/// This is host-supplied context, not a gate: global hotkeys fire regardless
/// (that is what makes them *global*). It only decides whether the activation
/// also needs to bring the window forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusState {
    Focused,
    Unfocused,
}

/// One hotkey event delivered by the OS hotkey sink: a physical key plus the
/// modifier mask that was held. `key` is case-insensitive when matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyEvent {
    pub key: String,
    pub modifiers: KeyModifiers,
}

impl HotkeyEvent {
    pub fn new(key: impl Into<String>, modifiers: KeyModifiers) -> Self {
        Self {
            key: key.into(),
            modifiers,
        }
    }
}

/// The result of a successful global dispatch: the bound action plus a flag
/// telling the host to restore/activate the window when it was unfocused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyDispatch<A> {
    pub action: A,
    pub activate_window: bool,
}

/// A table of OS-global shortcut registrations.
///
/// Rules are kept in registration order and the first match wins, so behaviour
/// is deterministic even if two chords overlap. Duplicate chords are rejected
/// on registration (the first binding owns the chord).
#[derive(Debug, Clone)]
pub struct GlobalHotkeyRegistry<A> {
    bindings: Vec<(Shortcut, A)>,
}

impl<A> Default for GlobalHotkeyRegistry<A> {
    fn default() -> Self {
        Self {
            bindings: Vec::new(),
        }
    }
}

impl<A> GlobalHotkeyRegistry<A> {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// True when `shortcut` currently owns a registration.
    pub fn is_registered(&self, shortcut: &Shortcut) -> bool {
        self.bindings
            .iter()
            .any(|(s, _)| s.matches(&shortcut.key, shortcut.modifiers))
    }
}

impl<A: Clone> GlobalHotkeyRegistry<A> {
    /// Registers `shortcut` -> `action`. Returns `false` and keeps the existing
    /// binding when the chord is already registered (first registration wins).
    pub fn register(&mut self, shortcut: Shortcut, action: A) -> bool {
        if self.is_registered(&shortcut) {
            return false;
        }
        self.bindings.push((shortcut, action));
        true
    }

    /// Removes a registration. Returns `true` when a binding was removed.
    pub fn unregister(&mut self, shortcut: &Shortcut) -> bool {
        let before = self.bindings.len();
        self.bindings
            .retain(|(s, _)| !s.matches(&shortcut.key, shortcut.modifiers));
        self.bindings.len() != before
    }

    /// Pure chord match: the action bound to `event`, ignoring focus. Both the
    /// modifier mask and the key must match exactly.
    pub fn matching_action(&self, event: &HotkeyEvent) -> Option<&A> {
        self.bindings
            .iter()
            .find(|(shortcut, _)| shortcut.matches(&event.key, event.modifiers))
            .map(|(_, action)| action)
    }

    /// Deliver an OS hotkey event. Focus is deliberately not a delivery gate:
    /// an unfocused/hidden app still runs the bound action, with
    /// `activate_window = true` so the host can restore its window.
    pub fn dispatch(&self, event: &HotkeyEvent, focus: FocusState) -> Option<HotkeyDispatch<A>> {
        self.matching_action(event)
            .cloned()
            .map(|action| HotkeyDispatch {
                action,
                activate_window: focus == FocusState::Unfocused,
            })
    }
}

// ---------------------------------------------------------------------------
// Budget guard (measured values vs limits -> pass/fail)
// ---------------------------------------------------------------------------

/// Upper bounds for the `minimal` build. Policy numbers only, never measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetLimits {
    pub max_binary_bytes: u64,
    pub max_idle_memory_bytes: u64,
    pub max_cold_start_ms: u64,
}

impl BudgetLimits {
    /// `minimal`-profile defaults: a few-MB binary, a few-MB resident set and a
    /// sub-200 ms cold start. A measurement equal to a limit still passes.
    pub const fn minimal() -> Self {
        Self {
            max_binary_bytes: 8 * 1024 * 1024,
            max_idle_memory_bytes: 12 * 1024 * 1024,
            max_cold_start_ms: 150,
        }
    }
}

/// Values supplied by the CI measurement step (the guard does not sample them).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetMeasurements {
    pub binary_bytes: u64,
    pub idle_memory_bytes: u64,
    pub cold_start_ms: u64,
}

/// Which budget a violation refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BudgetMetric {
    BinarySize,
    IdleMemory,
    ColdStart,
}

impl BudgetMetric {
    pub const fn label(self) -> &'static str {
        match self {
            Self::BinarySize => "binary_size",
            Self::IdleMemory => "idle_memory",
            Self::ColdStart => "cold_start",
        }
    }
}

/// One over-budget metric with the exact compared values, for CI diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetViolation {
    pub metric: BudgetMetric,
    pub measured: u64,
    pub limit: u64,
}

/// Outcome of a guard evaluation. Empty violations == within budget.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetReport {
    violations: Vec<BudgetViolation>,
}

impl BudgetReport {
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }

    pub fn violations(&self) -> &[BudgetViolation] {
        &self.violations
    }
}

/// Compares measurements against limits. Pure: same inputs, same report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetGuard {
    limits: BudgetLimits,
}

impl BudgetGuard {
    pub const fn new(limits: BudgetLimits) -> Self {
        Self { limits }
    }

    pub const fn limits(&self) -> BudgetLimits {
        self.limits
    }

    /// Evaluate every metric independently and collect all violations. Each
    /// violation carries the measured value and the limit it exceeded.
    pub fn evaluate(&self, measured: BudgetMeasurements) -> BudgetReport {
        let mut violations = Vec::new();

        if !within_limit(measured.binary_bytes, self.limits.max_binary_bytes) {
            violations.push(BudgetViolation {
                metric: BudgetMetric::BinarySize,
                measured: measured.binary_bytes,
                limit: self.limits.max_binary_bytes,
            });
        }
        if !within_limit(
            measured.idle_memory_bytes,
            self.limits.max_idle_memory_bytes,
        ) {
            violations.push(BudgetViolation {
                metric: BudgetMetric::IdleMemory,
                measured: measured.idle_memory_bytes,
                limit: self.limits.max_idle_memory_bytes,
            });
        }
        if !within_limit(measured.cold_start_ms, self.limits.max_cold_start_ms) {
            violations.push(BudgetViolation {
                metric: BudgetMetric::ColdStart,
                measured: measured.cold_start_ms,
                limit: self.limits.max_cold_start_ms,
            });
        }

        BudgetReport { violations }
    }
}

/// The single comparison used by every budget: `measured <= limit` passes, so
/// a value exactly at the limit is acceptable.
pub const fn within_limit(measured: u64, limit: u64) -> bool {
    measured <= limit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd_shift_space() -> Shortcut {
        Shortcut::parse("Cmd+Shift+Space").expect("valid hotkey pattern")
    }

    fn hotkey_event() -> HotkeyEvent {
        HotkeyEvent::new(
            "Space",
            KeyModifiers {
                super_key: true,
                shift: true,
                ..KeyModifiers::default()
            },
        )
    }

    /// PIN (REQ-518): a configured `Cmd+Shift+Space` fires its bound action
    /// while the app is unfocused/hidden. A dispatch path that required window
    /// focus (the obvious wrong implementation) fails this test. The activation
    /// must also request window restore from the inactive state.
    #[test]
    fn configured_hotkey_fires_bound_action_while_unfocused() {
        let mut registry = GlobalHotkeyRegistry::new();
        assert!(registry.register(cmd_shift_space(), "show_launcher"));

        let dispatch = registry
            .dispatch(&hotkey_event(), FocusState::Unfocused)
            .expect("global hotkey must fire while the app is unfocused");
        assert_eq!(dispatch.action, "show_launcher");
        assert!(
            dispatch.activate_window,
            "unfocused activation must restore/activate the window"
        );
    }

    /// PIN (REQ-518): both halves of the chord matter. Dropping the modifier
    /// check or the key check in the matcher makes one of these assertions fail.
    #[test]
    fn hotkey_requires_exact_modifiers_and_key() {
        let mut registry = GlobalHotkeyRegistry::new();
        registry.register(cmd_shift_space(), "show_launcher");

        // Correct key, wrong modifiers: no fire.
        assert_eq!(
            registry.dispatch(
                &HotkeyEvent::new("Space", KeyModifiers::default()),
                FocusState::Unfocused
            ),
            None,
            "modifier mask must match"
        );
        // Correct modifiers, wrong key: no fire.
        assert_eq!(
            registry.dispatch(
                &HotkeyEvent::new(
                    "Enter",
                    KeyModifiers {
                        super_key: true,
                        shift: true,
                        ..KeyModifiers::default()
                    }
                ),
                FocusState::Unfocused
            ),
            None,
            "key must match"
        );
    }

    /// PIN (REQ-518): global delivery is focus-independent; focus only changes
    /// whether the host is asked to activate the window.
    #[test]
    fn focused_dispatch_fires_without_activation_request() {
        let mut registry = GlobalHotkeyRegistry::new();
        registry.register(cmd_shift_space(), "show_launcher");

        let dispatch = registry
            .dispatch(&hotkey_event(), FocusState::Focused)
            .expect("global hotkey also fires when focused");
        assert_eq!(dispatch.action, "show_launcher");
        assert!(!dispatch.activate_window, "focused window needs no restore");
    }

    /// PIN (REQ-518): duplicate chords keep the first action deterministically
    /// and unregister actually removes the binding from the OS table.
    #[test]
    fn duplicate_registration_first_wins_and_unregister_removes() {
        let mut registry = GlobalHotkeyRegistry::new();
        assert!(registry.register(cmd_shift_space(), "first"));
        assert!(!registry.register(cmd_shift_space(), "second"));
        assert_eq!(registry.len(), 1);
        assert_eq!(
            registry
                .dispatch(&hotkey_event(), FocusState::Unfocused)
                .map(|d| d.action),
            Some("first")
        );

        assert!(registry.unregister(&cmd_shift_space()));
        assert!(registry.is_empty());
        assert_eq!(
            registry.dispatch(&hotkey_event(), FocusState::Unfocused),
            None,
            "unregistered hotkey must stop firing"
        );
    }

    /// PIN (REQ-518): measurements at or below every limit pass; the boundary
    /// value (exactly at the limit) is allowed by `within_limit`.
    #[test]
    fn budget_guard_passes_measurements_at_or_below_limits() {
        assert!(within_limit(100, 100), "equal to limit passes");
        assert!(!within_limit(101, 100));

        let limits = BudgetLimits::minimal();
        let guard = BudgetGuard::new(limits);
        let at_limit = BudgetMeasurements {
            binary_bytes: limits.max_binary_bytes,
            idle_memory_bytes: limits.max_idle_memory_bytes,
            cold_start_ms: limits.max_cold_start_ms,
        };
        let report = guard.evaluate(at_limit);
        assert!(
            report.passed(),
            "values exactly at the limits are within budget"
        );
        assert!(report.violations().is_empty());
    }

    /// PIN (REQ-518): each measurement is compared against its own limit and a
    /// violation records the measured value and that limit. Checking only one
    /// metric (or comparing against a constant) fails these cases.
    #[test]
    fn budget_guard_flags_each_over_budget_metric_with_values() {
        let limits = BudgetLimits::minimal();
        let guard = BudgetGuard::new(limits);
        let within = BudgetMeasurements {
            binary_bytes: limits.max_binary_bytes / 2,
            idle_memory_bytes: limits.max_idle_memory_bytes / 2,
            cold_start_ms: limits.max_cold_start_ms / 2,
        };
        assert!(guard.evaluate(within).passed());

        // Binary size alone over budget.
        let case = BudgetMeasurements {
            binary_bytes: limits.max_binary_bytes + 1,
            ..within
        };
        let report = guard.evaluate(case);
        assert!(!report.passed());
        assert_eq!(
            report.violations(),
            &[BudgetViolation {
                metric: BudgetMetric::BinarySize,
                measured: limits.max_binary_bytes + 1,
                limit: limits.max_binary_bytes,
            }]
        );
        assert_eq!(BudgetMetric::BinarySize.label(), "binary_size");

        // Idle memory alone over budget.
        let case = BudgetMeasurements {
            idle_memory_bytes: limits.max_idle_memory_bytes + 5,
            ..within
        };
        assert_eq!(
            guard.evaluate(case).violations(),
            &[BudgetViolation {
                metric: BudgetMetric::IdleMemory,
                measured: limits.max_idle_memory_bytes + 5,
                limit: limits.max_idle_memory_bytes,
            }]
        );

        // Cold start alone over budget.
        let case = BudgetMeasurements {
            cold_start_ms: limits.max_cold_start_ms + 40,
            ..within
        };
        assert_eq!(
            guard.evaluate(case).violations(),
            &[BudgetViolation {
                metric: BudgetMetric::ColdStart,
                measured: limits.max_cold_start_ms + 40,
                limit: limits.max_cold_start_ms,
            }]
        );
    }

    /// PIN (REQ-518): all three metrics over budget yields three violations in
    /// a stable order, and the guard's configured limits are readable for logs.
    #[test]
    fn budget_guard_reports_every_violation_in_order() {
        let limits = BudgetLimits::minimal();
        let guard = BudgetGuard::new(limits);
        assert_eq!(guard.limits(), limits);

        let report = guard.evaluate(BudgetMeasurements {
            binary_bytes: limits.max_binary_bytes + 1,
            idle_memory_bytes: limits.max_idle_memory_bytes + 1,
            cold_start_ms: limits.max_cold_start_ms + 1,
        });
        assert_eq!(
            report
                .violations()
                .iter()
                .map(|v| v.metric)
                .collect::<Vec<_>>(),
            vec![
                BudgetMetric::BinarySize,
                BudgetMetric::IdleMemory,
                BudgetMetric::ColdStart,
            ]
        );
    }
}
