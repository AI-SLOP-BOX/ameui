//! Pure bridge between declared `.ame` imports and `crate::dsl_modules`.
//!
//! `compile_file_with_options` calls [`validate_file_graph`] before the
//! filesystem expander runs. The walk is deliberately source-only: every
//! `import "…";` specifier is canonicalised with
//! [`resolve_import`](crate::dsl_modules::resolve_import) and every edge is
//! registered in [`ImportGraph`](crate::dsl_modules::ImportGraph), so a
//! circular module graph is rejected by the shared model with a real
//! diagnostic. Filesystem errors (missing files, sandbox escapes, size and
//! count caps) are still owned by the existing expander — an unresolvable
//! specifier simply produces no graph edge here.

use super::*;
use crate::dsl_modules::{
    GraphError, ImportGraph, MAX_IMPORT_DEPTH, MAX_MODULES, ModulePath, resolve_import,
};
use std::collections::BTreeSet;
use std::path::Path;

/// One import edge together with the source location that declared it.
#[derive(Debug, Clone)]
pub(crate) struct ImportSite {
    pub(crate) from: ModulePath,
    pub(crate) to: ModulePath,
    pub(crate) source: String,
    pub(crate) line: usize,
}

/// Result of a successful walk: the graph and all resolved import sites.
#[derive(Debug, Clone)]
pub(crate) struct ModuleImportPlan {
    graph: ImportGraph,
    sites: Vec<ImportSite>,
}

impl ModuleImportPlan {
    /// Cross-check that every recorded import site is present in the graph.
    /// Cheap, and keeps the real compile path consuming the resolved model.
    pub(crate) fn verify(&self) -> Result<(), Diagnostic> {
        for site in &self.sites {
            if !self
                .graph
                .imports_of(site.from.as_str())
                .contains(&site.to.as_str())
            {
                return Err(diagnostic(
                    site.source.clone(),
                    site.line,
                    format!("import `{}` was resolved but not registered", site.to),
                ));
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn graph(&self) -> &ImportGraph {
        &self.graph
    }

    /// Canonical `(importer, imported)` pairs in declaration order.
    #[cfg(test)]
    pub(crate) fn resolved_edges(&self) -> Vec<(&str, &str)> {
        self.sites
            .iter()
            .map(|site| (site.from.as_str(), site.to.as_str()))
            .collect()
    }
}

fn diagnostic(source: impl Into<String>, line: usize, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        source: source.into(),
        line,
        column: 1,
        message: message.into(),
        related: Vec::new(),
    }
}

/// Walk a set of in-memory `.ame` sources through the pure module model.
///
/// `provider` returns the source of a canonical module path (or `None` when
/// that module has no source available). Path errors are intentionally not
/// fatal here: the real filesystem expander owns those diagnostics.
pub(crate) fn validate_sources(
    root_name: &str,
    root_source: &str,
    mut provider: impl FnMut(&ModulePath) -> Option<String>,
) -> Result<ModuleImportPlan, Diagnostic> {
    let root = match ModulePath::new(root_name) {
        Ok(path) => path,
        Err(_) => {
            // A non-`.ame` source name cannot participate in the module graph;
            // leave it to the existing (filesystem) import handling.
            return Ok(ModuleImportPlan {
                graph: ImportGraph::new(),
                sites: Vec::new(),
            });
        }
    };
    let mut graph = ImportGraph::new();
    graph
        .add_module(root.clone())
        .map_err(|GraphError(message)| diagnostic(root_name, 1, message))?;
    let mut sites = Vec::new();
    let mut visited = BTreeSet::new();
    let mut pending = vec![(root, root_source.to_owned(), 0usize)];

    while let Some((module, source, depth)) = pending.pop() {
        if !visited.insert(module.clone()) || depth >= MAX_IMPORT_DEPTH {
            continue;
        }
        // The expander reports its own 256-file limit. Stop growing our graph
        // at the same cap so our diagnostic never pre-empts that pin.
        if visited.len() >= MAX_MODULES {
            break;
        }
        for (index, line) in source.lines().enumerate() {
            let Some(specifier) = super::compile::parse_import_line(line.trim()) else {
                continue;
            };
            let Ok(target) = resolve_import(&module, specifier) else {
                continue;
            };
            // The expander owns the 256-file diagnostic; never let the pure
            // graph's own cap pre-empt it with a different message.
            if graph.modules().count() >= MAX_MODULES {
                break;
            }
            graph
                .add_import(&module, &target)
                .map_err(|GraphError(message)| diagnostic(module.as_str(), index + 1, message))?;
            sites.push(ImportSite {
                from: module.clone(),
                to: target.clone(),
                source: module.as_str().to_owned(),
                line: index + 1,
            });
            if let Some(child_source) = provider(&target) {
                pending.push((target, child_source, depth + 1));
            }
        }
    }

    if let Some(cycle) = graph.detect_cycle() {
        let site = sites.iter().find(|site| {
            cycle
                .path
                .first()
                .is_some_and(|first| site.from.as_str() == first)
                && cycle
                    .path
                    .get(1)
                    .is_some_and(|second| site.to.as_str() == second)
        });
        return Err(diagnostic(
            site.map_or_else(|| root_name.to_owned(), |site| site.source.clone()),
            site.map_or(1, |site| site.line),
            cycle.reason.clone(),
        ));
    }
    Ok(ModuleImportPlan { graph, sites })
}

/// Validate the import graph declared by a real `.ame` file and its transitive
/// imports. Files are located by the *canonical* module path returned by
/// `resolve_import`, so path resolution (not string concatenation) drives the
/// traversal. Called from `compile_file_with_options` before expansion.
pub(crate) fn validate_file_graph(root: &Path) -> Result<ModuleImportPlan, Diagnostic> {
    let Some(root_name) = root.file_name().and_then(|name| name.to_str()) else {
        return Ok(ModuleImportPlan {
            graph: ImportGraph::new(),
            sites: Vec::new(),
        });
    };
    let Some(root_source) = super::compile::read_watch_source(root) else {
        return Ok(ModuleImportPlan {
            graph: ImportGraph::new(),
            sites: Vec::new(),
        });
    };
    let base = root.parent().unwrap_or_else(|| Path::new("."));
    validate_sources(root_name, &root_source, |module| {
        super::compile::read_watch_source(&base.join(module.as_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("ame-modgraph-{tag}-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    const APP: &str = "app GraphProbe { window { title: \"G\" size: 640, 480 min_size: 400, 300 } view { Text(\"ok\") } }\n";

    #[test]
    fn pure_graph_resolves_valid_relative_import() {
        let modules = [
            ("ui/card.ame", "component Card() { Text(\"card\") }\n"),
            ("ui/theme.ame", "const Accent = 1;\n"),
        ];
        let plan = validate_sources("app/main.ame", "import \"./ui/card.ame\";\n", |path| {
            modules
                .iter()
                .find(|(name, _)| *name == path.as_str())
                .map(|(_, source)| (*source).to_owned())
        })
        .expect("valid imports resolve");
        assert_eq!(
            plan.resolved_edges(),
            vec![("app/main.ame", "app/ui/card.ame")]
        );
        assert!(plan.graph().modules().any(|name| name == "app/ui/card.ame"));
    }

    #[test]
    fn pure_graph_rejects_cycle_with_model_reason() {
        let modules = [
            ("a.ame", "import \"b.ame\";\n"),
            ("b.ame", "import \"a.ame\";\n"),
        ];
        let error = validate_sources("main.ame", "import \"a.ame\";\n", |path| {
            modules
                .iter()
                .find(|(name, _)| *name == path.as_str())
                .map(|(_, source)| (*source).to_owned())
        })
        .unwrap_err();
        assert!(error.message.contains("import cycle detected"), "{error:?}");
        assert!(
            error.message.contains("a.ame -> b.ame -> a.ame"),
            "{error:?}"
        );
        assert_eq!(error.line, 1);
    }

    /// A real `compile_file` must reach `dsl_modules` and surface its cycle.
    #[test]
    fn compile_file_rejects_cycle_through_dsl_modules() {
        let dir = temp_dir("compile-cycle");
        std::fs::write(dir.join("a.ame"), "import \"b.ame\";\n").unwrap();
        std::fs::write(dir.join("b.ame"), "import \"a.ame\";\n").unwrap();
        let root = dir.join("main.ame");
        std::fs::write(&root, format!("import \"a.ame\";\n{APP}")).unwrap();

        let error = crate::lang::compile_file(&root).unwrap_err();
        assert!(
            error.message.contains("import cycle detected"),
            "expected dsl_modules cycle diagnostic, got {error:?}"
        );
        assert!(
            error.message.contains("a.ame -> b.ame -> a.ame"),
            "{error:?}"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn compile_file_resolves_valid_imports_through_dsl_modules() {
        let dir = temp_dir("compile-valid");
        std::fs::write(
            dir.join("card.ame"),
            "component ImportedCard() { Text(\"from graph\") }\n",
        )
        .unwrap();
        let root = dir.join("main.ame");
        std::fs::write(&root, format!("import \"card.ame\";\n{APP}")).unwrap();

        let plan = validate_file_graph(&root).expect("valid graph");
        assert_eq!(plan.resolved_edges(), vec![("main.ame", "card.ame")]);
        crate::lang::compile_file(&root).expect("real compile still succeeds");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
