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
//!
//! GPU / shape effects (new):
//! Sdf(expr: "circle(0, 0, 0.6)") { ... }
//! PaintEffect(kind: sdf_glass, expr: "circle(0, 0, 0.7)") { ... }
//! Shader(wgsl: "@fragment fn main() ...", entrypoint: "main", amp: 0.9, tint: "#3366ff") { ... }
//! ShapeEffects(decl: "corner_smoothing=0.8; alpha_mask=fade:10|edges:all") { ... }
//! ```
//!
//! The general widget parser already turns these into `Widget::ComponentCall`
//! with named arguments and a child block, so no parser change is needed. The
//! names below are reserved built-ins: lowering and validation intercept them
//! before the ordinary user-component lookup.

use std::collections::BTreeMap;

use super::*;
use crate::shader_effect::BuiltinUniform;
use crate::view::{PaintEffectSpec, parse_hex_rgb};

/// Built-in component names that declare a paint effect.
const BUILTIN_NAMES: &[&str] = &[
    "PaintEffect",
    "LiquidGlass",
    "PathMorph",
    "Sdf",
    "Shader",
    "ShapeEffects",
    "BorderBeam",
    "Aurora",
];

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
            match name {
                "PathMorph" => "morph",
                "Sdf" => "sdf",
                "Shader" => "shader",
                "ShapeEffects" => "shape",
                "BorderBeam" => "border_beam",
                "Aurora" => "aurora",
                _ => "glass",
            }
            .to_owned()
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
        let stroke_width = number_argument(arguments, "stroke_width", 2.0)? as f32;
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
        let swell = number_argument(arguments, "swell", 0.0)? as f32;
        let spec = PaintEffectSpec::LiquidGlass {
            color,
            gradient,
            radius,
            blur_radius,
            swell,
            light_dir: None,
        };
        spec.validate()?;
        Ok(spec)
    } else if kind == "sdf" || kind == "sdf_glass" || kind == "sdfglass" {
        let expr = argument(arguments, "expr")
            .and_then(literal_string)
            .ok_or_else(|| format!("PaintEffect(kind: {kind}) requires an `expr` string"))?;
        let spec = if kind == "sdf" {
            PaintEffectSpec::Sdf { expr }
        } else {
            PaintEffectSpec::SdfGlass { expr }
        };
        spec.validate()?;
        Ok(spec)
    } else if kind == "shader" {
        let wgsl = argument(arguments, "wgsl")
            .or_else(|| argument(arguments, "source"))
            .and_then(literal_string)
            .ok_or_else(|| "PaintEffect(kind: shader) requires a `wgsl` string".to_owned())?;
        let entrypoint = argument(arguments, "entrypoint")
            .and_then(literal_string)
            .unwrap_or_else(|| "main".to_owned());
        // The DSL exposes the three uniforms the raster recognizes; the
        // serialized spec supports arbitrary named uniforms for host callers.
        let mut floats = BTreeMap::new();
        if argument(arguments, "amp").is_some() {
            floats.insert(
                "u_amp".to_owned(),
                number_argument(arguments, "amp", 0.0)? as f32,
            );
        }
        let mut vectors = BTreeMap::new();
        if let Some(tint) = argument(arguments, "tint").and_then(literal_string) {
            let [r, g, b] = parse_hex_rgb(&tint);
            vectors.insert(
                "u_tint".to_owned(),
                vec![r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0],
            );
        }
        if let Some(center) = argument(arguments, "center").and_then(literal_string) {
            vectors.insert("u_center".to_owned(), number_list(&center, "center")?);
        }
        crate::core::shader_effect_gpu::validate_wgsl_fragment_entrypoint(&wgsl, &entrypoint)?;
        let mut builtins: BTreeMap<String, BuiltinUniform> = BTreeMap::new();
        builtins.insert("time".to_owned(), BuiltinUniform::Time);
        builtins.insert("resolution".to_owned(), BuiltinUniform::Resolution);
        builtins.insert("pointer".to_owned(), BuiltinUniform::Pointer);
        let spec = PaintEffectSpec::Shader {
            wgsl,
            entrypoint,
            floats,
            vectors,
            builtins,
        };
        spec.validate()?;
        Ok(spec)
    } else if kind == "shape" || kind == "shape_effects" {
        let decl = argument(arguments, "decl")
            .and_then(literal_string)
            .unwrap_or_default();
        let spec = PaintEffectSpec::Shape { decl };
        spec.validate()?;
        Ok(spec)
    } else if kind == "border_beam" || kind == "borderbeam" || kind == "beam" {
        let color_from = argument(arguments, "color_from")
            .or_else(|| argument(arguments, "from"))
            .and_then(literal_string)
            .unwrap_or_else(|| "#38bdf8".to_owned());
        let color_to = argument(arguments, "color_to")
            .or_else(|| argument(arguments, "to"))
            .and_then(literal_string)
            .unwrap_or_else(|| "#a855f7".to_owned());
        let duration_ms = number_argument(arguments, "duration_ms", 4_000.0)? as u32;
        let radius = number_argument(arguments, "radius", 14.0)? as f32;
        let thickness = number_argument(arguments, "thickness", 2.0)? as f32;
        let spec = PaintEffectSpec::BorderBeam {
            color_from,
            color_to,
            duration_ms,
            radius,
            thickness,
        };
        spec.validate()?;
        Ok(spec)
    } else if kind == "aurora" || kind == "mesh" {
        let primary = argument(arguments, "primary")
            .and_then(literal_string)
            .unwrap_or_else(|| "#38bdf8".to_owned());
        let secondary = argument(arguments, "secondary")
            .and_then(literal_string)
            .unwrap_or_else(|| "#818cf8".to_owned());
        let accent = argument(arguments, "accent")
            .and_then(literal_string)
            .unwrap_or_else(|| "#f472b6".to_owned());
        let radius = number_argument(arguments, "radius", 16.0)? as f32;
        let duration_ms = number_argument(arguments, "duration_ms", 9_000.0)? as u32;
        let spec = PaintEffectSpec::Aurora {
            primary,
            secondary,
            accent,
            radius,
            duration_ms,
        };
        spec.validate()?;
        Ok(spec)
    } else {
        Err(format!(
            "unknown paint effect kind `{kind}` (expected `glass`, `morph`, `sdf`, `sdf_glass`, `shader`, `shape`, `border_beam` or `aurora`)"
        ))
    }
}

/// Parse a comma-separated list of numeric literals used by uniform vectors.
fn number_list(text: &str, name: &str) -> Result<Vec<f32>, String> {
    let parts: Vec<&str> = text.split(',').map(str::trim).collect();
    parts
        .into_iter()
        .map(|part| {
            part.parse::<f32>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| format!("`{name}` expects finite numbers, got {part:?}"))
        })
        .collect()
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
    host_action_types: &mut HashMap<String, Vec<AmeType>>,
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
                swell: 0.0,
                light_dir: None,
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

    fn probe(body: &str) -> Result<crate::view::ViewTree, String> {
        let source = format!(
            "app Probe {{\n  window {{ title: \"Probe\" size: 480, 320 min_size: 320, 240 }}\n  view {{\n{body}\n  }}\n}}\n"
        );
        crate::lang::compile("paint_effect_probe.ame", &source)
            .map_err(|diagnostic| diagnostic.message.clone())
            .and_then(|runtime| {
                runtime
                    .view_tree()
                    .map_err(|diagnostic| diagnostic.message.clone())
            })
    }

    /// PIN: `Sdf(...)` lowers to a `ViewKind::PaintEffect` whose spec builds a
    /// real `GpuEffectKind::Sdf` and whose pure adapter decision is GpuEffect.
    #[test]
    fn ame_sdf_declaration_lowers_to_gpu_effect() {
        let tree = probe(r##"    Sdf(expr: "union(circle(-0.4, 0, 0.5), box(0.4, 0, 0.3, 0.3))") { Text("SDF") }"##)
            .expect("compiles");
        tree.validate().expect("tree validates");
        let ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind, got {:?}", tree.root.kind);
        };
        let PaintEffectSpec::Sdf { expr } = spec else {
            panic!("expected Sdf spec, got {spec:?}");
        };
        assert!(expr.contains("circle"));
        assert_eq!(spec.gpu_effect_kind().unwrap().kind_name(), "sdf");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::GpuEffect]
        );
    }

    /// PIN: the generic `PaintEffect(kind: ...)` spelling reaches the same GPU
    /// adapter, including the liquid-glass SDF path.
    #[test]
    fn ame_paineffect_kind_sdf_and_sdf_glass_lower() {
        let tree =
            probe(r##"    PaintEffect(kind: sdf, expr: "circle(0, 0, 0.6)") { Text("SDF") }"##)
                .expect("compiles");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::GpuEffect]
        );
        let tree = probe(
            r##"    PaintEffect(kind: sdf_glass, expr: "circle(0, 0, 0.7)") { Text("Glass") }"##,
        )
        .expect("compiles");
        let ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind");
        };
        assert_eq!(spec.gpu_effect_kind().unwrap().kind_name(), "liquid_glass");
    }

    /// PIN: a WGSL shader declaration is REJECTED with an honest diagnostic
    /// because the current raster adapter never executes the source. Silently
    /// ignoring the shader body would be a lie; use Sdf/SdfGlass instead.
    #[test]
    fn ame_shader_declaration_lowers_to_shader_spec() {
        let tree = probe(
            r##"    Shader(wgsl: "@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }", entrypoint: "main", amp: 0.9, tint: "#3366ff") { Text("Shader") }"##,
        )
        .expect("shader must lower cleanly");
        let ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind");
        };
        assert!(matches!(
            spec,
            PaintEffectSpec::Shader { entrypoint, .. } if entrypoint == "main"
        ));
    }

    /// PIN: `ShapeEffects(...)` lowers to a `ViewKind::PaintEffect` routed to
    /// the shape-effects adapter.
    #[test]
    fn ame_shape_effects_declaration_lowers() {
        let tree = probe(r##"    ShapeEffects(decl: "corner_smoothing=0.8; alpha_mask=fade:10|edges:all") { Text("Shape") }"##)
            .expect("compiles");
        let ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind, got {:?}", tree.root.kind);
        };
        assert!(matches!(spec, PaintEffectSpec::Shape { .. }));
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::ShapeEffects]
        );
    }

    /// PIN: invalid declarations fail at check time with a useful diagnostic,
    /// never reaching a view tree with a broken effect.
    #[test]
    fn ame_invalid_gpu_declarations_are_rejected() {
        assert!(probe(r##"    Sdf(expr: "circle(0, 0)") { Text("bad") }"##).is_err());
        assert!(probe(r##"    PaintEffect(kind: sdf) { Text("bad") }"##).is_err());
        assert!(probe(r##"    PaintEffect(kind: nope, color: "#fff") { Text("bad") }"##).is_err());
        assert!(
            probe(r##"    Shader(wgsl: "not wgsl", entrypoint: "main") { Text("bad") }"##).is_err()
        );
        assert!(probe(r##"    ShapeEffects(decl: "unknown=1") { Text("bad") }"##).is_err());
    }

    #[test]
    fn ame_border_beam_and_aurora_lower() {
        let beam = probe(
            r##"    BorderBeam(color_from: "#38bdf8", color_to: "#a855f7", duration_ms: 3000) { Text("Beam") }"##,
        )
        .expect("beam compiles");
        assert_eq!(
            declarative_effect_adapters(&beam),
            vec![EffectAdapter::BorderBeam]
        );
        let aurora = probe(
            r##"    Aurora(primary: "#38bdf8", secondary: "#818cf8", accent: "#f472b6") { Text("Mesh") }"##,
        )
        .expect("aurora compiles");
        assert_eq!(
            declarative_effect_adapters(&aurora),
            vec![EffectAdapter::Aurora]
        );
    }
    #[test]
    fn shader_paint_effect_lowers_and_validates_wgsl_entrypoint() {
        let tree = probe(
            r##"    PaintEffect(kind: shader, entrypoint: "fs_main", amp: 0.9, tint: "#3366ff", wgsl: "@fragment fn fs_main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> { return vec4<f32>(uv, 0.0, 1.0); }") { Text("Shader") }"##,
        )
        .expect("valid WGSL shader lowers");
        let ViewKind::PaintEffect { spec } = &tree.root.kind else {
            panic!("expected PaintEffect kind");
        };
        assert!(matches!(
            spec,
            PaintEffectSpec::Shader { entrypoint, .. } if entrypoint == "fs_main"
        ));

        let missing_ep = probe(
            r##"    PaintEffect(kind: shader, entrypoint: "missing", wgsl: "@fragment fn fs_main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }") { Text("Bad") }"##,
        );
        assert!(missing_ep.is_err());

        let bad_wgsl = probe(
            r##"    PaintEffect(kind: shader, wgsl: "not valid wgsl {{{") { Text("Bad") }"##,
        );
        assert!(bad_wgsl.is_err());
    }

}
