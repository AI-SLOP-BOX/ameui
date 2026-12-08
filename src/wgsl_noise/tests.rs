use super::*;
use std::collections::BTreeSet;

/// PIN (REQ-453): the full prelude carries the marker and a `fn <name>(`
/// marker for every catalog entry. Deleting a function or renaming one
/// breaks this pin.
#[test]
fn full_prelude_contains_every_catalog_function() {
    let source = wgsl_prelude();
    assert!(
        source.contains(PRELUDE_MARKER),
        "emitted prelude must carry its marker"
    );
    for function in catalog() {
        let marker = format!("fn {}(", function.name);
        assert!(
            source.contains(&marker),
            "missing WGSL function marker `{marker}` for {:?}",
            function.key
        );
        assert!(
            !function.summary.is_empty(),
            "every catalog entry needs a summary"
        );
    }
    assert_eq!(
        source,
        wgsl_prelude(),
        "emission must be deterministic and byte-identical"
    );
}

/// PIN (REQ-453): opt-in really opts out — selecting `blue_noise` alone
/// omits unrelated helpers, while selecting `fbm` pulls in exactly its
/// transitive dependencies (`hash21`, `value_noise2d`) and no more.
#[test]
fn opt_in_prelude_emits_only_requested_functions() {
    let blue_only = wgsl_prelude_for(&[NoiseFn::BlueNoise]);
    assert!(blue_only.contains("fn blue_noise("));
    assert!(!blue_only.contains("fn hash21("));
    assert!(!blue_only.contains("fn simplex2d("));
    assert!(!blue_only.contains("fn fbm("));

    let fbm_only = wgsl_prelude_for(&[NoiseFn::Fbm]);
    assert!(fbm_only.contains("fn fbm("));
    assert!(fbm_only.contains("fn value_noise2d("));
    assert!(fbm_only.contains("fn hash21("));
    assert!(!fbm_only.contains("fn simplex2d("));
    assert!(!fbm_only.contains("fn blue_noise("));
    assert!(fbm_only.contains(PRELUDE_MARKER));
}

/// PIN (REQ-453): a minimal shader calling every generated function is
/// structurally valid WGSL by the existing `REQ-427` validator (balanced
/// delimiters + an entry point). This does NOT claim naga/GPU compilation.
#[test]
fn generated_prelude_is_structurally_valid_wgsl() {
    let mut source = wgsl_prelude();
    source.push_str(
        r#"
@fragment
fn main() -> @location(0) vec4<f32> {
let p = vec2<f32>(0.3, 0.7);
let a = hash21(p);
let b = value_noise2d(p);
let c = simplex2d(p);
let d = fbm(p);
let e = voronoi(p);
let f = blue_noise(p);
return vec4<f32>(a, b, c, d + e + f);
}
"#,
    );
    assert!(
        crate::wgsl_check::validate_wgsl(&source).is_ok(),
        "generated noise prelude + shader must be structurally valid: {:?}",
        crate::wgsl_check::validate_wgsl(&source)
    );
}

/// PIN (REQ-453): the full emitted prelude plus a minimal fragment entry
/// point is accepted by naga's real WGSL frontend (`front::wgsl::parse_str`).
/// This is the completion condition for REQ-453: the generated WGSL is not
/// merely structurally balanced, it parses into a naga `Module` with no
/// errors. It is still *parse* validation only — it does not run naga's
/// full `valid::Validator`, bind uniforms, or compile/execute on a GPU.
#[test]
fn generated_prelude_parses_with_naga() {
    let mut source = wgsl_prelude_for(&NoiseFn::ALL);
    source.push_str(
        r#"
@fragment
fn main() -> @location(0) vec4<f32> {
let p = vec2<f32>(0.3, 0.7);
let a = hash21(p);
let b = value_noise2d(p);
let c = simplex2d(p);
let d = fbm(p);
let e = voronoi(p);
let f = blue_noise(p);
return vec4<f32>(a, b, c, d + e + f);
}
"#,
    );

    match naga::front::wgsl::parse_str(&source) {
        Ok(module) => {
            // Sanity-check that the parser actually consumed the catalog
            // helpers we emitted, not just the entry point.
            assert!(
                module.functions.len() >= catalog().len(),
                "naga parsed only {} functions; expected at least the {} catalog helpers",
                module.functions.len(),
                catalog().len()
            );
        }
        Err(error) => {
            panic!(
                "generated noise prelude must parse with naga:\n{}",
                error.emit_to_string(&source)
            );
        }
    }
}

/// PIN (REQ-453): every CPU reference is finite, stays in `[0, 1]` and
/// varies across a spatial grid. Constant or out-of-range implementations
/// fail here.
#[test]
fn cpu_references_are_finite_in_range_and_vary() {
    for function in catalog() {
        let mut distinct = BTreeSet::new();
        for row in 0..12_i32 {
            for column in 0..12_i32 {
                let x = column as f32 * 0.37;
                let y = row as f32 * 0.41;
                let value = cpu_reference(function.key, x, y);
                assert!(
                    value.is_finite(),
                    "{:?} produced a non-finite value at ({x}, {y})",
                    function.key
                );
                assert!(
                    (0.0..=1.0).contains(&value),
                    "{:?} out of [0, 1]: {value} at ({x}, {y})",
                    function.key
                );
                distinct.insert(value.to_bits());
            }
        }
        assert!(
            distinct.len() >= 8,
            "{:?} must vary spatially, only {} distinct values",
            function.key,
            distinct.len()
        );
    }
}

/// PIN (REQ-453): determinism and exact zero-origin values. `hash21(0,0)`
/// and `blue_noise(0,0)` are both exactly `0.0` by construction, and the
/// same input always reproduces the same output for every catalog entry.
#[test]
fn cpu_references_are_deterministic_with_pinned_origins() {
    assert_eq!(hash21(0.0, 0.0), 0.0);
    assert_eq!(blue_noise(0.0, 0.0), 0.0);
    for function in catalog() {
        for (x, y) in [(0.25_f32, 0.75_f32), (-3.2, 8.4), (11.125, -6.5)] {
            assert_eq!(
                cpu_reference(function.key, x, y),
                cpu_reference(function.key, x, y),
                "{:?} not deterministic at ({x}, {y})",
                function.key
            );
        }
    }
}

/// PIN (REQ-453): degenerate (non-finite / huge) inputs are finite-safe
/// for every entry. A NaN leak from any helper breaks this pin.
#[test]
fn cpu_references_handle_degenerate_inputs() {
    let inputs = [
        (f32::NAN, 0.0),
        (0.0, f32::NAN),
        (f32::INFINITY, 1.0),
        (1.0, f32::NEG_INFINITY),
        (1.0e30, -1.0e30),
    ];
    for function in catalog() {
        for (x, y) in inputs {
            let value = cpu_reference(function.key, x, y);
            assert!(value.is_finite(), "{:?} leaked a non-finite", function.key);
            assert!((0.0..=1.0).contains(&value));
        }
    }
}

/// PIN (REQ-453): `fbm` really sums octaves — zero is neutral, adding
/// octaves changes the sample, and absurd counts hit the cap so the result
/// stays bounded and cheap.
#[test]
fn cpu_fbm_combines_octaves() {
    let (x, y) = (0.31_f32, 0.67_f32);
    assert_eq!(fbm(x, y, 0), 0.0);
    let one = fbm(x, y, 1);
    let many = fbm(x, y, DEFAULT_OCTAVES);
    assert!(
        (one - many).abs() > 1e-5,
        "octaves must affect the fbm result"
    );
    assert_eq!(fbm(x, y, u32::MAX), fbm(x, y, MAX_OCTAVES));
    for octaves in [1_u32, 2, 4, 8, 16] {
        let value = fbm(x, y, octaves);
        assert!(value.is_finite() && (0.0..=1.0).contains(&value));
    }
}
