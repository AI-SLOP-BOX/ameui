use std::process::Command;

#[test]
fn amec_semantic_tree_emits_role_label_enabled_and_bounds() {
    let dir = std::env::temp_dir().join(format!("amec_semantic_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("semantic.ame");
    std::fs::write(
        &file,
        r#"app SemanticProbe {
  window { title: "S" size: 400, 200 min_size: 240, 160 }
  action export;
  view { Button("Export", action: export).frame(width: 120, height: 44) }
}
"#,
    )
    .expect("fixture written");

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .args(["semantic-tree", file.to_str().unwrap(), "--scale", "2.0"])
        .output()
        .expect("amec semantic-tree runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let nodes: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    let nodes = nodes.as_array().expect("top-level array");
    let export = nodes
        .iter()
        .find(|node| node["label"] == "Export")
        .expect("Export button in semantic tree");
    assert_eq!(export["role"], "button");
    assert_eq!(export["enabled"], true);
    let bounds = export["bounds"].as_array().expect("bounds array");
    assert_eq!(bounds.len(), 4);
    assert!(
        bounds[2].as_f64().unwrap() > 0.0 && bounds[3].as_f64().unwrap() > 0.0,
        "physical bounds must be scaled and non-empty: {bounds:?}"
    );
}
