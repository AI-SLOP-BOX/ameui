use super::*;

#[cfg(feature = "watch")]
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

#[cfg(feature = "watch")]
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

#[cfg(feature = "watch")]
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
        parser::parse_with_edition(source_name, source, edition)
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

/// External translation catalogs loaded alongside an `.ame` file (for example
/// via `amec check --translations gen.ame` or `--locales locales/`).
#[derive(Clone, Debug, Default)]
pub struct ExternalTranslationSources {
    pub ame_files: Vec<PathBuf>,
    pub locales_dirs: Vec<PathBuf>,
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
pub fn compile_file_with_translations(
    path: impl AsRef<std::path::Path>,
    sources: &ExternalTranslationSources,
) -> Result<AmeRuntime, Diagnostic> {
    compile_file_inner(
        path.as_ref(),
        None,
        &CompileOptions::default(),
        Some(sources),
    )
}

pub fn compile_file_with_options(
    path: impl AsRef<std::path::Path>,
    options: &CompileOptions,
) -> Result<AmeRuntime, Diagnostic> {
    compile_file_inner(path.as_ref(), None, options, None)
}

/// Compile an `.ame` file using the supplied source text for the root file
/// while still expanding relative `import` declarations from `path`'s
/// directory and honouring the nearest `ame.toml` edition. Used by tooling
/// that already holds the root source in memory (for example live reload).
pub fn compile_file_with_source(
    path: impl AsRef<std::path::Path>,
    source: &str,
) -> Result<AmeRuntime, Diagnostic> {
    compile_file_inner(
        path.as_ref(),
        Some(source),
        &CompileOptions::default(),
        None,
    )
}

/// Like [`compile_file_with_source`], with external translation catalogs.
pub fn compile_file_with_source_and_translations(
    path: impl AsRef<std::path::Path>,
    source: &str,
    sources: &ExternalTranslationSources,
) -> Result<AmeRuntime, Diagnostic> {
    compile_file_inner(
        path.as_ref(),
        Some(source),
        &CompileOptions::default(),
        Some(sources),
    )
}

fn compile_file_inner(
    path: &std::path::Path,
    root_source: Option<&str>,
    options: &CompileOptions,
    external_sources: Option<&ExternalTranslationSources>,
) -> Result<AmeRuntime, Diagnostic> {
    let external = match external_sources {
        Some(sources) if !sources.ame_files.is_empty() || !sources.locales_dirs.is_empty() => {
            Some(load_external_translations(sources)?)
        }
        _ => None,
    };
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
        root_source,
        &mut visited,
        &mut active,
        &mut total_bytes,
        sandbox_root.as_deref(),
    )?;
    compile_with_edition_and_translations(
        display_path_without_verbatim(path),
        &expanded.text,
        edition,
        external.as_ref(),
    )
    .map_err(|mut diagnostic| {
        let flattened_line = diagnostic.line;
        remap_expanded_diagnostic(&mut diagnostic, &expanded.locations);
        add_previous_declaration_location(&mut diagnostic, &expanded, flattened_line);
        diagnostic
    })
}

/// Compile a component/library `.ame` file that has no top-level `app` block (#621).
///
/// Relative imports are expanded and diagnostics are remapped back to the
/// original component file and line number.
pub fn compile_library_file(
    path: impl AsRef<std::path::Path>,
    sources: &ExternalTranslationSources,
) -> Result<AmeRuntime, Diagnostic> {
    let path = path.as_ref();
    let external = if !sources.ame_files.is_empty() || !sources.locales_dirs.is_empty() {
        Some(load_external_translations(sources)?)
    } else {
        None
    };
    let edition = manifest::edition_for_source(path)?;
    super::parser::module_graph::validate_file_graph(path)?.verify()?;
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let mut total_bytes = 0usize;
    let expanded = expand_ame_file(
        path,
        false,
        None,
        &mut visited,
        &mut active,
        &mut total_bytes,
        None,
    )?;
    let source_name = display_path_without_verbatim(path);
    let header_lines = [
        "app __AmeLibCheck {".to_owned(),
        "  window { title: \"LibCheck\" size: 800, 600 min_size: 200, 100 }".to_owned(),
    ];
    let footer_lines = [
        "  view {".to_owned(),
        "    VStack(spacing: 0) {}".to_owned(),
        "  }".to_owned(),
        "}".to_owned(),
    ];
    let mut locations =
        Vec::with_capacity(header_lines.len() + expanded.locations.len() + footer_lines.len());
    for _ in &header_lines {
        locations.push(SourceLocation {
            source: source_name.clone(),
            line: 1,
        });
    }
    locations.extend(expanded.locations.iter().cloned());
    for _ in &footer_lines {
        locations.push(SourceLocation {
            source: source_name.clone(),
            line: 1,
        });
    }
    let wrapped = format!(
        "{}\n{}\n{}",
        header_lines.join("\n"),
        expanded.text,
        footer_lines.join("\n"),
    );
    let synthetic = ExpandedAmeFile {
        text: wrapped,
        locations,
    };
    compile_with_edition_and_translations(source_name, &synthetic.text, edition, external.as_ref())
        .map_err(|mut diagnostic| {
            let flattened_line = diagnostic.line;
            remap_expanded_diagnostic(&mut diagnostic, &synthetic.locations);
            add_previous_declaration_location(&mut diagnostic, &synthetic, flattened_line);
            diagnostic
        })
}

#[path = "compile_translations.rs"]
mod compile_translations;
pub(crate) use compile_translations::*;
