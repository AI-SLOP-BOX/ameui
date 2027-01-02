//! Keeps the #2448 Noop-only platform backend roadmap in sync with `src/platform/`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const ROADMAP_HEADING: &str = "## Native backend roadmap for Noop-only modules (#2448)";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn roadmap_section(doc: &str) -> &str {
    let start = doc
        .find(ROADMAP_HEADING)
        .expect("platform-native-backends.md is missing the #2448 roadmap section");
    let rest = &doc[start + ROADMAP_HEADING.len()..];
    rest.split("\n## ").next().unwrap_or(rest)
}

fn tier_segments(section: &str) -> Vec<&str> {
    section.split("### Tier ").skip(1).collect()
}

fn listed_modules(segment: &str) -> BTreeSet<String> {
    let mut modules = BTreeSet::new();
    let mut rest = segment;
    while let Some(start) = rest.find("src/platform/") {
        rest = &rest[start + "src/platform/".len()..];
        let end = rest
            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '/' || ch == '.'))
            .unwrap_or(rest.len());
        if let Some(name) = rest[..end].strip_suffix(".rs") {
            modules.insert(name.rsplit('/').next().unwrap_or(name).to_owned());
        }
        rest = &rest[end..];
    }
    modules
}

fn struct_names(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|line| {
            line.trim_start().strip_prefix("pub struct ").map(|rest| {
                rest.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                    .next()
                    .unwrap_or("")
            })
        })
        .collect()
}

fn platform_module_name(relative: &Path) -> Option<String> {
    let mut parts = relative
        .components()
        .filter_map(|component| component.as_os_str().to_str());
    let first = parts.next()?;
    let head = if first.ends_with(".rs") {
        first
    } else {
        parts.next().unwrap_or(first)
    };
    Some(head.strip_suffix(".rs").unwrap_or(head).to_owned())
}

fn noop_only_modules(platform_dir: &Path, dir: &Path, modules: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).expect("src/platform should be readable") {
        let path = entry.expect("readable dir entry").path();
        if path.is_dir() {
            noop_only_modules(platform_dir, &path, modules);
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("platform source should be readable");
        if !text.contains("pub struct Noop") {
            continue;
        }
        let has_native_backend = struct_names(&text)
            .iter()
            .any(|name| name.contains("Native") || name.contains("Host"));
        if has_native_backend {
            continue;
        }
        let relative = path
            .strip_prefix(platform_dir)
            .expect("path under src/platform");
        if let Some(name) = platform_module_name(relative) {
            modules.insert(name);
        }
    }
}

#[test]
fn roadmap_lists_every_noop_only_platform_module_by_tier() {
    let root = repo_root();
    let doc = std::fs::read_to_string(root.join("docs/platform-native-backends.md"))
        .expect("docs/platform-native-backends.md should be readable");
    let section = roadmap_section(&doc);
    let tiers = tier_segments(section);
    assert_eq!(
        tiers.len(),
        3,
        "expected Tier 1, Tier 2, and Tier 3 headings"
    );
    assert!(
        tiers[2].contains("host-provided contract"),
        "Tier 3 must explicitly mark its modules as host-provided contracts"
    );

    let mut listed = BTreeSet::new();
    for tier in &tiers {
        let modules = listed_modules(tier);
        assert!(!modules.is_empty(), "every tier should list modules");
        listed.extend(modules);
    }
    let platform_dir = root.join("src/platform");
    let mut actual = BTreeSet::new();
    noop_only_modules(&platform_dir, &platform_dir, &mut actual);
    let undocumented: Vec<_> = actual.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&actual).collect();
    assert!(
        undocumented.is_empty() && stale.is_empty(),
        "roadmap is out of sync with src/platform Noop-only modules; \
         undocumented={undocumented:?}, stale={stale:?}"
    );
}
