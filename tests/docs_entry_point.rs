//! #3155: v1 documentation consolidation. One entry point routes every guide
//! through the canonical topics, links stay resolvable, the widget catalog
//! stays in sync with the builtin widget registry, and the changelog exists.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_repo_file(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()))
}

/// Relative markdown link targets. Fenced code blocks and inline code spans
/// are skipped so documentation examples are not treated as links.
fn relative_links(markdown: &str) -> Vec<String> {
    let mut stripped = String::new();
    let mut in_fence = false;
    for line in markdown.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            stripped.push('\n');
            continue;
        }
        if in_fence {
            continue;
        }
        let mut rest = line;
        while let Some(start) = rest.find('`') {
            stripped.push_str(&rest[..start]);
            match rest[start + 1..].find('`') {
                Some(end) => rest = &rest[start + 1 + end + 1..],
                None => {
                    rest = "";
                    break;
                }
            }
        }
        stripped.push_str(rest);
        stripped.push('\n');
    }

    let mut links = Vec::new();
    let mut rest = stripped.as_str();
    while let Some(start) = rest.find("](") {
        rest = &rest[start + 2..];
        let Some(end) = rest.find(')') else { break };
        let target = rest[..end].trim();
        rest = &rest[end + 1..];
        if target.starts_with("http")
            || target.starts_with('#')
            || target.starts_with("mailto:")
        {
            continue;
        }
        let path = target.split('#').next().unwrap_or("").trim();
        if !path.is_empty() {
            links.push(path.to_string());
        }
    }
    links
}

fn top_level_docs() -> Vec<PathBuf> {
    let docs = repo_root().join("docs");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&docs)
        .expect("read docs/")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().is_some_and(|ext| ext == "md")
                && path.file_name().is_some_and(|name| name != "README.md")
        })
        .collect();
    files.sort();
    files
}

#[test]
fn entry_point_routes_every_canonical_topic() {
    let readme = read_repo_file("docs/README.md");
    let links: BTreeSet<String> = relative_links(&readme).into_iter().collect();
    for topic in [
        "getting-started.md",
        "architecture.md",
        "widget-catalog.md",
        "layout.md",
        "motion.md",
        "canvas-and-gestures.md",
        "testing-guide.md",
        "platform-embedding.md",
        "stability-policy.md",
    ] {
        assert!(
            links.contains(topic),
            "docs/README.md must link `{topic}`"
        );
        assert!(
            repo_root().join("docs").join(topic).is_file(),
            "canonical guide `docs/{topic}` is missing"
        );
    }
    for heading in [
        "## 1. Quickstart",
        "## 2. Architecture",
        "## 3. Widget Catalog",
        "## 4. Layout & Motion",
        "## 5. Canvas & Gestures",
        "## 6. Testing with `amec`",
        "## 7. Platform Embedding",
        "## 8. Migration & Stability Policy",
    ] {
        assert!(
            readme.contains(heading),
            "docs/README.md is missing canonical section `{heading}`"
        );
    }
}

#[test]
fn entry_point_links_every_top_level_doc() {
    let readme = read_repo_file("docs/README.md");
    let links: BTreeSet<String> = relative_links(&readme).into_iter().collect();
    let mut missing = Vec::new();
    for path in top_level_docs() {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if !links.contains(&name) {
            missing.push(name);
        }
    }
    assert!(
        missing.is_empty(),
        "docs/README.md does not link every top-level guide: {missing:?}"
    );
}

#[test]
fn documentation_links_resolve() {
    let mut broken = Vec::new();
    let mut targets = vec![PathBuf::from("README.md"), PathBuf::from("CHANGELOG.md")];
    targets.extend(top_level_docs());
    for relative in targets {
        let path = repo_root().join(&relative);
        let markdown = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("failed to read {}: {error}", path.display()));
        let base = path.parent().unwrap();
        for link in relative_links(&markdown) {
            let target = base.join(Path::new(&link));
            if !target.exists() {
                broken.push(format!("{} -> {}", relative.display(), link));
            }
        }
    }
    assert!(
        broken.is_empty(),
        "broken relative documentation links: {broken:#?}"
    );
}

#[test]
fn widget_catalog_covers_builtin_widget_registry() {
    let parser = read_repo_file("src/lang/parser.rs");
    let start = parser
        .find("RESERVED_WIDGET_NAMES")
        .expect("RESERVED_WIDGET_NAMES in src/lang/parser.rs");
    let open = parser[start..].find("&[").expect("array literal") + start;
    let close = parser[open..].find("];").expect("array end") + open;
    let names: Vec<&str> = parser[open..close]
        .split('"')
        .enumerate()
        .filter_map(|(index, part)| (index % 2 == 1).then_some(part))
        .collect();
    assert!(
        names.len() > 100,
        "expected the full builtin widget registry, found {} names",
        names.len()
    );
    let catalog = read_repo_file("docs/widget-catalog.md");
    let missing: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| !catalog.contains(&format!("`{name}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/widget-catalog.md is missing builtin widgets: {missing:?}"
    );
}

#[test]
fn changelog_has_unreleased_and_baseline_sections() {
    let changelog = read_repo_file("CHANGELOG.md");
    assert!(changelog.starts_with("# Changelog"));
    assert!(changelog.contains("## [Unreleased]"));
    assert!(changelog.contains("## [0.1.0]"));
}

#[test]
fn historical_snapshots_live_under_history_and_duplicate_web_guide_is_gone() {
    let docs = repo_root().join("docs");
    for version in 1..=8 {
        let archived = docs.join("history").join(format!("mvp-0.{version}.md"));
        assert!(
            archived.is_file(),
            "expected archived snapshot {}",
            archived.display()
        );
        let top_level = docs.join(format!("mvp-0.{version}.md"));
        assert!(
            !top_level.exists(),
            "0.x snapshot should live under docs/history/: {}",
            top_level.display()
        );
    }
    assert!(
        !docs.join("web.md").exists(),
        "docs/web.md was merged into docs/web-wasm.md"
    );
    assert!(docs.join("web-wasm.md").is_file());
}
