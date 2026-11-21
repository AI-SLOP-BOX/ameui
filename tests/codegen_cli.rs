use std::process::Command;

fn generate(target: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .args([
            "codegen",
            "--target",
            target,
            "examples/ame_keyed_catalog.ame",
        ])
        .output()
        .expect("amec codegen runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("generated declarations are UTF-8")
}

#[test]
fn amec_codegen_emits_record_aware_typescript_and_python() {
    let typescript = generate("typescript");
    assert!(typescript.contains("export interface CatalogEntry"));
    assert!(typescript.contains("entries: CatalogEntry[];"));

    let python = generate("python");
    assert!(python.contains("class CatalogEntry(TypedDict):"));
    assert!(python.contains("entries: list[CatalogEntry]"));
}

#[test]
fn amec_codegen_output_is_deterministic() {
    assert_eq!(generate("typescript"), generate("typescript"));
    assert_eq!(generate("python"), generate("python"));
}

#[test]
fn amec_export_assets_extracts_svg_files() {
    let temp_dir = std::env::temp_dir().join(format!("amec_export_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .args([
            "export-assets",
            "examples/test_modal.ame",
            "--output",
            temp_dir.to_str().unwrap(),
        ])
        .output()
        .expect("amec export-assets runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Successfully exported"));

    let exported = std::fs::read_dir(&temp_dir)
        .expect("temp dir exists")
        .filter_map(|e| e.ok())
        .collect::<Vec<_>>();
    assert!(!exported.is_empty(), "expected exported files in temp dir");
    let content = std::fs::read_to_string(exported[0].path()).expect("read exported file");
    assert!(content.contains("<svg"), "exported file must be SVG");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn amec_measure_sweep_width_resolves_imports() {
    // REQ-410: --sweep-width lowers multiple viewports, forcing measure to
    // re-compile the source per viewport. That path must use compile_file
    // (which expands `import`) just like the initial compile, otherwise the
    // re-compile fails with `unknown app declaration import`.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("amec-sweep-import-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let module = directory.join("sweep_sub.ame");
    let root = directory.join("sweep_main.ame");
    std::fs::write(&module, "component SweepLabel() { Text(\"Sweep\") }\n").unwrap();
    std::fs::write(
        &root,
        "import \"sweep_sub.ame\";\napp Req410 {\n  window { title: \"Req410\" size: 600, 600 min_size: 320, 120 }\n  view { SweepLabel() }\n}\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&directory)
        .args([
            "measure",
            "sweep_main.ame",
            "--sweep-width",
            "400:800:200",
            "--height",
            "600",
        ])
        .output()
        .expect("amec measure runs");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "amec measure --sweep-width with import must succeed: {stderr}"
    );
    assert!(
        !stderr.contains("unknown app declaration import"),
        "no unresolved import error: {stderr}"
    );
    std::fs::remove_dir_all(directory).unwrap();
}
