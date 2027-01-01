//! REQ-555 — host bridge from the pure input/undo/motion models to `AmeRuntime`.
//!
//! The REQ-550 [`DragUndoManager`], REQ-538 [`UnifiedMotion`] and REQ-461
//! [`KeySequenceMatcher`] are deliberately pure: they know about samples,
//! strokes, scopes and elapsed time, but not about runtime bindings or action
//! dispatch. This module is the thin, deterministic adapter a host calls to
//! connect them to a live [`AmeRuntime`]:
//!
//! * [`InputBridge::pointer_sequence`] folds a batch of pointer samples into
//!   one drag and writes the latest value to a runtime binding;
//! * [`InputBridge::commit_drag`] turns that whole batch into **one** undo entry
//!   and dispatches **one** bound action — never one action per sample;
//! * [`InputBridge::key_sequence`] feeds a stroke into a scope/time-filtered
//!   matcher and, on completion, writes the action id to a log binding and
//!   dispatches the bound action once;
//! * [`InputBridge::motion_tick`] samples a unified motion and writes the value
//!   into a runtime binding.
//!
//! Every method returns a [`RuntimeEffect`]: the binding writes and action ids
//! it actually applied, plus any rejected (misconfigured / out-of-order)
//! input. There is no clock, OS event, widget or paint dependency here — the
//! host supplies explicit `Instant` / millisecond timestamps, which keeps the
//! connection headless-testable. `AmeRuntime` internals are untouched: the
//! bridge only calls the existing public `set_binding` / `invoke_action` API.
//!
//! HONEST SCOPE / RESIDUAL: this is a host-side Rust adapter, not a winit / DOM
//! event-loop integration, and it does not change the `View` tree or paint
//! pass. OS-real drag capture, key dispatch and frame scheduling remain host
//! responsibilities (and centralized CI verification).

use crate::wasm_time::Instant;

use crate::anim_foundation::{EventKind, UnifiedMotion};
use crate::event::Shortcut;
use crate::input_consistency::{CancelReason, DragUndoManager, EditState, WindowId};
use crate::key_sequence::{KeySequenceMatcher, SequenceScope};
use crate::lang::{AmeRuntime, Value};

/// Default binding/action names used by [`BridgeBindings::default`].
pub const DEFAULT_DRAG_BINDING: &str = "drag_value";
pub const DEFAULT_MOTION_BINDING: &str = "motion_value";
pub const DEFAULT_SEQUENCE_LOG_BINDING: &str = "sequence_log";
pub const DEFAULT_DRAG_ACTION: &str = "drag_committed";

/// Host-visible mirror of the matcher's focus scope.
///
/// The pure matcher's `SequenceScope` is crate-private; hosts drive the bridge
/// through this closed enum instead, so the host API stays fully public while
/// the matcher keeps its own internal type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputScope {
    Global,
    Text,
    Palette,
    Selection,
    Canvas,
}

impl InputScope {
    fn inner(self) -> SequenceScope {
        match self {
            Self::Global => SequenceScope::Global,
            Self::Text => SequenceScope::Text,
            Self::Palette => SequenceScope::Palette,
            Self::Selection => SequenceScope::Selection,
            Self::Canvas => SequenceScope::Canvas,
        }
    }
}

/// Host-facing behaviour of a pure key-sequence model.
///
/// Implemented for the REQ-461 `KeySequenceMatcher<String>` so a host can
/// pass that pure model straight to [`InputBridge::new`] without the matcher's
/// crate-private type appearing in the public API.
pub trait KeySequenceModel {
    /// Registers a stroke pair, returning `false` for an exact duplicate.
    fn register_binding(
        &mut self,
        first: Shortcut,
        second: Shortcut,
        scope: InputScope,
        action: String,
    ) -> bool;

    /// Feeds one stroke at an explicit instant; `Some(action)` completes a
    /// still-live sequence.
    fn feed_stroke(&mut self, stroke: &Shortcut, scope: InputScope, now: Instant)
    -> Option<String>;
}

impl KeySequenceModel for KeySequenceMatcher<String> {
    fn register_binding(
        &mut self,
        first: Shortcut,
        second: Shortcut,
        scope: InputScope,
        action: String,
    ) -> bool {
        self.register(first, second, scope.inner(), action)
    }

    fn feed_stroke(
        &mut self,
        stroke: &Shortcut,
        scope: InputScope,
        now: Instant,
    ) -> Option<String> {
        self.feed(stroke, scope.inner(), now)
    }
}

/// Names of the runtime bindings and action the bridge drives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeBindings {
    /// Float binding fed by drag samples and the final committed value.
    pub drag_value: String,
    /// Float binding fed by motion samples.
    pub motion_value: String,
    /// String binding that records the last completed key-sequence action id.
    pub sequence_log: String,
    /// Host action fired once per committed (non-empty) drag.
    pub drag_action: String,
}

impl BridgeBindings {
    pub fn new(
        drag_value: impl Into<String>,
        motion_value: impl Into<String>,
        sequence_log: impl Into<String>,
        drag_action: impl Into<String>,
    ) -> Self {
        Self {
            drag_value: drag_value.into(),
            motion_value: motion_value.into(),
            sequence_log: sequence_log.into(),
            drag_action: drag_action.into(),
        }
    }
}

impl Default for BridgeBindings {
    fn default() -> Self {
        Self::new(
            DEFAULT_DRAG_BINDING,
            DEFAULT_MOTION_BINDING,
            DEFAULT_SEQUENCE_LOG_BINDING,
            DEFAULT_DRAG_ACTION,
        )
    }
}

/// One binding write the bridge applied to the runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct BindingWrite {
    pub name: String,
    pub value: Value,
}

/// What one bridge call actually did to the runtime.
///
/// `bindings` and `actions` are the applied effects; `rejected` records inputs
/// that were dropped (unknown binding/action, a second concurrent drag, a
/// second commit) so a host can diagnose them without guessing.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RuntimeEffect {
    pub bindings: Vec<BindingWrite>,
    pub actions: Vec<String>,
    pub rejected: Vec<String>,
}

impl RuntimeEffect {
    /// True when nothing was applied and nothing was rejected.
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty() && self.actions.is_empty() && self.rejected.is_empty()
    }

    /// Number of actions dispatched by this call (the "exactly once" pin).
    pub fn action_count(&self) -> usize {
        self.actions.len()
    }
}

/// Bridges the pure models to a runtime's state and action dispatch.
///
/// The models are borrowed rather than owned so a host can keep inspecting /
/// undoing them between calls (for example to drive its own undo menu).
pub struct InputBridge<'a, K: KeySequenceModel> {
    runtime: &'a mut AmeRuntime,
    drag: &'a mut DragUndoManager<f64>,
    motion: &'a mut UnifiedMotion,
    keys: &'a mut K,
    bindings: BridgeBindings,
    /// Last value written to the drag binding; suppresses redundant writes.
    last_drag_value: Option<f64>,
}

impl<'a, K: KeySequenceModel> InputBridge<'a, K> {
    pub fn new(
        runtime: &'a mut AmeRuntime,
        drag: &'a mut DragUndoManager<f64>,
        motion: &'a mut UnifiedMotion,
        keys: &'a mut K,
        bindings: BridgeBindings,
    ) -> Self {
        let last_drag_value = match runtime.state(&bindings.drag_value) {
            Some(Value::Float(value)) => Some(*value),
            _ => None,
        };
        Self {
            runtime,
            drag,
            motion,
            keys,
            bindings,
            last_drag_value,
        }
    }

    /// Convenience constructor using [`BridgeBindings::default`].
    pub fn with_default_bindings(
        runtime: &'a mut AmeRuntime,
        drag: &'a mut DragUndoManager<f64>,
        motion: &'a mut UnifiedMotion,
        keys: &'a mut K,
    ) -> Self {
        Self::new(runtime, drag, motion, keys, BridgeBindings::default())
    }

    /// The runtime being driven (for host-side inspection).
    pub fn runtime(&self) -> &AmeRuntime {
        self.runtime
    }

    /// Mutable runtime handle, so a host can drain dispatched actions.
    pub fn runtime_mut(&mut self) -> &mut AmeRuntime {
        self.runtime
    }

    /// The live editor state behind the drag (value / selection / scroll).
    pub fn drag_state(&self) -> &EditState<f64> {
        self.drag.state()
    }

    /// Number of committed drag undo entries owned by the model.
    pub fn drag_undo_len(&self) -> usize {
        self.drag.undo_len()
    }

    /// Registers a two-stroke binding. Returns `false` for an identical
    /// `(first, second, scope)` triple: the first action wins, so a duplicate
    /// registration can never silently redirect an existing sequence.
    pub fn register_key_sequence(
        &mut self,
        first: Shortcut,
        second: Shortcut,
        scope: InputScope,
        action: impl Into<String>,
    ) -> bool {
        self.keys
            .register_binding(first, second, scope, action.into())
    }

    /// Feeds a batch of pointer samples as one drag.
    ///
    /// Opens the capture, folds every sample into the same `DragUndoManager`
    /// transaction and writes each changed value to the drag binding. **No
    /// action is dispatched here** — the single action belongs to
    /// [`Self::commit_drag`], which is what enforces one action per drag.
    /// A second sequence while a drag is active is rejected, never interleaved.
    pub fn pointer_sequence(
        &mut self,
        source: WindowId,
        samples: impl IntoIterator<Item = f64>,
    ) -> RuntimeEffect {
        let mut effect = RuntimeEffect::default();
        if !self.drag.begin(source) {
            effect
                .rejected
                .push("a drag is already active; sample batch ignored".to_owned());
            return effect;
        }
        for value in samples {
            if self.drag.update(value) {
                self.write_drag_value(value, &mut effect);
            }
        }
        effect
    }

    /// Commits the active drag: one undo entry, one final binding write (only
    /// if the last sample was not already written) and one action dispatch.
    /// A no-sample click or a second commit yields no action.
    pub fn commit_drag(&mut self) -> RuntimeEffect {
        let mut effect = RuntimeEffect::default();
        let Some(commit) = self.drag.commit() else {
            effect.rejected.push("no active drag to commit".to_owned());
            return effect;
        };
        self.write_drag_value(commit.after, &mut effect);
        let action = self.bindings.drag_action.clone();
        self.fire_action(&action, &mut effect);
        effect
    }

    /// Cancels the active drag, restoring the pre-drag binding value without
    /// dispatching an action (Escape / pointer-left-window path).
    pub fn cancel_drag(&mut self, reason: CancelReason) -> RuntimeEffect {
        let mut effect = RuntimeEffect::default();
        if self.drag.cancel(reason) {
            // The manager restores its own pre-drag value on cancel; read it
            // *after* the rollback (the live value mid-drag is the dragged one).
            let restored = self.drag.state().value;
            self.write_drag_value(restored, &mut effect);
        } else {
            effect.rejected.push("no active drag to cancel".to_owned());
        }
        effect
    }

    /// Feeds one key stroke. When it completes a still-live sequence, the
    /// bound action id is written to the log binding and dispatched once; a
    /// repeated second stroke finds no pending sequence and fires nothing.
    pub fn key_sequence(
        &mut self,
        stroke: Shortcut,
        scope: InputScope,
        now: Instant,
    ) -> RuntimeEffect {
        let mut effect = RuntimeEffect::default();
        let Some(action) = self.keys.feed_stroke(&stroke, scope, now) else {
            return effect;
        };
        let log = self.bindings.sequence_log.clone();
        self.write_binding(&log, Value::String(action.clone()), &mut effect);
        self.fire_action(&action, &mut effect);
        effect
    }

    /// Samples a unified motion at `now_ms` and writes the value to the motion
    /// binding. The host supplies the timestamp; no wall clock is read.
    pub fn motion_tick(&mut self, event: EventKind, target: f32, now_ms: u64) -> RuntimeEffect {
        let mut effect = RuntimeEffect::default();
        let sampled = self.motion.value(event, target, now_ms);
        let name = self.bindings.motion_value.clone();
        self.write_binding(&name, Value::Float(sampled as f64), &mut effect);
        effect
    }

    fn write_drag_value(&mut self, value: f64, effect: &mut RuntimeEffect) {
        if self.last_drag_value == Some(value) {
            return;
        }
        let name = self.bindings.drag_value.clone();
        if self.write_binding(&name, Value::Float(value), effect) {
            self.last_drag_value = Some(value);
        }
    }

    fn write_binding(&mut self, name: &str, value: Value, effect: &mut RuntimeEffect) -> bool {
        match self.runtime.set_binding(name, value.clone()) {
            Ok(()) => {
                effect.bindings.push(BindingWrite {
                    name: name.to_owned(),
                    value,
                });
                true
            }
            Err(error) => {
                effect.rejected.push(format!("binding `{name}`: {error}"));
                false
            }
        }
    }

    fn fire_action(&mut self, action: &str, effect: &mut RuntimeEffect) {
        match self.runtime.invoke_action(action) {
            Ok(()) => effect.actions.push(action.to_owned()),
            Err(error) => effect.rejected.push(format!("action `{action}`: {error}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use crate::anim_foundation::{MotionPolicy, TransitionSpec};
    use crate::input_consistency::{ScrollPos, Selection};
    use crate::lang::compile;
    use crate::transition::Ease;

    const SOURCE: &str = r#"
app InputBridgeProbe {
  window { title: "Bridge" size: 640, 480 min_size: 400, 300 }
  bind drag_value: Float = 0.0;
  bind motion_value: Float = 0.0;
  bind sequence_log: String = "";
  action drag_committed;
  action save;
  view { Text("bridge") }
}
"#;

    fn sc(pattern: &str) -> Shortcut {
        Shortcut::parse(pattern).expect("valid shortcut pattern")
    }

    struct Fixture {
        runtime: AmeRuntime,
        drag: DragUndoManager<f64>,
        motion: UnifiedMotion,
        keys: KeySequenceMatcher<String>,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                runtime: compile("input_bridge.ame", SOURCE).expect("probe compiles"),
                drag: DragUndoManager::new(EditState::new(
                    0.0,
                    Selection::default(),
                    ScrollPos::default(),
                )),
                motion: UnifiedMotion::new(
                    TransitionSpec::new(100, Ease::Linear),
                    MotionPolicy::Full,
                ),
                keys: KeySequenceMatcher::with_timeout(Duration::from_secs(10)),
            }
        }
    }

    // PIN (completion condition): a multi-sample sequence fed through the host
    // API updates the runtime binding and fires the bound action exactly once
    // across the whole drag — not once per sample. A second drag is a new
    // gesture and therefore earns its own single action.
    #[test]
    fn pointer_sequence_updates_bindings_and_fires_one_action_per_drag() {
        let mut fixture = Fixture::new();
        let mut bridge = InputBridge::with_default_bindings(
            &mut fixture.runtime,
            &mut fixture.drag,
            &mut fixture.motion,
            &mut fixture.keys,
        );

        let samples = bridge.pointer_sequence(WindowId(7), [12.0, 24.0, 36.0]);
        assert_eq!(samples.bindings.len(), 3, "one write per changed sample");
        assert!(samples.actions.is_empty(), "no action before release");
        assert_eq!(
            bridge.runtime().state("drag_value"),
            Some(&Value::Float(36.0))
        );

        let committed = bridge.commit_drag();
        assert_eq!(committed.actions, vec!["drag_committed".to_owned()]);
        assert_eq!(committed.bindings.len(), 0, "final sample already written");
        assert_eq!(
            bridge.runtime_mut().take_pending_action().as_deref(),
            Some("drag_committed")
        );
        assert_eq!(
            bridge.runtime_mut().take_pending_action(),
            None,
            "exactly once"
        );

        let again = bridge.commit_drag();
        assert!(again.actions.is_empty(), "second commit is inert");
        assert_eq!(bridge.runtime_mut().take_pending_action(), None);

        assert_eq!(bridge.drag_undo_len(), 1, "three samples are one undo step");
        bridge.pointer_sequence(WindowId(7), [50.0]);
        let second = bridge.commit_drag();
        assert_eq!(second.actions, vec!["drag_committed".to_owned()]);
        assert_eq!(
            bridge.runtime_mut().take_pending_action().as_deref(),
            Some("drag_committed")
        );
        assert_eq!(bridge.drag_undo_len(), 2);
    }

    // PIN: a duplicate registration cannot redirect a bound sequence, and a
    // repeated second stroke cannot fire the same action twice.
    #[test]
    fn duplicate_sequence_registration_and_repeat_stroke_are_rejected() {
        let mut fixture = Fixture::new();
        let mut bridge = InputBridge::with_default_bindings(
            &mut fixture.runtime,
            &mut fixture.drag,
            &mut fixture.motion,
            &mut fixture.keys,
        );

        assert!(bridge.register_key_sequence(sc("Cmd+K"), sc("Cmd+S"), InputScope::Global, "save"));
        assert!(!bridge.register_key_sequence(
            sc("Cmd+K"),
            sc("Cmd+S"),
            InputScope::Global,
            "other"
        ));

        let t = Instant::now();
        assert!(
            bridge
                .key_sequence(sc("Cmd+K"), InputScope::Global, t)
                .actions
                .is_empty()
        );
        let complete = bridge.key_sequence(
            sc("Cmd+S"),
            InputScope::Global,
            t + Duration::from_millis(20),
        );
        assert_eq!(complete.actions, vec!["save".to_owned()]);
        assert_eq!(
            complete.bindings,
            vec![BindingWrite {
                name: "sequence_log".to_owned(),
                value: Value::String("save".to_owned()),
            }]
        );
        let repeat = bridge.key_sequence(
            sc("Cmd+S"),
            InputScope::Global,
            t + Duration::from_millis(30),
        );
        assert!(
            repeat.actions.is_empty(),
            "duplicate stroke does not refire"
        );
        assert_eq!(
            bridge.runtime().state("sequence_log"),
            Some(&Value::String("save".to_owned()))
        );
        assert_eq!(
            bridge.runtime_mut().take_pending_action().as_deref(),
            Some("save")
        );
        assert_eq!(bridge.runtime_mut().take_pending_action(), None);
    }

    // PIN: motion feeds an eased value into the binding at each tick, and the
    // sampled value lands on the target at the configured duration.
    #[test]
    fn motion_tick_applies_sampled_value_to_runtime_binding() {
        let mut fixture = Fixture::new();
        let mut bridge = InputBridge::with_default_bindings(
            &mut fixture.runtime,
            &mut fixture.drag,
            &mut fixture.motion,
            &mut fixture.keys,
        );

        let start = bridge.motion_tick(EventKind::Hover, 0.0, 0);
        assert_eq!(start.bindings[0].value, Value::Float(0.0));
        let mid = bridge.motion_tick(EventKind::Hover, 1.0, 50);
        let sampled = match &mid.bindings[0].value {
            Value::Float(value) => *value,
            other => panic!("expected Float binding write, got {other:?}"),
        };
        assert!((0.0..1.0).contains(&sampled), "eased mid-frame value");
        // The target changes at t=50, so the new tween starts there and lands
        // one full duration later (t=150) — no wall clock involved.
        let end = bridge.motion_tick(EventKind::Hover, 1.0, 150);
        assert_eq!(end.bindings[0].value, Value::Float(1.0));
        assert_eq!(
            bridge.runtime().state("motion_value"),
            Some(&Value::Float(1.0))
        );
        assert!(mid.actions.is_empty() && end.actions.is_empty());
    }

    // PIN: an overlapping batch, a no-sample click and a cancel are all inert
    // with respect to action dispatch; cancel rewinds the binding too.
    #[test]
    fn overlapping_click_and_cancel_never_fire_actions() {
        let mut fixture = Fixture::new();
        let mut bridge = InputBridge::with_default_bindings(
            &mut fixture.runtime,
            &mut fixture.drag,
            &mut fixture.motion,
            &mut fixture.keys,
        );

        assert_eq!(
            bridge.pointer_sequence(WindowId(1), [8.0]).bindings.len(),
            1
        );
        let duplicate = bridge.pointer_sequence(WindowId(2), [99.0]);
        assert!(duplicate.bindings.is_empty());
        assert!(!duplicate.rejected.is_empty());
        assert_eq!(
            bridge.runtime().state("drag_value"),
            Some(&Value::Float(8.0))
        );
        let cancelled = bridge.cancel_drag(CancelReason::Escape);
        assert!(cancelled.actions.is_empty());
        assert_eq!(
            bridge.runtime().state("drag_value"),
            Some(&Value::Float(0.0))
        );
        assert_eq!(bridge.drag_undo_len(), 0);
        assert_eq!(bridge.runtime_mut().take_pending_action(), None);

        bridge.pointer_sequence(WindowId(1), []);
        let click = bridge.commit_drag();
        assert!(click.actions.is_empty(), "a plain click is not an edit");
        assert_eq!(bridge.runtime_mut().take_pending_action(), None);
    }
}
