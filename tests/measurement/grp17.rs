use super::*;

use ame_ui::lang::{AmeRuntime, Value};
use ame_ui::testing::compare_snapshots;

/// REQ-437: the material's intensity is bound to `pulse`, so changing the
/// binding must change the pixels painted for the surface. `mesh_gradient` is
/// used with `drift: 0` so the only changing input between the two captures is
/// the resolved intensity (no animation-clock noise).
const SOURCE: &str = r#"
app DynamicMaterialProbe {
  window { title: "DynamicMaterialProbe" size: 260, 180 min_size: 260, 180 }
  theme dark;
  bind pulse: Float = 0.0

  material PulseMesh {
    kind: mesh_gradient
    intensity: 100
    drift: 0
    radius: 8
  }

  view {
    Card {
      Text("pulse")
    }
    .material_dynamic(PulseMesh, intensity: pulse)
    .frame(width: 200, height: 120)
  }
}
"#;

fn build() -> UiTestHarness<Preview> {
    let runtime: AmeRuntime =
        compile("req437_dynamic_material.ame", SOURCE).expect("source compiles");
    UiTestHarness::new(
        Preview(runtime),
        Viewport {
            width: 260,
            height: 180,
        },
    )
    .expect("harness builds")
}

fn material_intensities(node: &ViewNode, out: &mut Vec<f32>) {
    if let ViewKind::Material { spec } = &node.kind {
        out.push(spec.intensity);
    }
    for child in &node.children {
        material_intensities(child, out);
    }
}

/// PIN (REQ-437): a binding change must repaint the material surface, which is
/// observable as changed pixels between two offscreen frames. The baseline
/// (pulse = 0) is captured first; only the binding value changes before the
/// second capture. If lowering ever ignores the bound expression, both frames
/// are byte-identical and this assertion fails.
#[test]
fn req437_binding_change_alters_material_pixels() {
    let mut harness = build();
    let dim = harness.capture_snapshot();

    harness
        .app_mut()
        .0
        .set_binding("pulse", Value::Float(1.0))
        .expect("pulse binding updates");
    harness.refresh().expect("rebuild after binding change");
    let bright = harness.capture_snapshot();

    if let (Ok(dim), Ok(bright)) = (dim, bright) {
        let diff = compare_snapshots(&dim, &bright, 0).expect("snapshot statistics");
        assert!(
            diff.changed_pixels > 500,
            "changing the material intensity binding must change painted pixels: \
             changed={} total={} ratio={:.4}",
            diff.changed_pixels,
            diff.total_pixels,
            diff.changed_ratio
        );
        let bounds = diff
            .bounds
            .expect("changed-pixel bounds when the intensity changes");
        assert!(
            bounds[2] >= 80 && bounds[3] >= 60,
            "changed pixels should cover the material surface: {bounds:?}"
        );
    }
    // Without a wgpu adapter the pixel assertion above is skipped, but the
    // lowered spec must still track the binding on every host.
    let mut intensities = Vec::new();
    material_intensities(&harness.tree().root, &mut intensities);
    assert_eq!(
        intensities,
        vec![1.0],
        "lowered material spec should carry the latest binding value"
    );
}
