//! Wire-safe declarations for the GPU / SDF / shader paint effects.
//!
//! `PaintEffectSpec` carries these plain serde values; [`parse_sdf_expr`] and
//! [`build_shader_spec`] are the pure bridges to the renderer-facing types in
//! `crate::sdf` / `crate::shader_effect`. Nothing here touches a scene, a GPU,
//! a window or the filesystem.

use std::collections::BTreeMap;

use crate::sdf::{SdfExpr, SdfShape};
use crate::shader_effect::{BuiltinUniform, ShaderSpec, UniformBinding, UniformValue};

/// Parse a compact SDF expression into the pure `SdfExpr` tree consumed by
/// `GpuEffectKind::from_sdf_expr`.
///
/// Grammar (whitespace insensitive):
///
/// ```text
/// circle(cx, cy, radius)
/// box(cx, cy, half_x, half_y)
/// union(a, b) | subtract(a, b) | intersect(a, b)
/// smooth_union(a, b, k)
/// ```
///
/// Coordinates live in the `[-1, 1]` sample square used by the raster adapter.
/// Bad syntax, unknown operators and non-finite numbers return a diagnostic
/// rather than a partial tree.
const MAX_SDF_EXPR_BYTES: usize = 8 * 1024;
const MAX_SDF_EXPR_DEPTH: usize = 64;

pub fn parse_sdf_expr(source: &str) -> Result<SdfExpr, String> {
    if source.len() > MAX_SDF_EXPR_BYTES {
        return Err(format!(
            "SDF expression exceeds the {MAX_SDF_EXPR_BYTES}-byte limit"
        ));
    }
    parse_sdf_expr_at_depth(source, 0)
}

fn parse_sdf_expr_at_depth(source: &str, depth: usize) -> Result<SdfExpr, String> {
    if depth >= MAX_SDF_EXPR_DEPTH {
        return Err(format!(
            "SDF expression exceeds the {MAX_SDF_EXPR_DEPTH}-level nesting limit"
        ));
    }
    let (name, args) = split_call(source.trim())?;
    match name {
        "circle" => {
            let n = numbers(args, 3, name)?;
            Ok(SdfExpr::shape(SdfShape::circle(n[0], n[1], n[2])))
        }
        "box" => {
            let n = numbers(args, 4, name)?;
            Ok(SdfExpr::shape(SdfShape::box2d(n[0], n[1], n[2], n[3])))
        }
        "union" | "subtract" | "intersect" => {
            let parts = top_level(args, ',')?;
            if parts.len() != 2 {
                return Err(format!("{name} expects 2 expressions, got {}", parts.len()));
            }
            let a = parse_sdf_expr_at_depth(parts[0], depth + 1)?;
            let b = parse_sdf_expr_at_depth(parts[1], depth + 1)?;
            Ok(match name {
                "union" => SdfExpr::Union(Box::new(a), Box::new(b)),
                "subtract" => SdfExpr::Subtract(Box::new(a), Box::new(b)),
                _ => SdfExpr::Intersect(Box::new(a), Box::new(b)),
            })
        }
        "smooth_union" => {
            let parts = top_level(args, ',')?;
            if parts.len() != 3 {
                return Err(format!(
                    "smooth_union expects 2 expressions and a radius, got {} arguments",
                    parts.len()
                ));
            }
            let a = parse_sdf_expr_at_depth(parts[0], depth + 1)?;
            let b = parse_sdf_expr_at_depth(parts[1], depth + 1)?;
            let k = numbers(parts[2], 1, "smooth_union radius")?[0];
            Ok(SdfExpr::SmoothUnion {
                a: Box::new(a),
                b: Box::new(b),
                k,
            })
        }
        other => Err(format!(
            "unknown SDF operator `{other}` (expected circle, box, union, subtract, intersect, smooth_union)"
        )),
    }
}

/// Split `name(args)` into its identifier and the raw argument text.
fn split_call(source: &str) -> Result<(&str, &str), String> {
    let open = source
        .find('(')
        .ok_or_else(|| format!("expected an SDF call like `circle(0, 0, 0.6)`, got {source:?}"))?;
    let close = source
        .rfind(')')
        .ok_or_else(|| format!("unclosed SDF call: {source:?}"))?;
    if close < open || !source[close + 1..].trim().is_empty() {
        return Err(format!("malformed SDF call: {source:?}"));
    }
    let name = source[..open].trim();
    let valid_name = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if !valid_name {
        return Err(format!("invalid SDF operator name: {name:?}"));
    }
    Ok((name, &source[open + 1..close]))
}

/// Split on a separator that sits outside any nested parentheses.
fn top_level(args: &str, separator: char) -> Result<Vec<&str>, String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (offset, ch) in args.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| format!("unbalanced parentheses in SDF arguments: {args:?}"))?;
            }
            c if c == separator && depth == 0 => {
                parts.push(args[start..offset].trim());
                start = offset + c.len_utf8();
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("unbalanced parentheses in SDF arguments: {args:?}"));
    }
    parts.push(args[start..].trim());
    if parts.iter().any(|part| part.is_empty()) {
        return Err(format!("empty SDF argument in {args:?}"));
    }
    Ok(parts)
}

/// Parse exactly `count` finite comma-separated numbers.
fn numbers(source: &str, count: usize, context: &str) -> Result<Vec<f32>, String> {
    let parts = top_level(source, ',')?;
    if parts.len() != count {
        return Err(format!(
            "{context} expects {count} numbers, got {}",
            parts.len()
        ));
    }
    parts
        .into_iter()
        .map(|part| {
            part.parse::<f32>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| format!("invalid finite number for {context}: {part:?}"))
        })
        .collect()
}

/// Build a declared `ShaderSpec` from its wire-safe fields. The caller runs
/// `GpuEffectKind::from_shader_spec` (which validates WGSL + entrypoint) to get
/// the renderer-facing payload; this helper only checks the uniform values.
pub fn build_shader_spec(
    wgsl: &str,
    entrypoint: &str,
    floats: &BTreeMap<String, f32>,
    vectors: &BTreeMap<String, Vec<f32>>,
    builtins: &BTreeMap<String, BuiltinUniform>,
) -> Result<ShaderSpec, String> {
    let mut spec = ShaderSpec::new(wgsl, entrypoint);
    for (name, value) in floats {
        if !value.is_finite() {
            return Err(format!("uniform `{name}` must be finite"));
        }
        spec = spec.with_uniform(
            name.clone(),
            UniformBinding::state(UniformValue::Float(*value)),
        );
    }
    for (name, values) in vectors {
        if !(2..=4).contains(&values.len()) || values.iter().any(|value| !value.is_finite()) {
            return Err(format!(
                "uniform `{name}` expects 2..=4 finite components, got {}",
                values.len()
            ));
        }
        let value = match values.as_slice() {
            [a, b] => UniformValue::Vec2([*a, *b]),
            [a, b, c] => UniformValue::Vec3([*a, *b, *c]),
            [a, b, c, d] => UniformValue::Vec4([*a, *b, *c, *d]),
            _ => return Err(format!("uniform `{name}` has an unsupported shape")),
        };
        spec = spec.with_uniform(name.clone(), UniformBinding::state(value));
    }
    for (name, builtin) in builtins {
        spec = spec.with_uniform(name.clone(), UniformBinding::builtin(*builtin));
    }
    Ok(spec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sdf::sdf_expr_at;

    #[test]
    fn sdf_expression_parses_shapes_and_booleans() {
        let circle = parse_sdf_expr("circle(0, 0, 0.6)").expect("circle parses");
        assert!(sdf_expr_at(&circle, 0.0, 0.0) < 0.0);
        assert!(sdf_expr_at(&circle, 0.9, 0.0) > 0.0);

        let merged = parse_sdf_expr("union(circle(-0.4, 0, 0.5), box(0.4, 0, 0.3, 0.3))")
            .expect("boolean parses");
        assert!(sdf_expr_at(&merged, -0.4, 0.0) < 0.0);
        assert!(sdf_expr_at(&merged, 0.4, 0.0) < 0.0);

        let smooth = parse_sdf_expr("smooth_union(circle(-0.4, 0, 0.5), circle(0.4, 0, 0.5), 0.4)")
            .expect("smooth union parses");
        assert!(matches!(smooth, SdfExpr::SmoothUnion { .. }));
    }

    #[test]
    fn sdf_expression_rejects_bad_input() {
        assert!(parse_sdf_expr("circle(0, 0)").is_err());
        assert!(parse_sdf_expr("nope(0)").is_err());
        assert!(parse_sdf_expr("union(circle(0,0,0.5)").is_err());
        assert!(parse_sdf_expr("circle(0, NaN, 0.5)").is_err());
    }

    #[test]
    fn sdf_expression_bounds_byte_length_and_nesting_depth() {
        let oversized = format!("circle(0, 0, {})", "0".repeat(9000));
        assert!(parse_sdf_expr(&oversized).is_err());

        let mut nested = "circle(0, 0, 0.5)".to_owned();
        for _ in 0..200 {
            nested = format!("union({nested}, circle(0, 0, 0.5))");
        }
        let error = parse_sdf_expr(&nested).unwrap_err();
        assert!(error.contains("nesting limit"), "{error}");

        let mut allowed = "circle(0, 0, 0.5)".to_owned();
        for _ in 0..10 {
            allowed = format!("union({allowed}, circle(0, 0, 0.5))");
        }
        assert!(parse_sdf_expr(&allowed).is_ok());
    }

    #[test]
    fn shader_uniforms_are_typed_and_validated() {
        let mut floats = BTreeMap::new();
        floats.insert("u_amp".to_owned(), 0.9f32);
        let mut vectors = BTreeMap::new();
        vectors.insert("u_tint".to_owned(), vec![0.2, 0.6, 1.0]);
        let mut builtins = BTreeMap::new();
        builtins.insert("u_time".to_owned(), BuiltinUniform::Time);
        let spec = build_shader_spec(
            "@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }",
            "main",
            &floats,
            &vectors,
            &builtins,
        )
        .expect("shader spec builds");
        spec.validate().expect("spec validates");

        vectors.insert("u_bad".to_owned(), vec![1.0]);
        assert!(build_shader_spec("", "main", &floats, &vectors, &builtins).is_err());
    }
}
