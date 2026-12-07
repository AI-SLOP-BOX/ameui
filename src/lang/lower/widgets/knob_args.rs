//! REQ-578: lowering and DSL pins for the rotary `Knob` widget.
//!
//! Kept in a dedicated file so the shared picker dispatcher stays inside the
//! 800-line budget and so the declarative -> `View::Knob` chain can be pinned
//! headlessly (no GUI, no Vello surface).

use super::*;

/// Lower a parsed `Knob` into an accessible `View::Knob`.
///
/// The declared binding supplies the absolute value; the shared `NumericValue`
/// model in `KnobView::build` clamps it and the declared `step`/`default` are
/// forwarded verbatim so keyboard fine-tuning and reset use the DSL values.
pub(super) fn lower_knob(widget: &Widget, states: &dyn StateLookup) -> Result<View, String> {
    let Widget::Knob {
        binding,
        min,
        max,
        action,
        step,
        default,
        name,
    } = widget
    else {
        return Err("lower_knob called with a non-Knob widget".to_owned());
    };
    let Some(value) = numeric_value(states.get(binding)) else {
        return Err(format!("Knob binding `{binding}` must be Float or Int"));
    };
    let (lo, hi) = (min.min(*max), min.max(*max));
    let value = if !lo.is_finite() || !hi.is_finite() {
        if lo.is_finite() { lo } else { 0.0 }
    } else if value.is_finite() {
        value.clamp(lo, hi)
    } else {
        lo
    };
    let mut knob = crate::view::KnobView::new(value, *min, *max)
        .step(step.unwrap_or(0.0))
        .default_value(default.unwrap_or(value))
        .action_id(resolve_action_id(states, action));
    if let Some(name) = name {
        knob = knob.name(name.clone());
    }
    Ok(knob.into_accessible())
}

#[cfg(test)]
mod tests {
    use crate::view::{AccessibilityRole, ViewKind, ViewNode};

    fn knob_fields(node: &ViewNode) -> Option<(f64, f64, f64, f64, f64, String)> {
        if let ViewKind::Knob {
            value,
            min,
            max,
            step,
            default,
            name,
            ..
        } = &node.kind
        {
            return Some((*value, *min, *max, *step, *default, name.clone()));
        }
        node.children.iter().find_map(knob_fields)
    }

    fn find_knob(node: &ViewNode) -> Option<&ViewNode> {
        if matches!(node.kind, ViewKind::Knob { .. }) {
            return Some(node);
        }
        node.children.iter().find_map(find_knob)
    }

    #[test]
    fn knob_dsl_lowers_value_step_default_name_and_action() {
        let source = r#"
app KnobDslProbe {
  window { title: "Probe" size: 400, 300 min_size: 300, 200 }
  bind gain: Float = 37.5;
  action changed;
  view {
    Knob(gain, min: -10.0, max: 90.0, action: changed,
         step: 2.5, default: 0.0, name: "Gain")
  }
}
"#;
        let runtime = crate::lang::compile("knob_dsl.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("tree");
        let (value, min, max, step, default, name) =
            knob_fields(&tree.root).expect("DSL produced a Knob node");
        assert_eq!(
            (value, min, max, step, default),
            (37.5, -10.0, 90.0, 2.5, 0.0)
        );
        assert_eq!(name, "Gain");
        let node = find_knob(&tree.root).expect("knob node");
        let ViewKind::Knob { action_id, .. } = &node.kind else {
            unreachable!()
        };
        assert_eq!(action_id.as_deref(), Some("changed"));
        let a11y = node.accessibility.as_ref().expect("knob has a11y metadata");
        assert_eq!(a11y.role, Some(AccessibilityRole::Slider));
        assert_eq!(a11y.name.as_deref(), Some("Gain"));
    }

    #[test]
    fn knob_dsl_defaults_name_and_step_when_omitted() {
        let source = r#"
app KnobDefaultsProbe {
  window { title: "Probe" size: 400, 300 min_size: 300, 200 }
  bind volume: Float = 42.0;
  action changed;
  view {
    Knob(volume, min: 0.0, max: 100.0, action: changed)
  }
}
"#;
        let runtime = crate::lang::compile("knob_defaults.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("tree");
        let (value, min, max, step, default, name) =
            knob_fields(&tree.root).expect("DSL produced a Knob node");
        assert_eq!(
            (value, min, max, step, default),
            (42.0, 0.0, 100.0, 0.0, 42.0)
        );
        assert_eq!(name, "Knob");
    }

    #[test]
    fn knob_dsl_rejects_bad_bounds_step_default_and_duplicate_options() {
        let cases = [
            (
                "min: 10.0, max: 10.0, action: changed",
                "Knob requires finite bounds",
            ),
            (
                "min: 0.0, max: 100.0, action: changed, step: -1.0",
                "Knob step must be finite",
            ),
            (
                "min: 0.0, max: 100.0, action: changed, step: 101.0",
                "Knob step must be finite",
            ),
            (
                "min: 0.0, max: 100.0, action: changed, default: 101.0",
                "Knob default must be finite",
            ),
            (
                "min: 0.0, max: 100.0, action: changed, step: 1.0, step: 2.0",
                "Knob option `step` is repeated",
            ),
        ];
        for (arguments, expected) in cases {
            let source = format!(
                r#"
app KnobBadProbe {{
  window {{ title: "Probe" size: 400, 300 min_size: 300, 200 }}
  bind gain: Float = 1.0;
  action changed;
  view {{
    Knob(gain, {arguments})
  }}
}}
"#
            );
            let error = crate::lang::compile("knob_bad.ame", &source)
                .expect_err("invalid Knob declaration must fail");
            assert!(
                error.message.contains(expected),
                "expected `{expected}` in `{error:?}`"
            );
        }
    }
}
