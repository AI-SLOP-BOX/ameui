//! #3289: enforce the platform capability matrix against `src/platform/`.
//!
//! Every module that defines a `Noop*Backend` fallback must be listed in
//! `docs/platform-matrix.json` for all six targets, and its status must be
//! backed by source evidence so the matrix cannot silently drift or claim
//! native support that does not exist. `docs/platform-embedding.md` renders
//! the same rows so the documentation stays in sync.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

const TARGETS: [&str; 6] = ["linux", "macos", "windows", "android", "ios", "wasm32"];
const STATUSES: [&str; 4] = ["native", "cli", "bridge", "stub"];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn is_test_file(relative: &Path) -> bool {
    let name = relative
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    relative
        .components()
        .any(|component| component.as_os_str() == "tests")
        || name == "tests.rs"
        || name.ends_with("_tests.rs")
}

fn defines_noop_backend(text: &str) -> bool {
    text.lines().any(|line| {
        line.split_once("struct ").is_some_and(|(_, rest)| {
            let mut name = rest.trim_start();
            if let Some(stripped) = name.strip_prefix("pub ") {
                name = stripped.trim_start();
            }
            name.starts_with("Noop")
                && name
                    .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_')
                    .next()
                    .is_some_and(|ident| ident.ends_with("Backend"))
        })
    })
}

const SCAN_ROOTS: [&str; 2] = ["src/platform", "crates/ameui-platform-contracts/src"];

fn platform_sources() -> BTreeMap<String, String> {
    let mut modules: BTreeMap<String, String> = BTreeMap::new();
    for scan_root in SCAN_ROOTS {
        let platform = repo_root().join(scan_root);
        if !platform.is_dir() {
            continue;
        }
        let mut stack = vec![platform.clone()];
        while let Some(dir) = stack.pop() {
            let entries = std::fs::read_dir(&dir)
                .unwrap_or_else(|error| panic!("failed to read {}: {error}", dir.display()));
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
                    continue;
                }
                let relative = path
                    .strip_prefix(&platform)
                    .expect("path under scan root")
                    .to_path_buf();
                if is_test_file(&relative) {
                    continue;
                }
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
                if !defines_noop_backend(&text) {
                    continue;
                }
                modules
                    .entry(platform_module_name(&relative))
                    .or_default()
                    .push_str(&text);
            }
        }
    }
    modules
}

fn platform_module_name(relative: &Path) -> String {
    let mut parts = relative
        .components()
        .filter_map(|component| component.as_os_str().to_str());
    let first = parts.next().expect("module component");
    let head = if first.ends_with(".rs") {
        first
    } else {
        parts.next().unwrap_or(first)
    };
    head.strip_suffix(".rs").unwrap_or(head).to_owned()
}

fn has_target_cfg(text: &str, target: &str) -> bool {
    match target {
        "linux" => {
            text.contains("target_os = \"linux\"") || text.contains("cfg(unix)")
        }
        "macos" => {
            text.contains("target_os = \"macos\"") || text.contains("cfg(unix)")
        }
        "windows" => {
            text.contains("target_os = \"windows\"") || text.contains("cfg(windows)")
        }
        "android" => {
            text.contains("target_os = \"android\"") || text.contains("cfg(unix)")
        }
        "ios" => text.contains("target_os = \"ios\"") || text.contains("cfg(unix)"),
        "wasm32" => {
            text.contains("target_arch = \"wasm32\"") || text.contains("target_os = \"emscripten\"")
        }
        _ => false,
    }
}

fn has_cli_evidence(text: &str) -> bool {
    text.contains("Command::new(") || text.contains("CliCommand::new(")
}

fn has_bridge_evidence(text: &str) -> bool {
    if text.contains("register_host_") || text.contains("set_") && text.contains("_backend") {
        return true;
    }
    let mut rest = text;
    while let Some(index) = rest.find("Host") {
        let tail = &rest[index..];
        let ident: String = tail
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect();
        if ident.ends_with("Backend") || ident.ends_with("Bridge") || ident.ends_with("Handler") {
            return true;
        }
        rest = &tail[1..];
    }
    text.match_indices("host_").any(|(index, _)| {
        let tail = &text[index..];
        let ident: String = tail
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
            .collect();
        ident.ends_with("_backend") || ident.ends_with("_bridge") || ident.ends_with("_handler")
    })
}

#[test]
fn every_noop_backend_module_is_listed_with_backed_statuses() {
    let matrix_path = repo_root().join("docs").join("platform-matrix.json");
    let raw = std::fs::read_to_string(&matrix_path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", matrix_path.display()));
    let matrix: Value = serde_json::from_str(&raw).expect("platform matrix is valid JSON");

    let targets: Vec<&str> = matrix["targets"]
        .as_array()
        .expect("targets array")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(targets, TARGETS, "matrix must cover all six targets");

    let modules = matrix["modules"].as_object().expect("modules object");
    let sources = platform_sources();
    let listed: BTreeSet<&str> = modules.keys().map(String::as_str).collect();
    let scanned: BTreeSet<&str> = sources.keys().map(String::as_str).collect();
    let missing: Vec<&str> = scanned.difference(&listed).copied().collect();
    let extra: Vec<&str> = listed.difference(&scanned).copied().collect();
    assert!(
        missing.is_empty(),
        "modules with a Noop*Backend missing from docs/platform-matrix.json: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "platform matrix lists modules without a Noop*Backend: {extra:?}"
    );

    let mut problems = Vec::new();
    for (module, entry) in modules {
        let source = sources.get(module).expect("module scanned");
        let statuses = entry["targets"].as_object().expect("targets object");
        for target in TARGETS {
            let status = statuses
                .get(target)
                .and_then(Value::as_str)
                .unwrap_or("<missing>");
            if !STATUSES.contains(&status) {
                problems.push(format!("{module}.{target}: unknown status `{status}`"));
                continue;
            }
            match status {
                "native" if !has_target_cfg(source, target) => problems.push(format!(
                    "{module}.{target}: native status without target-specific cfg evidence"
                )),
                "cli" if !has_cli_evidence(source) => problems.push(format!(
                    "{module}.{target}: cli status without Command::new evidence"
                )),
                "bridge" if !has_bridge_evidence(source) => problems.push(format!(
                    "{module}.{target}: bridge status without host registration evidence"
                )),
                _ => {}
            }
        }
    }
    assert!(
        problems.is_empty(),
        "platform matrix statuses lack source evidence:\n{}",
        problems.join("\n")
    );
}

#[test]
fn platform_embedding_table_renders_every_module() {
    let embedding = std::fs::read_to_string(repo_root().join("docs").join("platform-embedding.md"))
        .expect("read docs/platform-embedding.md");
    let start = embedding
        .find("<!-- platform-matrix:start -->")
        .expect("platform-matrix start marker");
    let end = embedding
        .find("<!-- platform-matrix:end -->")
        .expect("platform-matrix end marker");
    assert!(start < end, "matrix markers are out of order");
    let table = &embedding[start..end];
    let modules = platform_sources();
    let missing: Vec<&str> = modules
        .keys()
        .map(String::as_str)
        .filter(|module| !table.contains(&format!("| `{module}` |")))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/platform-embedding.md table is missing modules: {missing:?}"
    );
}
