//! Regression guards for platform FFI fixes.
//!
//! These are static checks that keep the shared Android/iOS ownership and
//! diagnostics patterns from regressing while the native targets stay
//! platform-specific.

use std::path::{Path, PathBuf};

fn rust_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_sources(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn examples_readme_catalogs_every_root_example() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let readme = std::fs::read_to_string(root.join("examples/README.md")).unwrap();
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(root.join("examples")).unwrap().flatten() {
        let path = entry.path();
        if path.is_file()
            && matches!(path.extension().and_then(|ext| ext.to_str()), Some("ame" | "rs"))
        {
            let name = path.file_name().unwrap().to_string_lossy();
            if !readme.contains(name.as_ref()) {
                missing.push(name.into_owned());
            }
        }
    }
    assert!(
        missing.is_empty(),
        "examples/README.md does not mention root-level examples: {missing:?}"
    );
}

#[test]
fn android_jni_uses_shared_exception_capture_helper() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = Vec::new();
    rust_sources(&root, &mut paths);
    let mut violations = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.contains(".exception_clear()") {
            violations.push(path.display().to_string());
        }
    }
    assert!(
        violations.is_empty(),
        "raw JNI exception_clear() bypasses clear_and_describe_exception: {violations:?}"
    );
}

#[test]
fn android_jni_avoids_deprecated_or_dangling_local_ref_patterns() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths = Vec::new();
    rust_sources(&root, &mut paths);
    let mut violations = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        if text.contains("env.get_string(") {
            violations.push(format!("{}: deprecated Env::get_string", path.display()));
        }
        if text.contains("fetch_update(") {
            violations.push(format!("{}: deprecated Atomic::fetch_update", path.display()));
        }
        if text.contains("from_raw(env, path.as_raw())")
            || text.contains("JObject::from_raw(env, manager_raw)")
            || text.contains("devices.as_raw().cast()")
        {
            violations.push(format!("{}: aliased JNI local reference", path.display()));
        }
    }
    assert!(
        violations.is_empty(),
        "deprecated/dangling JNI patterns found:\n{}",
        violations.join("\n")
    );
}
