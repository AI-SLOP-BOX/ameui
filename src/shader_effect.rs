//! REQ-427: declarative custom WGSL shader + uniform bindings in `.ame`.
//!
//! This is the **pure declaration/lowering slice**. A [`ShaderSpec`] is the
//! data a `.ame` `shader Name { wgsl: "...", uniforms: ... }` declaration
//! describes: raw WGSL source, an entry function name, and a map of uniform
//! bindings (built-ins `time` / `resolution` / `pointer` plus arbitrary `Float`
//! / `Vec2` state bindings). [`ShaderSpec::lower_to_node`] validates that
//! declaration and produces a [`ShaderEffectNode`] — the renderer-facing form
//! that carries the WGSL source and the sorted uniform names/values.
//!
//! Scope / residual (stated honestly):
//! - This module is intentionally pure and headless. It does **not** compile
//!   WGSL with `naga`/`wgpu`, bind real GPU resources, or execute on a device.
//!   The strongest guarantee here is the structural check in
//!   [`crate::wgsl_check::validate_wgsl`]; passing it does not mean the shader
//!   compiles.
//! - The `.ame` parser/lowering, `amec check` diagnostic wiring, the
//!   `View::ShaderEffect` view-node variant, and the `wgpu`/`vello` paint pass
//!   are still pending. Adding a real `View` variant would require editing
//!   `view.rs` / `view/builder.rs` and the renderer, which are outside this
//!   module's ownership; [`ShaderEffectNode`] is the payload that variant will
//!   carry, so the lowering contract is pinned here today.
#![allow(dead_code)] // declaration/lowering slice; the DSL + renderer consume it later

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::wgsl_check::validate_wgsl;

/// Names of the renderer-supplied built-in uniforms (REQ-427).
pub mod builtin {
    pub const TIME: &str = "time";
    pub const RESOLUTION: &str = "resolution";
    pub const POINTER: &str = "pointer";
    /// All built-in names, in declaration order.
    pub const ALL: [&str; 3] = [TIME, RESOLUTION, POINTER];
}

/// WGSL scalar/vector type of a uniform slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum UniformType {
    Float,
    Vec2,
    Vec3,
    Vec4,
    Int,
}

impl UniformType {
    /// Canonical WGSL type spelling, exposed so a renderer can size the slot.
    pub fn as_wgsl(self) -> &'static str {
        match self {
            Self::Float => "f32",
            Self::Vec2 => "vec2<f32>",
            Self::Vec3 => "vec3<f32>",
            Self::Vec4 => "vec4<f32>",
            Self::Int => "i32",
        }
    }
}

/// The renderer-supplied built-ins, with their canonical WGSL types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BuiltinUniform {
    Time,
    Resolution,
    Pointer,
}

impl BuiltinUniform {
    /// Recognize a built-in by its `.ame` uniform name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            builtin::TIME => Some(Self::Time),
            builtin::RESOLUTION => Some(Self::Resolution),
            builtin::POINTER => Some(Self::Pointer),
            _ => None,
        }
    }

    /// The `.ame` name of this built-in.
    pub fn name(self) -> &'static str {
        match self {
            Self::Time => builtin::TIME,
            Self::Resolution => builtin::RESOLUTION,
            Self::Pointer => builtin::POINTER,
        }
    }

    /// Fixed WGSL type of this built-in (`time` is `f32`, the rest are `vec2`).
    pub fn ty(self) -> UniformType {
        match self {
            Self::Time => UniformType::Float,
            Self::Resolution | Self::Pointer => UniformType::Vec2,
        }
    }
}

/// A concrete uniform value captured by a `.ame` state binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UniformValue {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    Int(i32),
}

impl UniformValue {
    /// WGSL type implied by the value's shape.
    pub fn ty(&self) -> UniformType {
        match self {
            Self::Float(_) => UniformType::Float,
            Self::Vec2(_) => UniformType::Vec2,
            Self::Vec3(_) => UniformType::Vec3,
            Self::Vec4(_) => UniformType::Vec4,
            Self::Int(_) => UniformType::Int,
        }
    }

    /// Whether every float component is finite.
    pub fn is_finite(&self) -> bool {
        match self {
            Self::Float(v) => v.is_finite(),
            Self::Vec2(v) => v.iter().all(|c| c.is_finite()),
            Self::Vec3(v) => v.iter().all(|c| c.is_finite()),
            Self::Vec4(v) => v.iter().all(|c| c.is_finite()),
            Self::Int(_) => true,
        }
    }
}

/// Where a declared uniform's value comes from at render time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UniformSource {
    /// Refreshed every frame by the renderer (`time`, `resolution`, `pointer`).
    Builtin(BuiltinUniform),
    /// A `.ame` `Float` / `Vec2` (or other) state value captured at declaration.
    State(UniformValue),
}

/// One declared uniform binding: its declared type and its value source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UniformBinding {
    pub ty: UniformType,
    pub source: UniformSource,
}

impl UniformBinding {
    /// Bind a concrete captured state value (type derived from the value).
    pub fn state(value: UniformValue) -> Self {
        Self {
            ty: value.ty(),
            source: UniformSource::State(value),
        }
    }

    /// Bind a renderer-refreshed built-in (type derived from the built-in).
    pub fn builtin(builtin: BuiltinUniform) -> Self {
        Self {
            ty: builtin.ty(),
            source: UniformSource::Builtin(builtin),
        }
    }
}

/// A declarative custom shader, as written in a `.ame` shader block.
///
/// `uniforms` is keyed by WGSL identifier. Insertion order is intentionally
/// irrelevant: [`ShaderSpec::lower_to_node`] emits uniforms in stable name
/// order so the renderer sees a deterministic binding layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderSpec {
    /// Raw WGSL source, preserved byte-for-byte through lowering.
    pub source: String,
    /// Name of the entry function (`@fragment fn <entrypoint>` / `@compute ...`).
    pub entrypoint: String,
    /// Uniform declarations keyed by WGSL identifier.
    pub uniforms: HashMap<String, UniformBinding>,
}

impl ShaderSpec {
    /// Build a spec with no uniforms.
    pub fn new(source: impl Into<String>, entrypoint: impl Into<String>) -> Self {
        Self {
            source: source.into(),
            entrypoint: entrypoint.into(),
            uniforms: HashMap::new(),
        }
    }

    /// Add or replace one uniform binding by name.
    pub fn with_uniform(mut self, name: impl Into<String>, binding: UniformBinding) -> Self {
        self.uniforms.insert(name.into(), binding);
        self
    }

    /// Validate the declaration (shared WGSL check + spec-level checks).
    pub fn validate(&self) -> Result<(), String> {
        // 1. The existing pinned structural validator is the single source of
        //    truth for WGSL source validity; propagate its diagnostic verbatim.
        validate_wgsl(&self.source)?;

        // 2. The entrypoint must be a valid identifier actually declared in the
        //    source, so the renderer never binds a function that does not exist.
        if !is_identifier(&self.entrypoint) {
            return Err(format!(
                "invalid shader entrypoint identifier: {:?}",
                self.entrypoint
            ));
        }
        if !declares_function(&self.source, &self.entrypoint) {
            return Err(format!(
                "shader entrypoint `{}` is not declared as `fn {}` in the WGSL source",
                self.entrypoint, self.entrypoint
            ));
        }

        // 3. Uniform names and their declared type/value/source must agree.
        for (name, binding) in &self.uniforms {
            if !is_identifier(name) {
                return Err(format!("invalid uniform identifier: {name:?}"));
            }
            match &binding.source {
                UniformSource::State(value) => {
                    if binding.ty != value.ty() {
                        return Err(format!(
                            "uniform `{name}` declares type {:?} but its value is {:?}",
                            binding.ty,
                            value.ty()
                        ));
                    }
                    if !value.is_finite() {
                        return Err(format!("uniform `{name}` has a non-finite value"));
                    }
                }
                UniformSource::Builtin(builtin) => {
                    if binding.ty != builtin.ty() {
                        return Err(format!(
                            "uniform `{name}` declares type {:?} but built-in `{}` requires {:?}",
                            binding.ty,
                            builtin.name(),
                            builtin.ty()
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    /// Validate and lower this spec into the renderer-facing view-node payload.
    ///
    /// The WGSL source is preserved byte-for-byte and uniforms are emitted in
    /// ascending name order regardless of the input map's iteration order.
    pub fn lower_to_node(&self) -> Result<ShaderEffectNode, String> {
        self.validate()?;
        let mut uniforms: Vec<ExposedUniform> = self
            .uniforms
            .iter()
            .map(|(name, binding)| ExposedUniform {
                name: name.clone(),
                ty: binding.ty,
                source: binding.source.clone(),
            })
            .collect();
        uniforms.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(ShaderEffectNode {
            source: self.source.clone(),
            entrypoint: self.entrypoint.clone(),
            uniforms,
        })
    }
}

/// One uniform as exposed to the renderer after lowering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExposedUniform {
    pub name: String,
    pub ty: UniformType,
    pub source: UniformSource,
}

/// The renderer-facing payload of the (pending) `View::ShaderEffect` node.
///
/// This is the "lowered view node" form pinned by the tests: it carries the
/// WGSL source and the uniform names/types the renderer binds by name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShaderEffectNode {
    pub source: String,
    pub entrypoint: String,
    /// Uniforms in ascending name order for a deterministic binding layout.
    pub uniforms: Vec<ExposedUniform>,
}

impl ShaderEffectNode {
    /// Raw WGSL source, byte-for-byte as declared in the `.ame` shader block.
    pub fn wgsl_source(&self) -> &str {
        &self.source
    }

    /// Uniform names in stable, sorted order — what the renderer binds by name.
    pub fn uniform_names(&self) -> impl Iterator<Item = &str> {
        self.uniforms.iter().map(|u| u.name.as_str())
    }

    /// Look up one exposed uniform binding by name.
    pub fn uniform(&self, name: &str) -> Option<&ExposedUniform> {
        self.uniforms.iter().find(|u| u.name == name)
    }
}

/// Whether `s` is a WGSL-style identifier (`[A-Za-z_][A-Za-z0-9_]*`).
fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Whether `source` declares `fn <name>` as a whole identifier token.
fn declares_function(source: &str, name: &str) -> bool {
    let bytes = source.as_bytes();
    let needle = b"fn";
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !bytes[i - 1].is_ascii_alphanumeric() && bytes[i - 1] != b'_';
            let after = i + needle.len();
            let after_ok = bytes
                .get(after)
                .is_none_or(|b| !b.is_ascii_alphanumeric() && *b != b'_');
            if before_ok && after_ok {
                let mut j = after;
                while bytes.get(j).is_some_and(|b| b.is_ascii_whitespace()) {
                    j += 1;
                }
                let start = j;
                while bytes
                    .get(j)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
                {
                    j += 1;
                }
                if &source[start..j] == name {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Multi-line source with a comment marker, a stage attribute, an entry
    /// function with arguments, and two declared state uniforms. The comment
    /// and newlines make byte-for-byte preservation a discriminating check.
    const WGSL: &str = r#"// REQ-427 discriminating shader source
@group(0) @binding(0) var<uniform> u_amp: f32;
@group(0) @binding(1) var<uniform> u_tint: vec3<f32>;

@fragment
fn main(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let d = length(uv - vec2<f32>(0.5, 0.5));
    let glow = u_amp * exp(-d * d);
    return vec4<f32>(u_tint * glow, 1.0);
}
"#;

    fn sample_spec() -> ShaderSpec {
        // Deliberately inserted in scrambled order: lowering must sort by name.
        ShaderSpec::new(WGSL, "main")
            .with_uniform(
                "u_tint",
                UniformBinding::state(UniformValue::Vec3([0.2, 0.6, 1.0])),
            )
            .with_uniform("time", UniformBinding::builtin(BuiltinUniform::Time))
            .with_uniform("u_amp", UniformBinding::state(UniformValue::Float(0.75)))
            .with_uniform("pointer", UniformBinding::builtin(BuiltinUniform::Pointer))
            .with_uniform(
                "resolution",
                UniformBinding::builtin(BuiltinUniform::Resolution),
            )
    }

    /// PIN (REQ-427): a declared spec survives serialization and lowering into
    /// the renderer-facing node with its WGSL source and uniform names intact.
    /// A lowering that truncates the source, drops uniforms, or emits them in
    /// insertion/map order fails this pin.
    #[test]
    fn pin_spec_lowers_to_node_preserving_source_and_uniform_names() {
        let spec = sample_spec();

        // The declared form itself is serializable (`.ame` tree payload).
        let spec_json = serde_json::to_string(&spec).expect("serialize spec");
        let restored: ShaderSpec = serde_json::from_str(&spec_json).expect("deserialize spec");
        assert_eq!(restored, spec, "spec must round-trip through the wire form");

        let node = restored.lower_to_node().expect("a valid spec must lower");

        // WGSL source is preserved byte-for-byte (comment and newlines included).
        assert_eq!(node.wgsl_source(), WGSL);
        assert_eq!(node.entrypoint, "main");

        // Uniform names are stable and sorted, independent of HashMap iteration.
        let names: Vec<&str> = node.uniform_names().collect();
        assert_eq!(
            names,
            vec!["pointer", "resolution", "time", "u_amp", "u_tint"]
        );

        // The renderer can read each type and value source by name.
        assert_eq!(node.uniform("time").unwrap().ty, UniformType::Float);
        assert_eq!(node.uniform("resolution").unwrap().ty, UniformType::Vec2);
        assert_eq!(node.uniform("pointer").unwrap().ty, UniformType::Vec2);
        assert_eq!(
            node.uniform("u_amp").unwrap().source,
            UniformSource::State(UniformValue::Float(0.75))
        );
        assert_eq!(
            node.uniform("u_tint").unwrap().source,
            UniformSource::State(UniformValue::Vec3([0.2, 0.6, 1.0]))
        );

        // The lowered/exposed form is itself serializable for the renderer.
        let exposed_json = serde_json::to_string(&node).expect("serialize node");
        assert!(
            exposed_json.contains("REQ-427 discriminating shader source"),
            "exposed JSON must carry the WGSL source: {exposed_json}"
        );
        for name in ["pointer", "resolution", "time", "u_amp", "u_tint"] {
            assert!(
                exposed_json.contains(name),
                "exposed JSON must carry uniform `{name}`: {exposed_json}"
            );
        }
        let round: ShaderEffectNode =
            serde_json::from_str(&exposed_json).expect("deserialize node");
        assert_eq!(round, node, "lowered node must round-trip through JSON");
    }

    /// PIN (REQ-427): invalid WGSL is rejected by the *shared* validator — the
    /// diagnostic is byte-identical to `validate_wgsl`'s, so substituting a
    /// different validator (or skipping it) fails this pin.
    #[test]
    fn pin_invalid_wgsl_is_rejected_by_shared_validator() {
        let bad = "@fragment fn main() { return; "; // unclosed brace
        let expected = validate_wgsl(bad).expect_err("source is invalid");
        let err = ShaderSpec::new(bad, "main")
            .lower_to_node()
            .expect_err("lowering must reject invalid WGSL");
        assert_eq!(err, expected);
        assert!(
            err.contains("brace"),
            "diagnostic should name the brace: {err}"
        );
    }

    /// PIN (REQ-427): a uniform whose declared type disagrees with its value is
    /// rejected with a diagnostic naming the offending uniform.
    #[test]
    fn pin_uniform_type_value_mismatch_rejected() {
        let spec = ShaderSpec::new(WGSL, "main").with_uniform(
            "u_amp",
            UniformBinding {
                ty: UniformType::Float,
                source: UniformSource::State(UniformValue::Vec2([0.0, 0.0])),
            },
        );
        let err = spec.lower_to_node().expect_err("mismatch must be rejected");
        assert!(
            err.contains("u_amp") && err.contains("type"),
            "diagnostic should name the uniform and the type mismatch: {err}"
        );
    }

    /// PIN (REQ-427): an entrypoint not present in the source is rejected.
    #[test]
    fn pin_entrypoint_must_be_declared_in_source() {
        let err = ShaderSpec::new(WGSL, "fs_main")
            .lower_to_node()
            .expect_err("undeclared entrypoint must be rejected");
        assert!(
            err.contains("fs_main") && err.contains("fn fs_main"),
            "diagnostic should name the missing declaration: {err}"
        );
    }

    /// PIN (REQ-427): built-in names map to their fixed renderer types, so the
    /// renderer allocates the right slot (`time` f32, others vec2).
    #[test]
    fn pin_builtin_names_and_types() {
        assert_eq!(
            BuiltinUniform::from_name("time"),
            Some(BuiltinUniform::Time)
        );
        assert_eq!(
            BuiltinUniform::from_name("resolution"),
            Some(BuiltinUniform::Resolution)
        );
        assert_eq!(
            BuiltinUniform::from_name("pointer"),
            Some(BuiltinUniform::Pointer)
        );
        assert_eq!(BuiltinUniform::from_name("u_amp"), None);
        assert_eq!(BuiltinUniform::Time.ty(), UniformType::Float);
        assert_eq!(BuiltinUniform::Resolution.ty(), UniformType::Vec2);
        assert_eq!(BuiltinUniform::Pointer.ty(), UniformType::Vec2);
        assert_eq!(UniformType::Vec3.as_wgsl(), "vec3<f32>");
    }

    /// PIN (REQ-427): a non-finite captured value and an invalid identifier are
    /// both rejected before a node can be produced.
    #[test]
    fn pin_non_finite_value_and_bad_identifier_rejected() {
        let nan = ShaderSpec::new(WGSL, "main").with_uniform(
            "u_amp",
            UniformBinding::state(UniformValue::Float(f32::NAN)),
        );
        assert!(
            nan.lower_to_node()
                .expect_err("NaN value must be rejected")
                .contains("non-finite")
        );

        let bad_name = ShaderSpec::new(WGSL, "main")
            .with_uniform("1bad", UniformBinding::state(UniformValue::Float(1.0)));
        assert!(
            bad_name
                .lower_to_node()
                .expect_err("invalid identifier must be rejected")
                .contains("identifier")
        );
    }
}
