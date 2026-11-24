//! Lowering of the built-in declarative paint-effect component syntax.
//!
//! `.ame` screens request a paint effect with a component-shaped call:
//!
//! ```text
//! PaintEffect(kind: glass, color: "#3366ff", radius: 16) {
//!   Text("Frosted")
//! }
//! LiquidGlass(color: "#88ccff", gradient: "#ffaa33") { ... }
//! PathMorph(from: "M 0 0 L 24 0", to: "M 0 0 L 48 0", progress: 0.5) { ... }
//! ```
//!
//! The general widget parser already turns these into `Widget::ComponentCall`
//! with named arguments and a child block, so no parser change is needed. The
//! names below are reserved built-ins: lowering and validation intercept them
//! before the ordinary user-component lookup.

use super::*;
use crate::view::PaintEffectSpec;

/// Built-in component names that declare a paint effect.
const BUILTIN_NAMES: &[&str] = &["PaintEffect", "LiquidGlass", "PathMorph"];

/// Whether `name` is one of the reserved paint-effect declarations.
pub(super) fn is_builtin_paint_effect(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

fn literal_string(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Literal(Value::String(text)) => Some(text.clone()),
        // `kind: glass` parses as a bare identifier, not a string literal.
        Expr::Variable(name) | Expr::EnumCase { value: name, .. } => Some(name.clone()),
        _ => None,
    }
}

fn literal_number(expression: &Expr) -> Option<f64> {
    match expression {
        Expr::Literal(Value::Int(value)) => Some(*value as f64),
        Expr::Literal(Value::Float(value)) => Some(*value),
        _ => None,
    }
}

fn argument<'a>(arguments: &'a [(String, Expr)], name: &str) -> Option<&'a Expr> {
    arguments
        .iter()
        .find(|(argument_name, _)| argument_name == name)
        .map(|(_, expression)| expression)
}

fn number_argument(arguments: &[(String, Expr)], name: &str, default: f64) -> Result<f64, String> {
    match argument(arguments, name) {
        None => Ok(default),
        Some(expression) => literal_number(expression).ok_or_else(|| {
            format!("`{name}` must be a numeric literal, not a binding or expression")
        }),
    }
}

/// Translate the named arguments of a built-in call into a wire-safe spec.
pub(super) fn spec_from_arguments(
    name: &str,
    arguments: &[(String, Expr)],
) -> Result<PaintEffectSpec, String> {
    let kind = argument(arguments, "kind")
        .or_else(|| argument(arguments, "effect"))
        .and_then(literal_string)
        .unwrap_or_else(|| {
            if name == "PathMorph" {
                "morph".to_owned()
            } else {
                "glass".to_owned()
            }
        })
        .to_ascii_lowercase();

    if kind == "morph" || kind == "path_morph" {
        let from = argument(arguments, "from")
            .and_then(literal_string)
            .ok_or_else(|| "PaintEffect(kind: morph) requires a `from` path string".to_owned())?;
        let to = argument(arguments, "to")
            .and_then(literal_string)
            .ok_or_else(|| "PaintEffect(kind: morph) requires a `to` path string".to_owned())?;
        let color = argument(arguments, "color").and_then(literal_string);
        let progress = number_argument(arguments, "progress", 0.5)? as f32;
        let stroke_width =
            number_argument(arguments, "stroke_width", 2.0)? as f32;
        let spec = PaintEffectSpec::PathMorph {
            from,
            to,
            progress,
            color,
            stroke_width,
        };
        spec.validate()?;
        Ok(spec)
    } else if kind == "glass" || kind == "liquid_glass" {
        let color = argument(arguments, "color")
            .and_then(literal_string)
            .unwrap_or_else(|| "#b8c8dc".to_owned());
        let gradient = argument(arguments, "gradient").and_then(literal_string);
        let radius = number_argument(arguments, "radius", 12.0)? as f32;
        let blur_radius = number_argument(arguments, "blur_radius", 3.0)? as u32;
        let spec = PaintEffectSpec::LiquidGlass {
            color,
            gradient,
            radius,
            blur_radius,
        };
        spec.validate()?;
        Ok(spec)
    } else {
        Err(format!(
            "unknown paint effect kind `{kind}` (expected `glass` or `morph`)"
        ))
    }
}

/// Lower a built-in paint-effect call. Non-built-in widgets are left for the
/// ordinary lowering chain.
pub(super) fn lower_paint_effect(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let Widget::ComponentCall {
        name,
        arguments,
        children,
    } = widget
    else {
        return Ok(None);
    };
    if !is_builtin_paint_effect(name) {
        return Ok(None);
    }
    let spec = spec_from_arguments(name, arguments)?;
    let Some(children) = children else {
        return Err(format!("{name} requires a child block"));
    };
    let child = lower_widget(children, states, components, component_stack)?;
    Ok(Some(View::paint_effect(spec, child)))
}

/// Validate a built-in paint-effect call, including its child subtree.
/// Returns `Ok(true)` when the widget was handled here.
#[allow(clippy::too_many_arguments)]
pub(super) fn validate_paint_effect_call(
    widget: &Widget,
    state_types: &HashMap<String, AmeType>,
    actions: &HashMap<String, Vec<ActionStatement>>,
    host_actions: &HashSet<String>,
    host_action_types: &mut HashMap<String, (AmeType, &'static str)>,
    bindings: &HashSet<String>,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
    records: &HashMap<String, HashMap<String, AmeType>>,
    collection_types: &HashMap<String, String>,
) -> Result<bool, String> {
    let Widget::ComponentCall {
        name,
        arguments,
        children,
    } = widget
    else {
        return Ok(false);
    };
    if !is_builtin_paint_effect(name) {
        return Ok(false);
    }
    spec_from_arguments(name, arguments)?;
    let Some(children) = children else {
        return Err(format!("{name} requires a child block"));
    };
    super::validate_widget(
        children,
        state_types,
        actions,
        host_actions,
        host_action_types,
        bindings,
        components,
        component_stack,
        records,
        collection_types,
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use crate::view::{PaintEffectSpec, ViewKind};
    use crate::widgets::effect_dispatch::{EffectAdapter, declarative_effect_adapters};

    fn compile_view(source: &str) -> crate::view::ViewTree {
        crate::lang::compile("paint_effect_probe.ame", source)
            .expect("compiles")
            .view_tree()
            .expect("view tree builds")
    }

    #[test]
    fn ame_glass_declaration_lowers_to_paint_effect_kind() {
        let tree = compile_view(
            r##"
app GlassProbe {
  window { title: "Glass" size: 480, 320 min_size: 320, 240 }
  view {
    PaintEffect(kind: glass, color: "#3366ff", gradient: "#ffaa33", radius: 16) {
      Text("Frosted")
    }
  }
}
"##,
        );
        tree.validate().expect("tree validates");
        let crate::view::ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind, got {:?}", tree.root.kind);
        };
        assert_eq!(
            *spec,
            PaintEffectSpec::LiquidGlass {
                color: "#3366ff".to_owned(),
                gradient: Some("#ffaa33".to_owned()),
                radius: 16.0,
                blur_radius: 3,
            }
        );
        assert_eq!(tree.root.children.len(), 1);
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::Glass]
        );
    }

    #[test]
    fn ame_path_morph_declaration_lowers_to_paint_effect_kind() {
        let tree = compile_view(
            r##"
app MorphProbe {
  window { title: "Morph" size: 480, 320 min_size: 320, 240 }
  view {
    PathMorph(from: "M 0 0 L 24 0", to: "M 0 0 L 48 0", progress: 0.5, stroke_width: 3) {
      Text("Morphing")
    }
  }
}
"##,
        );
        tree.validate().expect("tree validates");
        let ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind, got {:?}", tree.root.kind);
        };
        assert!(matches!(spec, PaintEffectSpec::PathMorph { progress, .. } if *progress == 0.5));
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::PathMorph]
        );
    }

    #[test]
    fn alias_names_are_accepted() {
        let tree = compile_view(
            r##"
app AliasProbe {
  window { title: "Alias" size: 480, 320 min_size: 320, 240 }
  view {
    LiquidGlass(color: "#88ccff") { Text("Alias") }
  }
}
"##,
        );
        assert!(matches!(
            tree.root.kind,
            ViewKind::PaintEffect {
                spec: PaintEffectSpec::LiquidGlass { .. }
            }
        ));
    }
}
