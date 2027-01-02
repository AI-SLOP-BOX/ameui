use std::path::Path;
use std::process::Command;

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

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

#[test]
fn amec_check_accepts_utf8_bom() {
    let dir = std::env::temp_dir().join(format!("amec_bom_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("bom.ame");
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(
        b"app BomProbe {\n  window { title: \"BOM\" size: 400, 200 min_size: 200, 120 }\n  view { Text(\"ok\") }\n}\n",
    );
    std::fs::write(&file, bytes).expect("bom fixture written");

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .args(["check", file.to_str().unwrap()])
        .output()
        .expect("amec check runs");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn amec_measure_output_quiet_suppresses_stdout() {
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args(["measure", "examples/action_const.ame", "--output", "quiet"])
        .output()
        .expect("amec measure runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stdout.is_empty(),
        "expected empty stdout with --output quiet, got: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn amec_build_rust_emits_valid_scroll_table_and_window_config() {
    let dir = std::env::temp_dir().join(format!("amec_aot_fix_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let table_rs = dir.join("table.rs");
    let out_table = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/table.ame",
            "--target",
            "rust",
            "-o",
            table_rs.to_str().unwrap(),
        ])
        .output()
        .expect("amec build table.ame");
    assert!(
        out_table.status.success(),
        "{}",
        String::from_utf8_lossy(&out_table.stderr)
    );
    let table_src = std::fs::read_to_string(&table_rs).expect("read table.rs");
    assert!(
        table_src.contains(".to_owned())"),
        "expected Option<String> .to_owned() in table_sort_binding: {table_src}"
    );

    let scroll_rs = dir.join("scroll.rs");
    let out_scroll = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/chat_scroll.ame",
            "--target",
            "rust",
            "-o",
            scroll_rs.to_str().unwrap(),
        ])
        .output()
        .expect("amec build chat_scroll.ame");
    assert!(
        out_scroll.status.success(),
        "{}",
        String::from_utf8_lossy(&out_scroll.stderr)
    );
    let scroll_src = std::fs::read_to_string(&scroll_rs).expect("read scroll.rs");
    assert!(
        !scroll_src.contains("auto_height:"),
        "ScrollView AOT must not emit removed auto_height field"
    );

    let app_dir = dir.join("emit_app");
    let out_app = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args([
            "build",
            "examples/action_const.ame",
            "--target",
            "rust",
            "--emit-app",
            app_dir.to_str().unwrap(),
        ])
        .output()
        .expect("amec build --emit-app");
    assert!(
        out_app.status.success(),
        "{}",
        String::from_utf8_lossy(&out_app.stderr)
    );
    let main_rs = std::fs::read_to_string(app_dir.join("src/main.rs")).expect("read main.rs");
    assert!(
        main_rs.contains("..ame_ui::app::WindowConfig::default()"),
        "emit-app WindowConfig must include ..WindowConfig::default()"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
