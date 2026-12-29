//! REQ-501: state-preserving hot reload.
//!
//! When a `.ame` source is edited and recompiled, a host swaps in a freshly
//! compiled [`AmeRuntime`]. Without care every host-owned binding snaps back to
//! its declared default, so active tabs, scroll offsets and half-typed text are
//! lost. Active tabs, scroll positions and in-progress text are all carried in
//! the runtime's binding state map, so keeping live values across the swap (by
//! binding name + declared type) preserves all of them at once.
//!
//! The policy is split in two so it can be pinned cheaply:
//!   * [`transfer_preserving_state`] is a *pure* helper over maps of values and
//!     types. It knows nothing about widgets, views or the window runtime, so
//!     the keep/reset behaviour is testable with plain data.
//!   * [`AmeRuntime::reload_preserving_state`] applies that decision to a
//!     freshly compiled runtime through the normal type-checked `set_binding`
//!     path.

use std::collections::HashMap;

use crate::lang::AmeRuntime;
#[cfg(test)]
use crate::lang::Value;

/// Decide which old binding values survive a reload.
///
/// For every binding name declared by both runtimes:
///   * when the declared type is **unchanged**, the old current value is kept;
///   * when the declared type **changed**, the binding falls back to the value
///     declared by the new source (its default).
///
/// Bindings removed in the new source are ignored (the fresh runtime already
/// reflects their absence), and bindings that only exist in the new source are
/// left to their own defaults. The helper is pure: no I/O, no widget/view types,
/// no mutation of its inputs.
pub fn transfer_preserving_state<V, T>(
    old_values: &HashMap<String, V>,
    old_types: &HashMap<String, T>,
    new_types: &HashMap<String, T>,
    new_defaults: &HashMap<String, V>,
) -> HashMap<String, V>
where
    V: Clone,
    T: PartialEq,
{
    let mut preserved = HashMap::new();
    for (name, old_type) in old_types {
        // A binding the new source no longer declares has nothing to preserve.
        let Some(new_type) = new_types.get(name) else {
            continue;
        };
        if old_type != new_type {
            // The old value is meaningless under the new declaration: adopt the
            // value the new source declares instead.
            if let Some(default) = new_defaults.get(name) {
                preserved.insert(name.clone(), default.clone());
            }
            continue;
        }
        // Same declared type: carry the live value forward.
        if let Some(value) = old_values.get(name) {
            preserved.insert(name.clone(), value.clone());
        }
    }
    preserved
}

impl AmeRuntime {
    /// Swap in a freshly recompiled runtime while keeping live binding state.
    ///
    /// Consumes the old runtime and returns `new_runtime` with state applied:
    ///   * bindings whose declared type is unchanged keep their current value
    ///     (active tab, scroll offset, in-progress text, ...);
    ///   * bindings whose declared type changed fall back to the new source's
    ///     declared default;
    ///   * bindings that exist on only one side are left untouched.
    ///
    /// The host remains responsible for installing the returned runtime as the
    /// live one; nothing here touches the window or view tree directly.
    pub fn reload_preserving_state(self, mut new_runtime: AmeRuntime) -> AmeRuntime {
        let preserved = transfer_preserving_state(
            &self.states,
            &self.binding_types,
            &new_runtime.binding_types,
            &new_runtime.default_bindings,
        );
        for (name, value) in preserved {
            // Values are either already-validated live state or the new source's
            // own default, so the type-checked write should always succeed. If a
            // host-specific constraint rejects one, leaving the new runtime's
            // default in place is the safe outcome.
            let _ = new_runtime.set_binding(&name, value);
        }
        new_runtime
    }
}

/// Line-level diff summary between two `.ame` source revisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SourceDiffSummary {
    pub unchanged: usize,
    pub inserted: usize,
    pub deleted: usize,
}

/// Computes line-level diff operations between two `.ame` sources.
///
/// Uses the bounded LCS diff and falls back to a replace-all diff for sources
/// whose line matrix exceeds [`crate::delta_patch::MAX_DIFF_CELLS`].
pub fn diff_ame_sources(old_source: &str, new_source: &str) -> Vec<crate::delta_patch::DiffOp> {
    match crate::delta_patch::diff_lines_bounded(old_source, new_source) {
        Ok(ops) => ops,
        Err(_) => {
            use crate::delta_patch::DiffOp;
            let mut ops = Vec::new();
            ops.extend(
                old_source
                    .split_inclusive('\n')
                    .map(|line| DiffOp::Delete(line.to_owned())),
            );
            ops.extend(
                new_source
                    .split_inclusive('\n')
                    .map(|line| DiffOp::Insert(line.to_owned())),
            );
            ops
        }
    }
}

/// Reconstructs `.ame` source text from diff operations via [`crate::delta_patch::apply_diff_lines`].
pub fn apply_ame_source_diff(ops: &[crate::delta_patch::DiffOp]) -> String {
    crate::delta_patch::apply_diff_lines(ops)
}

/// Summarizes how many lines were kept, inserted, or deleted in a diff.
pub fn summarize_source_diff(ops: &[crate::delta_patch::DiffOp]) -> SourceDiffSummary {
    use crate::delta_patch::DiffOp;
    let mut summary = SourceDiffSummary::default();
    for op in ops {
        match op {
            DiffOp::Equal(_) => summary.unchanged += 1,
            DiffOp::Insert(_) => summary.inserted += 1,
            DiffOp::Delete(_) => summary.deleted += 1,
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_reload_helper_preserves_matching_type_and_falls_back_on_mismatch() {
        let old_values: HashMap<String, Value> = [
            ("tab".to_owned(), Value::Int(2)),
            ("draft".to_owned(), Value::String("typed".to_owned())),
            ("gone".to_owned(), Value::Bool(true)),
        ]
        .into_iter()
        .collect();
        let old_types: HashMap<String, u8> = [
            ("tab".to_owned(), 1),
            ("draft".to_owned(), 2),
            ("gone".to_owned(), 1),
        ]
        .into_iter()
        .collect();
        let new_types: HashMap<String, u8> = [
            ("tab".to_owned(), 1),   // unchanged type
            ("draft".to_owned(), 3), // changed type
            ("fresh".to_owned(), 1), // new-only binding
        ]
        .into_iter()
        .collect();
        let new_defaults: HashMap<String, Value> = [
            ("tab".to_owned(), Value::Int(0)),
            ("draft".to_owned(), Value::Int(7)),
            ("fresh".to_owned(), Value::Int(5)),
        ]
        .into_iter()
        .collect();

        let out = transfer_preserving_state(&old_values, &old_types, &new_types, &new_defaults);

        // Same type: the live value wins over the declared default.
        assert_eq!(out.get("tab"), Some(&Value::Int(2)));
        // Changed type: the new source's default wins, not the stale old value.
        assert_eq!(out.get("draft"), Some(&Value::Int(7)));
        // A binding removed from the new source is not carried across.
        assert!(!out.contains_key("gone"));
        // A binding that only exists in the new source is not touched by the
        // helper (the fresh runtime already holds its default).
        assert!(!out.contains_key("fresh"));
    }

    #[test]
    fn reload_preserving_state_keeps_live_values_and_resets_changed_types() {
        let old_source = r#"
app ReloadOld {
  window { title: "Old" size: 640, 480 min_size: 400, 300 }
  bind tab: Int = 0;
  bind draft: String = "original default";
  view { Text("body") }
}
"#;
        let new_source = r#"
app ReloadNew {
  window { title: "New" size: 640, 480 min_size: 400, 300 }
  bind tab: Int = 0;
  bind draft: Int = 7;
  view { Text("body") }
}
"#;
        let mut old = crate::lang::compile("reload_old.ame", old_source).expect("old compiles");
        old.set_binding("tab", Value::Int(2)).expect("tab is Int");
        old.set_binding("draft", Value::String("in-progress text".to_owned()))
            .expect("draft is String");

        let mut new = crate::lang::compile("reload_new.ame", new_source).expect("new compiles");
        // Give the new runtime a live value for the soon-to-be-reset binding so
        // "fall back to the new default" is observably different from both
        // "copy the old value" and "leave the new value alone".
        new.set_binding("draft", Value::Int(999))
            .expect("draft is Int in the new source");

        let reloaded = old.reload_preserving_state(new);

        // Same binding type: the changed state value survives the swap.
        assert_eq!(reloaded.state("tab"), Some(&Value::Int(2)));
        // Type-mismatched binding: the new declared default wins, not the old
        // String value and not the new runtime's pre-swap Int value.
        assert_eq!(reloaded.state("draft"), Some(&Value::Int(7)));
    }

    #[test]
    fn diff_ame_sources_roundtrips_and_summarizes_changes() {
        let old = "app A {\n  bind x: Int = 1;\n  view { Text(\"a\") }\n}";
        let new = "app A {\n  bind x: Int = 2;\n  bind y: Bool = true;\n  view { Text(\"a\") }\n}";
        let ops = diff_ame_sources(old, new);
        let summary = summarize_source_diff(&ops);
        assert_eq!(summary.unchanged, 3);
        assert_eq!(summary.deleted, 1);
        assert_eq!(summary.inserted, 2);
        assert_eq!(apply_ame_source_diff(&ops), new);
    }
}
