//! REQ-542: shared evaluation of the compact `DragValue` DSL arguments.
//! Kept separate so the picker lowering dispatch stays inside its 800-line
//! budget and the runtime value checks can be pinned without a GUI.

use super::*;

pub(super) struct CompactArgs<'a> {
    pub(super) compact: &'a Option<Expr>,
    pub(super) fine_step: &'a Option<Expr>,
    pub(super) default: &'a Option<Expr>,
    pub(super) precision: &'a Option<Expr>,
}

pub(super) fn apply_compact_args(
    mut view: DragValueView,
    args: CompactArgs<'_>,
    states: &dyn StateLookup,
) -> Result<DragValueView, String> {
    let numeric = |name: &str, expression: &Expr| -> Result<f64, String> {
        match evaluate(expression, states)? {
            Value::Float(number) if number.is_finite() => Ok(number),
            Value::Int(number) => Ok(number as f64),
            _ => Err(format!("DragValue {name} must be a finite number")),
        }
    };
    let is_compact = match args.compact {
        Some(expression) => match evaluate(expression, states)? {
            Value::Bool(value) => value,
            _ => return Err("DragValue compact expression must be Bool".to_owned()),
        },
        None => false,
    };
    let fine = match args.fine_step {
        Some(expression) => {
            let step = numeric("fine_step", expression)?;
            if step <= 0.0 {
                return Err("DragValue fine_step must be positive".to_owned());
            }
            Some(step as f32)
        }
        None => None,
    };
    let reset = match args.default {
        Some(expression) => Some(numeric("default", expression)? as f32),
        None => None,
    };
    let decimals = match args.precision {
        Some(expression) => match evaluate(expression, states)? {
            Value::Int(digits) if (0..=6).contains(&digits) => Some(digits as u32),
            _ => return Err("DragValue precision must be Int 0..=6".to_owned()),
        },
        None => None,
    };
    if is_compact {
        view = view.compact(true);
    }
    if let Some(fine) = fine {
        view = view.fine_step(fine);
    }
    if let Some(reset) = reset {
        view = view.default_value(reset);
    }
    if let Some(decimals) = decimals {
        view = view.precision(decimals);
    }
    Ok(view)
}

#[cfg(test)]
mod tests {
    #[test]
    fn compact_dsl_arguments_lower_into_scrub_spec() {
        let source = r#"
app CompactArgsProbe {
  window { title: "Probe" size: 400, 300 min_size: 300, 200 }
  bind amount: Float = 1.0;
  action changed;
  view {
    DragValue(amount, min: -10.0, max: 10.0, action: changed,
      compact: true, step: 0.5, fine_step: 0.05, default: 0.0, precision: 1, unit: "px")
  }
}
"#;
        let runtime = crate::lang::compile("compact_args.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("tree");
        fn find(node: &crate::view::ViewNode) -> Option<crate::view::DragValueScrub> {
            if let crate::view::ViewKind::TextField {
                scrub: Some(spec), ..
            } = node.kind
            {
                return Some(spec);
            }
            node.children.iter().find_map(find)
        }
        let spec = find(&tree.root).expect("compact field carries scrub spec");
        assert_eq!(spec.min, -10.0);
        assert_eq!(spec.max, 10.0);
        assert_eq!(spec.step, 0.5);
        assert_eq!(spec.fine_step, Some(0.05));
        assert_eq!(spec.default_value, Some(0.0));
        assert_eq!(spec.precision, Some(1));
    }

    #[test]
    fn non_compact_dsl_keeps_legacy_hstack_shape() {
        let source = r#"
app LegacyArgsProbe {
  window { title: "Probe" size: 400, 300 min_size: 300, 200 }
  bind amount: Float = 1.0;
  action changed;
  view {
    DragValue(amount, min: 0.0, max: 10.0, action: changed, step: 0.5)
  }
}
"#;
        let runtime = crate::lang::compile("legacy_args.ame", source).expect("compiles");
        let tree = runtime.view_tree().expect("tree");
        fn has_scrub(node: &crate::view::ViewNode) -> bool {
            matches!(
                node.kind,
                crate::view::ViewKind::TextField {
                    scrub: Some(_),
                    ..
                }
            ) || node.children.iter().any(has_scrub)
        }
        assert!(!has_scrub(&tree.root), "legacy DragValue has no scrub field");
        fn has_slider(node: &crate::view::ViewNode) -> bool {
            matches!(node.kind, crate::view::ViewKind::Slider { .. })
                || node.children.iter().any(has_slider)
        }
        assert!(has_slider(&tree.root), "legacy DragValue keeps its Slider");
    }
}
