use super::*;

pub(crate) fn watch_source(
    path: PathBuf,
    last_source: String,
    sender: Sender<Result<AmeRuntime, String>>,
    event_sender: Sender<notify::Result<notify::Event>>,
    event_receiver: Receiver<notify::Result<notify::Event>>,
    revision: crate::state::State<u64>,
    stop: Arc<AtomicBool>,
) {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let mut watcher = match notify::recommended_watcher(event_sender.clone()) {
        Ok(watcher) => watcher,
        Err(error) => {
            eprintln!("amec preview: could not create file watcher: {error}");
            return;
        }
    };
    let mut watched_directories = HashSet::new();
    let mut dependencies = collect_import_dependencies(&path);
    let root_directory =
        std::fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
    watched_directories.insert(root_directory.clone());
    if let Err(error) = watcher.watch(&root_directory, RecursiveMode::NonRecursive) {
        eprintln!(
            "amec preview: could not watch {}: {error}",
            root_directory.display()
        );
        return;
    }
    register_import_directories(&mut watcher, &dependencies, &mut watched_directories);

    // Catch an edit made after the initial compile but before the watcher was
    // installed, without introducing a recurring file-read poll.
    if let Some(source) = read_watch_source(&path)
        && source != last_source
    {
        let compiled = compile_file(&path).map_err(|diagnostic| diagnostic.to_string());
        dependencies = collect_import_dependencies(&path);
        register_import_directories(&mut watcher, &dependencies, &mut watched_directories);
        if sender.send(compiled).is_err() {
            return;
        }
        revision.update(|value| *value = value.wrapping_add(1));
    }

    while !stop.load(Ordering::Acquire) {
        let event = match event_receiver.recv() {
            Ok(Ok(event)) => event,
            Ok(Err(error)) => {
                eprintln!("amec preview: file watcher error: {error}");
                continue;
            }
            Err(_) => break,
        };
        let matches_file = event.paths.iter().any(|event_path| {
            let normalized =
                std::fs::canonicalize(event_path).unwrap_or_else(|_| event_path.to_path_buf());
            dependencies.contains(&normalized) || event_path == &path
        });
        if !matches_file {
            continue;
        }

        // Editors commonly save by replacing the file atomically. Let the
        // short burst settle before reading the final contents.
        thread::sleep(Duration::from_millis(80));
        while event_receiver.try_recv().is_ok() {}
        if stop.load(Ordering::Acquire) {
            break;
        }
        let compiled = compile_file(&path).map_err(|diagnostic| diagnostic.to_string());
        dependencies = collect_import_dependencies(&path);
        register_import_directories(&mut watcher, &dependencies, &mut watched_directories);
        if sender.send(compiled).is_err() {
            break;
        }
        revision.update(|value| *value = value.wrapping_add(1));
    }
}

pub(crate) fn collect_import_dependencies(root: &std::path::Path) -> Vec<PathBuf> {
    fn visit(
        path: &std::path::Path,
        depth: usize,
        seen: &mut HashSet<PathBuf>,
        output: &mut Vec<PathBuf>,
    ) {
        if depth >= 32 || seen.len() >= 256 {
            return;
        }
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                std::env::current_dir().unwrap_or_default().join(path)
            }
        });
        if !seen.insert(path.clone()) {
            return;
        }
        output.push(path.clone());
        let Some(source) = read_watch_source(&path) else {
            return;
        };
        for line in source.lines() {
            if let Some(specifier) = parse_import_line(line.trim()) {
                let child = path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join(specifier);
                visit(&child, depth + 1, seen, output);
            }
        }
    }
    let mut seen = HashSet::new();
    let mut output = Vec::new();
    visit(root, 0, &mut seen, &mut output);
    output
}

pub(crate) fn read_watch_source(path: &std::path::Path) -> Option<String> {
    const MAX_WATCH_SOURCE_BYTES: usize = 8 * 1024 * 1024;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take((MAX_WATCH_SOURCE_BYTES as u64) + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_WATCH_SOURCE_BYTES {
        return None;
    }
    String::from_utf8(bytes).ok()
}

pub(crate) fn register_import_directories(
    watcher: &mut notify::RecommendedWatcher,
    dependencies: &[PathBuf],
    watched_directories: &mut HashSet<PathBuf>,
) {
    for directory in dependencies.iter().filter_map(|path| path.parent()) {
        if !watched_directories.insert(directory.to_path_buf()) {
            continue;
        }
        if let Err(error) = watcher.watch(directory, RecursiveMode::NonRecursive) {
            eprintln!(
                "amec preview: could not watch import directory {}: {error}",
                directory.display()
            );
        }
    }
}

/// Parse and type-check an `.ame` source file into an executable program.
pub fn compile(source_name: impl Into<String>, source: &str) -> Result<AmeRuntime, Diagnostic> {
    compile_with_edition(source_name, source, AmeEdition::Legacy)
}

/// Parse and type-check in-memory `.ame` source using an explicit language edition.
/// Use this when the source comes from an embedder rather than `compile_file`,
/// which resolves the edition from the nearest `ame.toml`.
pub fn compile_with_edition(
    source_name: impl Into<String>,
    source: &str,
    edition: AmeEdition,
) -> Result<AmeRuntime, Diagnostic> {
    let source_name = source_name.into();
    if source.len() > 8 * 1024 * 1024 {
        return Err(Diagnostic {
            source: source_name,
            line: 1,
            column: 1,
            message: "source exceeds the 8 MiB limit".to_owned(),
            related: Vec::new(),
        });
    }
    // Parsing large application files on a small host worker stack can overflow
    // before the language's explicit nesting limit is reached. Keep small
    // snippets zero-thread and parse larger files on a bounded, known-size stack.
    #[cfg(not(target_arch = "wasm32"))]
    const PARSER_STACK_SIZE: usize = 64 * 1024 * 1024;
    // wasm32 has no OS threads, so the bounded-stack parser worker cannot be
    // spawned. The browser host calls compile from its own task; parse inline
    // there instead (REQ-385).
    #[cfg(target_arch = "wasm32")]
    {
        return parser::parse_with_edition(source_name, source, edition);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Parse on a bounded, known-size worker stack for every source: small
        // host call sites may run on tiny threads, and parser frames are large.
        let error_source = source_name.clone();
        let worker_result: Result<Result<AmeRuntime, Diagnostic>, String> =
            std::thread::scope(|scope| {
                let worker = std::thread::Builder::new()
                    .name("ame-parser".to_owned())
                    .stack_size(PARSER_STACK_SIZE)
                    .spawn_scoped(scope, move || {
                        parser::parse_with_edition(source_name, source, edition)
                    })
                    .map_err(|error| error.to_string())?;
                let parsed = worker
                    .join()
                    .map_err(|_| "parser worker panicked".to_owned())?;
                Ok(parsed)
            });
        match worker_result {
            Ok(parsed) => parsed,
            Err(message) => Err(Diagnostic {
                source: error_source,
                line: 1,
                column: 1,
                message: format!("could not compile source on parser worker: {message}"),
                related: Vec::new(),
            }),
        }
    }
}

/// Options controlling how external references of an `.ame` file are resolved.
#[derive(Clone, Debug, Default)]
pub struct CompileOptions {
    /// When `Some`, every `.ame` import must resolve inside this project root.
    /// An import that escapes the root (for example `import "../secret.ame";`)
    /// is rejected with a diagnostic instead of being read (REQ-498).
    /// The root is canonicalized before comparison; the default (`None`) keeps
    /// the historical unrestricted behaviour for embedders that rely on it.
    pub sandbox_root: Option<PathBuf>,
}

/// Compile an `.ame` file with declaration fragments from relative imports.
/// Imported files contain reusable `const`, `enum`, `component`, `record`,
/// `action`, `theme`, `translations`, or `fonts` declarations; the root file owns the single `app` declaration.
pub fn compile_file(path: impl AsRef<std::path::Path>) -> Result<AmeRuntime, Diagnostic> {
    compile_file_with_options(path, &CompileOptions::default())
}

/// Compile an `.ame` file using explicit external-reference options.
///
/// Passing [`CompileOptions::sandbox_root`] enables sandbox mode, in which a
/// relative import resolving outside the project root is refused with a
/// diagnostic carrying the source file and line of the offending `import`.
pub fn compile_file_with_options(
    path: impl AsRef<std::path::Path>,
    options: &CompileOptions,
) -> Result<AmeRuntime, Diagnostic> {
    let path = path.as_ref();
    let edition = manifest::edition_for_source(path)?;
    // Pure module-path pass: every declared import is canonicalised with
    // `dsl_modules::resolve_import` and registered in its `ImportGraph`, so a
    // cycle is a real compile error. Filesystem/sandbox errors stay owned by
    // the expander below (unresolvable specs simply add no edge here).
    super::parser::module_graph::validate_file_graph(path)?.verify()?;
    let sandbox_root = options.sandbox_root.as_ref().map(|root| {
        std::fs::canonicalize(root).unwrap_or_else(|_| {
            if root.is_absolute() {
                root.clone()
            } else {
                std::env::current_dir().unwrap_or_default().join(root)
            }
        })
    });
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let mut total_bytes = 0usize;
    let expanded = expand_ame_file(
        path,
        true,
        &mut visited,
        &mut active,
        &mut total_bytes,
        sandbox_root.as_deref(),
    )?;
    compile_with_edition(path.display().to_string(), &expanded.text, edition).map_err(
        |mut diagnostic| {
            let flattened_line = diagnostic.line;
            remap_expanded_diagnostic(&mut diagnostic, &expanded.locations);
            add_previous_declaration_location(&mut diagnostic, &expanded, flattened_line);
            diagnostic
        },
    )
}

#[derive(Default)]
pub(crate) struct ExpandedAmeFile {
    pub(crate) text: String,
    pub(crate) locations: Vec<SourceLocation>,
}

#[derive(Clone)]
pub(crate) struct SourceLocation {
    pub(crate) source: String,
    pub(crate) line: usize,
}

pub(crate) fn remap_expanded_diagnostic(diagnostic: &mut Diagnostic, locations: &[SourceLocation]) {
    if let Some(index) = diagnostic.line.checked_sub(1) {
        if index >= locations.len() {
            // An empty or fully-consumed source can produce a diagnostic with
            // no mappable line. Never panic here: CLI/headless callers must get
            // a normal diagnostic (and valid JSON in --format json mode).
            diagnostic.source = "<expanded .ame source>".to_owned();
            diagnostic.line = 1;
            diagnostic.column = 1;
            diagnostic.message = format!(
                "source mapping failed for generated diagnostic: {}",
                diagnostic.message
            );
            return;
        }
        let location = &locations[index];
        diagnostic.source.clone_from(&location.source);
        diagnostic.line = location.line;
    }
    for related in &mut diagnostic.related {
        remap_expanded_diagnostic(related, locations);
    }
}

pub(crate) fn add_previous_declaration_location(
    diagnostic: &mut Diagnostic,
    expanded: &ExpandedAmeFile,
    flattened_line: usize,
) {
    if !diagnostic.message.contains("duplicate") {
        return;
    }
    let Some(name) = diagnostic.message.split('`').nth(1) else {
        return;
    };
    let current_line = flattened_line.saturating_sub(1);
    let prior = expanded
        .text
        .lines()
        .take(current_line)
        .enumerate()
        .filter_map(|(index, line)| {
            let line = line.trim_start();
            let declaration = line
                .strip_prefix("component ")
                .or_else(|| line.strip_prefix("fn "))?;
            let declared_name = declaration
                .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .next()?;
            (declared_name == name)
                .then(|| expanded.locations.get(index))
                .flatten()
        })
        .last();
    if let Some(location) = prior {
        diagnostic.related.push(Diagnostic {
            source: location.source.clone(),
            line: location.line,
            column: 1,
            message: format!("previous declaration of `{name}` is here"),
            related: Vec::new(),
        });
    }
}

pub(crate) fn expand_ame_file(
    path: &std::path::Path,
    is_root: bool,
    visited: &mut HashSet<PathBuf>,
    active: &mut HashSet<PathBuf>,
    total_bytes: &mut usize,
    sandbox_root: Option<&std::path::Path>,
) -> Result<ExpandedAmeFile, Diagnostic> {
    const MAX_IMPORT_BYTES: usize = 8 * 1024 * 1024;
    const MAX_IMPORT_DEPTH: usize = 32;
    const MAX_IMPORT_FILES: usize = 256;
    if active.len() >= MAX_IMPORT_DEPTH {
        return Err(import_diagnostic(
            path,
            1,
            "import nesting exceeds 32 files",
        ));
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|error| import_diagnostic(path, 1, &format!("cannot resolve import: {error}")))?;
    if active.contains(&canonical) {
        return Err(import_diagnostic(path, 1, "cyclic `.ame` import detected"));
    }
    if !visited.contains(&canonical) && visited.len() >= MAX_IMPORT_FILES {
        return Err(import_diagnostic(
            path,
            1,
            "import graph exceeds the 256-file limit",
        ));
    }
    if !visited.insert(canonical.clone()) {
        return Ok(ExpandedAmeFile::default());
    }
    active.insert(canonical.clone());
    let remaining_bytes = MAX_IMPORT_BYTES.saturating_sub(*total_bytes);
    let mut bytes = Vec::with_capacity(remaining_bytes.min(8 * 1024));
    std::fs::File::open(&canonical)
        .map_err(|error| import_diagnostic(&canonical, 1, &format!("cannot read file: {error}")))?
        .take((remaining_bytes as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| import_diagnostic(&canonical, 1, &format!("cannot read file: {error}")))?;
    if bytes.len() > remaining_bytes {
        active.remove(&canonical);
        return Err(import_diagnostic(
            &canonical,
            1,
            "combined imported source exceeds 8 MiB",
        ));
    }
    *total_bytes += bytes.len();
    let source = String::from_utf8(bytes).map_err(|error| {
        import_diagnostic(
            &canonical,
            1,
            &format!("source file is not valid UTF-8: {error}"),
        )
    })?;

    let mut own_lines = Vec::new();
    let mut imported_lines = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let trimmed = line.trim();
        if let Some(specifier) = parse_import_line(trimmed) {
            let parent = canonical
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."));
            let child = match sandbox_root {
                Some(root) => resolve_sandboxed_import(root, parent, specifier)
                    .map_err(|message| import_diagnostic(&canonical, index + 1, &message))?,
                None => parent.join(specifier),
            };
            let contents =
                expand_ame_file(&child, false, visited, active, total_bytes, sandbox_root)?;
            for (line, location) in contents.text.lines().zip(contents.locations) {
                imported_lines.push((line.to_owned(), location));
            }
        } else {
            if !is_root && trimmed.starts_with("app ") {
                active.remove(&canonical);
                return Err(import_diagnostic(
                    &canonical,
                    index + 1,
                    "imported files must contain declarations, not an `app` block",
                ));
            }
            own_lines.push((
                line.to_owned(),
                SourceLocation {
                    source: canonical.display().to_string(),
                    line: index + 1,
                },
            ));
        }
    }
    active.remove(&canonical);
    if is_root && !imported_lines.is_empty() {
        let app_open = own_lines
            .iter()
            .position(|(line, _)| line.trim_start().starts_with("app ") && line.contains('{'))
            .ok_or_else(|| {
                import_diagnostic(&canonical, 1, "root source must declare `app Name {`")
            })?;
        let (app_line, app_location) = own_lines.remove(app_open);
        let Some(brace) = app_line.find('{').map(|index| index + 1) else {
            return Err(import_diagnostic(
                &canonical,
                app_location.line,
                "root source must declare `app Name {`",
            ));
        };
        let before = app_line[..brace].to_owned();
        let after = app_line[brace..].to_owned();
        let mut insertion = Vec::with_capacity(imported_lines.len() + 2);
        insertion.push((before, app_location.clone()));
        insertion.append(&mut imported_lines);
        insertion.push((after, app_location));
        own_lines.splice(app_open..app_open, insertion);
    } else if !is_root {
        imported_lines.append(&mut own_lines);
        own_lines = imported_lines;
    }
    let text = own_lines
        .iter()
        .map(|(line, _)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let locations = own_lines
        .into_iter()
        .map(|(_, location)| location)
        .collect();
    Ok(ExpandedAmeFile { text, locations })
}

pub(crate) fn parse_import_line(line: &str) -> Option<&str> {
    let mut quoted = false;
    let mut escaped = false;
    let comment_start = line.char_indices().find_map(|(index, character)| {
        if escaped {
            escaped = false;
            return None;
        }
        if character == '\\' && quoted {
            escaped = true;
            return None;
        }
        if character == '"' {
            quoted = !quoted;
            return None;
        }
        (character == '/' && !quoted && line[index..].starts_with("//")).then_some(index)
    });
    let line = comment_start.map_or(line, |index| &line[..index]).trim();
    let body = line.strip_prefix("import ")?.strip_suffix(';')?.trim();
    let path = body.strip_prefix('"')?.strip_suffix('"')?;
    (!path.is_empty() && !path.contains(['\\', '"'])).then_some(path)
}

pub(crate) fn import_diagnostic(path: &std::path::Path, line: usize, message: &str) -> Diagnostic {
    Diagnostic {
        source: path.display().to_string(),
        line,
        column: 1,
        message: message.to_owned(),
        related: Vec::new(),
    }
}

/// Resolve a relative import against the importing file's directory, refusing
/// any target that resolves outside `root`. `root` must already be canonical;
/// `base` is the canonical directory of the importing file.
///
/// Two checks are combined: a lexical containment check (which catches `..`
/// traversal even when the target does not exist yet) and a canonical check
/// (which catches symlinks inside the root that point outside it). REQ-498.
fn resolve_sandboxed_import(
    root: &std::path::Path,
    base: &std::path::Path,
    specifier: &str,
) -> Result<PathBuf, String> {
    if std::path::Path::new(specifier).is_absolute() {
        return Err(format!(
            "import \"{specifier}\" must be relative inside the sandbox root {}",
            root.display()
        ));
    }
    let candidate = base.join(specifier);
    let escaped = || {
        format!(
            "import \"{specifier}\" escapes the sandbox root {}",
            root.display()
        )
    };
    let lexical = lexical_normalize(&candidate).ok_or_else(escaped)?;
    if !lexical.starts_with(root) {
        return Err(escaped());
    }
    if let Ok(canonical) = std::fs::canonicalize(&candidate)
        && !canonical.starts_with(root)
    {
        return Err(escaped());
    }
    Ok(candidate)
}

/// Collapse `.` and `..` components without touching the filesystem.
/// `None` means the path walked above the filesystem root.
fn lexical_normalize(path: &std::path::Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(std::path::MAIN_SEPARATOR.to_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                let has_normal = normalized
                    .components()
                    .any(|c| matches!(c, Component::Normal(_)));
                if !has_normal || !normalized.pop() {
                    return None;
                }
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    Some(normalized)
}
