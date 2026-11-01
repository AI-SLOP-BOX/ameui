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
