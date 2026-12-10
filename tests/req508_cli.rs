//! REQ-508 discriminating pins: `amec build --minimal` must emit a build
//! manifest recording opt-level = "z", LTO, symbol stripping, unused-asset
//! exclusion and a `wasm-opt -Oz` post-pass, while a plain build must emit
//! ordinary release settings instead. Each pin fails if either the CLI flag
//! wiring or the emitted profile values are removed.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::Value;

const SOURCE: &str = r#"app MinimalBundleProfileBase {
  window { title: "Minimal" size: 480, 320 min_size: 240, 160 }
  view {
    VStack(spacing: 8) {
      Text("minimal profile smoke")
    }
  }
}
"#;

fn workspace(tag: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("amec-req508-{tag}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("app.ame"), SOURCE).unwrap();
    dir
}

fn run_build(dir: &PathBuf, extra: &[&str]) -> Output {
    let mut args = vec!["build", "--target", "rust", "app.ame", "-o", "app.rs"];
    args.extend_from_slice(extra);
    Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("amec build runs")
}

fn assert_success(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn read_manifest(dir: &Path, file_name: &str) -> Value {
    let text = std::fs::read_to_string(dir.join(file_name))
        .unwrap_or_else(|error| panic!("{file_name} was not written: {error}"));
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("manifest must be valid JSON: {error}\ntext: {text}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("manifest list field must be an array")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The positive pin: `--minimal --platform wasm32` records every size setting
/// named in REQ-508, including the wasm-opt -Oz post-pass.
#[test]
fn req508_minimal_manifest_carries_size_profile() {
    let dir = workspace("minimal");
    let output = run_build(
        &dir,
        &[
            "--minimal",
            "--platform",
            "wasm32",
            "--manifest",
            "minimal.json",
        ],
    );
    assert_success(&output, "amec build --minimal");

    // Smoke: the build itself still emits the static-view slice.
    let code = std::fs::read_to_string(dir.join("app.rs")).expect("app.rs was written");
    assert!(code.contains("static_view"), "static slice: {code}");

    let manifest = read_manifest(&dir, "minimal.json");
    assert_eq!(manifest["request"], "REQ-508");
    assert_eq!(manifest["app_name"], "MinimalBundleProfileBase");
    assert_eq!(manifest["profile"], "minimal", "manifest: {manifest}");
    assert_eq!(manifest["minimal"], true);
    assert_eq!(manifest["platform"], "wasm32");
    assert_eq!(manifest["opt_level"], "z", "manifest: {manifest}");
    assert_eq!(manifest["lto"], true, "manifest: {manifest}");
    assert_eq!(manifest["strip"], true, "manifest: {manifest}");
    assert_eq!(
        manifest["exclude_unused_assets"], true,
        "manifest: {manifest}"
    );
    assert_eq!(manifest["wasm_opt"], true, "manifest: {manifest}");
    assert_eq!(manifest["wasm_opt_level"], "Oz", "manifest: {manifest}");
    assert_eq!(strings(&manifest["wasm_opt_args"]), vec!["-Oz"]);

    let cargo_flags = strings(&manifest["cargo_profile_flags"]);
    for flag in ["opt-level = \"z\"", "lto = true", "strip = true"] {
        assert!(
            cargo_flags.iter().any(|item| item == flag),
            "missing {flag}: {cargo_flags:?}"
        );
    }
    let rustflags = strings(&manifest["rustflags"]);
    assert!(
        rustflags.iter().any(|flag| flag.contains("opt-level=z")),
        "{rustflags:?}"
    );
    assert!(
        rustflags.iter().any(|flag| flag.contains("lto")),
        "{rustflags:?}"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

/// The negative pin: omitting `--minimal` must yield the ordinary release
/// profile, with none of the size settings above present.
#[test]
fn req508_without_minimal_manifest_keeps_release_defaults() {
    let dir = workspace("release");
    let output = run_build(
        &dir,
        &["--platform", "wasm32", "--manifest", "default.json"],
    );
    assert_success(&output, "amec build (default)");

    let manifest = read_manifest(&dir, "default.json");
    assert_eq!(manifest["profile"], "release", "manifest: {manifest}");
    assert_eq!(manifest["minimal"], false);
    assert_eq!(manifest["opt_level"], "3", "manifest: {manifest}");
    assert_eq!(manifest["lto"], false, "manifest: {manifest}");
    assert_eq!(manifest["strip"], false, "manifest: {manifest}");
    assert_eq!(
        manifest["exclude_unused_assets"], false,
        "manifest: {manifest}"
    );
    assert_eq!(manifest["wasm_opt"], false, "manifest: {manifest}");
    assert!(manifest["wasm_opt_level"].is_null(), "manifest: {manifest}");
    assert!(manifest["wasm_opt_args"].as_array().unwrap().is_empty());
    assert!(manifest["rustflags"].as_array().unwrap().is_empty());

    let cargo_flags = strings(&manifest["cargo_profile_flags"]);
    assert!(
        !cargo_flags
            .iter()
            .any(|flag| flag.contains("lto") || flag.contains("strip")),
        "default profile must not carry minimal flags: {cargo_flags:?}"
    );
    assert_ne!(manifest["opt_level"], "z", "manifest: {manifest}");

    std::fs::remove_dir_all(dir).unwrap();
}

/// A minimal native build still documents the wasm-opt -Oz post-pass in its
/// manifest, but must not claim to run it (there is no wasm artifact).
#[test]
fn req508_minimal_native_configures_wasm_opt_without_running_it() {
    let dir = workspace("native");
    let output = run_build(&dir, &["--minimal", "--manifest", "native.json"]);
    assert_success(&output, "amec build --minimal (native)");

    let manifest = read_manifest(&dir, "native.json");
    assert_eq!(manifest["platform"], "native");
    assert_eq!(manifest["profile"], "minimal");
    assert_eq!(manifest["wasm_opt"], false, "manifest: {manifest}");
    assert_eq!(manifest["wasm_opt_level"], "Oz", "manifest: {manifest}");
    assert_eq!(strings(&manifest["wasm_opt_args"]), vec!["-Oz"]);

    std::fs::remove_dir_all(dir).unwrap();
}

/// Guard against silently accepting a misspelled platform, which would make a
/// misleading manifest look like a successful minimal build.
#[test]
fn req508_unknown_platform_is_rejected() {
    let dir = workspace("bad-platform");
    let output = run_build(
        &dir,
        &["--minimal", "--platform", "esp32", "--manifest", "bad.json"],
    );
    assert!(!output.status.success(), "unknown platform must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("unsupported platform"), "stderr: {stderr}");
    assert!(
        !dir.join("bad.json").exists(),
        "no manifest on a failed build"
    );

    std::fs::remove_dir_all(dir).unwrap();
}
