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
