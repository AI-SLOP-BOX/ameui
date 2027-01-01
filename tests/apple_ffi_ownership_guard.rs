//! Static ownership guard for Apple `objc2` FFI adapters in `src/platform/`.
//!
//! Every `alloc` site must transfer ownership into a `Retained` immediately so
//! Objective-C objects cannot leak on early-return paths.

use std::path::{Path, PathBuf};

fn platform_sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            platform_sources(&path, out);
        } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

/// Pre-existing manual retain/release implementation tracked separately; new
/// files must not add raw `alloc` ownership without `Retained::from_raw`.
const MANUAL_OWNERSHIP_EXCEPTIONS: &[&str] = &[];

const ALLOC_OWNERSHIP_WINDOW_LINES: usize = 6;

fn line_transfers_alloc(lines: &[&str], index: usize) -> bool {
    let end = (index + ALLOC_OWNERSHIP_WINDOW_LINES).min(lines.len());
    let window = &lines[index..end];
    if window.iter().any(|line| {
        line.contains("Retained::from_raw") || line.contains("Retained::<AnyObject>::from_raw")
    }) {
        return true;
    }
    let after = &lines[index + 1..end.min(lines.len())];
    let Some((lhs, _)) = lines[index].split_once('=') else {
        return false;
    };
    let binding = lhs.split(':').next().unwrap_or(lhs);
    let Some(name) = binding.split_whitespace().last() else {
        return false;
    };
    let has_init = after.iter().any(|line| line.contains("init"));
    let passes_alloc = after.iter().any(|line| line.contains(name));
    has_init && passes_alloc
}

fn alloc_violations(relative: &str, text: &str) -> Vec<String> {
    if MANUAL_OWNERSHIP_EXCEPTIONS.contains(&relative) {
        return Vec::new();
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut violations = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !line.contains(", alloc]") {
            continue;
        }
        if !line_transfers_alloc(&lines, index) {
            violations.push(format!(
                "{relative}:{}: uses objc2 `alloc` without `Retained::from_raw`",
                index + 1
            ));
        }
    }
    violations
}

#[test]
fn apple_alloc_sites_transfer_ownership_to_retained() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/platform");
    let mut paths = Vec::new();
    platform_sources(&root, &mut paths);
    let mut violations = Vec::new();
    for path in paths {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => continue,
        };
        let relative = path
            .strip_prefix(Path::new(env!("CARGO_MANIFEST_DIR")))
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        violations.extend(alloc_violations(&relative, &text));
    }
    assert!(
        violations.is_empty(),
        "raw Objective-C allocations must be wrapped in Retained:\n{}",
        violations.join("\n")
    );
}

#[test]
fn alloc_guard_checks_each_alloc_site_individually() {
    let paired = "
        let a: *mut AnyObject = msg_send![cls, alloc];
        let Some(a) = Retained::<AnyObject>::from_raw(a) else { return; };
        let b: *mut AnyObject = msg_send![cls2, alloc];
        let Some(b) = Retained::<AnyObject>::from_raw(b) else { return; };
    ";
    assert!(alloc_violations("src/platform/ok.rs", paired).is_empty());

    let unpaired = "
        let a: *mut AnyObject = msg_send![cls, alloc];
        let Some(a) = Retained::<AnyObject>::from_raw(a) else { return; };
        let leaked: *mut AnyObject = msg_send![cls2, alloc];
        let other = 1;
        let more = 2;
        let extra = 3;
        let filler = 4;
        let filler2 = 5;
        let filler3 = 6;
    ";
    let violations = alloc_violations("src/platform/bad.rs", unpaired);
    assert_eq!(violations.len(), 1, "{violations:?}");
    assert!(violations[0].contains("src/platform/bad.rs:4:"));

    let alloc_init = "
        let allocated: *mut AnyObject = msg_send![cls, alloc];
        let obj: *mut AnyObject = msg_send![allocated, initWithThing: 1];
    ";
    assert!(alloc_violations("src/platform/init.rs", alloc_init).is_empty());

    // mobile_ios.rs was migrated off manual retain/release (#3157), so a raw
    // unpaired alloc there must now be flagged like any other platform file.
    let migrated = "let raw: *mut AnyObject = msg_send![cls, alloc];";
    assert_eq!(
        alloc_violations("src/platform/mobile_ios.rs", migrated).len(),
        1
    );
}
