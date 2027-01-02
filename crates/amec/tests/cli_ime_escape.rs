//! REQ-547: headless CLI assertions for IME canvas bounds and Escape delivery.

use std::path::Path;
use std::process::Command;

#[test]
fn amec_measure_asserts_ime_canvas_bounds_and_escape_delivery() {
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args([
            "measure",
            "tests/fixtures/repro/ime_focus_repro.ame",
            "--type",
            "Search...=x",
            "--assert-ime-in-canvas",
            "*",
            "--assert-escape-delivery",
            "true",
        ])
        .output()
        .expect("amec measure runs");
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        output.status.success(),
        "REQ-547 CLI assertions must pass: {stderr}\n{stdout}"
    );
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("measure prints JSON");
    let assertions = report["ime_cursor_area_assertions"]
        .as_array()
        .expect("IME/focus assertions are reported");
    assert!(
        assertions
            .iter()
            .any(|item| item["kind"] == "ime_within_canvas" && item["passed"] == true),
        "canvas boundary assertion must pass: {assertions:?}"
    );
    assert!(
        assertions
            .iter()
            .any(|item| item["kind"] == "escape_delivery" && item["passed"] == true),
        "Escape delivery assertion must pass: {assertions:?}"
    );
}
