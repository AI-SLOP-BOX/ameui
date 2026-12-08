use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// A canonical module path: relative, `/`-separated, ending in `.ame`, with no
/// `.`/`..` segments (those are collapsed by [`resolve_import`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModulePath(String);

/// A malformed path or import specifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathError(pub String);

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PathError {}

fn validate_spec(spec: &str) -> Result<Vec<&str>, PathError> {
    if spec.is_empty() {
        return Err(PathError("empty import path".into()));
    }
    if spec.starts_with('/') || spec.starts_with('\\') || spec.contains('\\') {
        return Err(PathError(format!("`{spec}` must be relative, using '/'")));
    }
    if !spec.ends_with(".ame") {
        return Err(PathError(format!("`{spec}` must end with .ame")));
    }
    let segments: Vec<&str> = spec.split('/').collect();
    if segments.iter().any(|seg| seg.is_empty()) {
        return Err(PathError(format!("`{spec}` has an empty segment")));
    }
    Ok(segments)
}

impl ModulePath {
    /// Build a canonical path; unlike a specifier it may not contain `.`/`..`.
    pub fn new(raw: &str) -> Result<Self, PathError> {
        let segments = validate_spec(raw)?;
        if segments.iter().any(|seg| matches!(*seg, "." | "..")) {
            return Err(PathError(format!("`{raw}` is not canonical")));
        }
        Ok(Self(segments.join("/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn parent(&self) -> Option<&str> {
        self.0.rsplit_once('/').map(|(p, _)| p)
    }

    pub fn name(&self) -> &str {
        self.0
            .rsplit_once('/')
            .map(|(_, n)| n)
            .unwrap_or(&self.0)
    }
}

impl fmt::Display for ModulePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Resolve an import specifier (`"./header.ame"`, `"../theme.ame"`, or a bare
/// `"row.ame"`) relative to its importer. Escaping the root is an error.
pub fn resolve_import(importer: &ModulePath, spec: &str) -> Result<ModulePath, PathError> {
    let segments = validate_spec(spec)?;
    let mut out: Vec<&str> = match importer.parent() {
        Some(parent) => parent.split('/').collect(),
        None => Vec::new(),
    };
    for segment in segments {
        match segment {
            "." => {}
            ".." => {
                if out.pop().is_none() {
                    return Err(PathError(format!("`{spec}` escapes the root")));
                }
            }
            other => out.push(other),
        }
    }
    if out.is_empty() {
        return Err(PathError(format!("`{spec}` resolves to the root")));
    }
    ModulePath::new(&out.join("/"))
}

/// File/depth caps mirrored from `lang::compile`'s file-expansion limits.
pub const MAX_IMPORT_DEPTH: usize = 32;
pub const MAX_MODULES: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphError(pub String);

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for GraphError {}

/// A rejected cycle: the closed path `a -> b -> a` plus a reason naming it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CycleError {
    pub path: Vec<String>,
    pub reason: String,
}

impl CycleError {
    fn from_path(path: Vec<String>) -> Self {
        Self {
            reason: format!("import cycle detected: {}", path.join(" -> ")),
            path,
        }
    }
}

impl fmt::Display for CycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}

impl std::error::Error for CycleError {}

/// Directed graph: edge `a -> b` means "`a` imports `b`". Iteration is sorted
/// so diagnostics are stable across runs.
#[derive(Debug, Clone, Default)]
pub struct ImportGraph {
    imports: BTreeMap<String, BTreeSet<String>>,
}

impl ImportGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Declare a module; exceeding [`MAX_MODULES`] is refused.
    pub fn add_module(&mut self, path: ModulePath) -> Result<(), GraphError> {
        if !self.imports.contains_key(path.as_str()) && self.imports.len() >= MAX_MODULES {
            return Err(GraphError(format!("too many modules ({MAX_MODULES} max)")));
        }
        self.imports.entry(path.as_str().to_owned()).or_default();
        Ok(())
    }

    /// Add an import edge, declaring either endpoint if absent. Self-loops are
    /// allowed here so detection is the single place that rejects them.
    pub fn add_import(&mut self, from: &ModulePath, to: &ModulePath) -> Result<(), GraphError> {
        self.add_module(ModulePath::new(from.as_str()).unwrap())?;
        self.add_module(ModulePath::new(to.as_str()).unwrap())?;
        self.imports
            .get_mut(from.as_str())
            .unwrap()
            .insert(to.as_str().to_owned());
        Ok(())
    }

    pub fn modules(&self) -> impl Iterator<Item = &str> + '_ {
        self.imports.keys().map(String::as_str)
    }

    pub fn imports_of(&self, module: &str) -> Vec<&str> {
        self.imports
            .get(module)
            .map(|d| d.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// First cycle found (deterministic), with its closed path and reason.
    pub fn detect_cycle(&self) -> Option<CycleError> {
        self.walk().err()
    }

    /// Modules in dependency-first order (every import precedes its importer),
    /// or a [`CycleError`] instead of a partial order when a cycle exists.
    pub fn resolve_order(&self) -> Result<Vec<ModulePath>, CycleError> {
        Ok(self
            .walk()?
            .into_iter()
            .map(|key| ModulePath::new(&key).unwrap())
            .collect())
    }

    /// DFS post-order over all nodes; returns the closed path on a back-edge.
    fn walk(&self) -> Result<Vec<String>, CycleError> {
        let mut state: BTreeMap<&str, u8> = BTreeMap::new();
        let mut stack: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for node in self.imports.keys() {
            if state.get(node.as_str()).copied().unwrap_or(0) == 0 {
                self.dfs(node, &mut state, &mut stack, &mut out)?;
            }
        }
        Ok(out)
    }

    fn dfs<'a>(
        &'a self,
        node: &'a str,
        state: &mut BTreeMap<&'a str, u8>,
        stack: &mut Vec<&'a str>,
        out: &mut Vec<String>,
    ) -> Result<(), CycleError> {
        state.insert(node, 1);
        stack.push(node);
        if let Some(deps) = self.imports.get(node) {
            for dep in deps {
                match state.get(dep.as_str()).copied().unwrap_or(0) {
                    1 => {
                        let start = stack.iter().position(|seen| *seen == dep.as_str()).unwrap();
                        let mut path: Vec<String> =
                            stack[start..].iter().map(|s| (*s).to_owned()).collect();
                        path.push(dep.clone());
                        return Err(CycleError::from_path(path));
                    }
                    2 => {}
                    _ => self.dfs(dep, state, stack, out)?,
                }
            }
        }
        stack.pop();
        state.insert(node, 2);
        out.push(node.to_owned());
        Ok(())
    }
}
