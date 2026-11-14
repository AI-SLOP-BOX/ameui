//! Source-file loading, import expansion, and file-watcher support.

use super::*;
use notify::{RecursiveMode, Watcher};
use std::{
    io::Read,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, Sender},
    },
    thread,
    time::Duration,
};

pub(super) fn collect_import_dependencies(root: &std::path::Path) -> Vec<PathBuf> {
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

pub(super) fn read_watch_source(path: &std::path::Path) -> Option<String> {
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

pub(super) fn register_import_directories(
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
    const PARSER_STACK_SIZE: usize = 64 * 1024 * 1024;
    // Parse on a bounded, known-size worker stack for every source: small
    // host call sites may run on tiny threads, and parser frames are large.
    // Parsing inline here would overflow minimal stacks on deep sources.
    let error_source = source_name.clone();
    let worker_result: Result<Result<AmeRuntime, Diagnostic>, String> =
        std::thread::scope(|scope| {
            let worker = std::thread::Builder::new()
                .name("ame-parser".to_owned())
                .stack_size(PARSER_STACK_SIZE)
                .spawn_scoped(scope, move || parser::parse(source_name, source))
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

/// Compile an `.ame` file with declaration fragments from relative imports.
/// Imported files contain `enum`, `component`, `record`, or `action` declarations;
/// the root file owns the single `app` declaration.
pub fn compile_file(path: impl AsRef<std::path::Path>) -> Result<AmeRuntime, Diagnostic> {
    compile_file_with_dependencies(path).map(|(runtime, _)| runtime)
}

/// Compile an `.ame` file and return the canonical source files used by its
/// relative import graph. Packagers can preserve the project graph without
/// reparsing import syntax themselves.
pub fn compile_file_with_dependencies(
    path: impl AsRef<std::path::Path>,
) -> Result<(AmeRuntime, Vec<PathBuf>), Diagnostic> {
    let path = path.as_ref();
    let mut visited = HashSet::new();
    let mut active = HashSet::new();
    let mut total_bytes = 0usize;
    let expanded = expand_ame_file(path, true, &mut visited, &mut active, &mut total_bytes)?;
    let runtime =
        parser::parse(path.display().to_string(), &expanded.text).map_err(|mut diagnostic| {
            let flattened_line = diagnostic.line;
            remap_expanded_diagnostic(&mut diagnostic, &expanded.locations);
            add_previous_declaration_location(&mut diagnostic, &expanded, flattened_line);
            diagnostic
        })?;
    let mut dependencies = visited.into_iter().collect::<Vec<_>>();
    dependencies.sort();
    Ok((runtime, dependencies))
}

#[derive(Default)]
pub(super) struct ExpandedAmeFile {
    pub(super) text: String,
    pub(super) locations: Vec<SourceLocation>,
}

#[derive(Clone)]
pub(super) struct SourceLocation {
    pub(super) source: String,
    pub(super) line: usize,
}

pub(super) fn remap_expanded_diagnostic(diagnostic: &mut Diagnostic, locations: &[SourceLocation]) {
    if let Some(index) = diagnostic.line.checked_sub(1) {
        if index >= locations.len() {
            debug_assert!(
                false,
                "expanded `.ame` diagnostic line {} has no source mapping ({} lines)",
                diagnostic.line,
                locations.len()
            );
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

pub(super) fn add_previous_declaration_location(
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

pub(super) fn expand_ame_file(
    path: &std::path::Path,
    is_root: bool,
    visited: &mut HashSet<PathBuf>,
    active: &mut HashSet<PathBuf>,
    total_bytes: &mut usize,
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
            let child = canonical
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join(specifier);
            let contents = expand_ame_file(&child, false, visited, active, total_bytes)?;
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

pub(super) fn parse_import_line(line: &str) -> Option<&str> {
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

pub(super) fn import_diagnostic(path: &std::path::Path, line: usize, message: &str) -> Diagnostic {
    Diagnostic {
        source: path.display().to_string(),
        line,
        column: 1,
        message: message.to_owned(),
        related: Vec::new(),
    }
}

pub(super) fn watch_source(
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

pub fn compile_with_sources(
    root_name: impl Into<String>,
    root_source: &str,
    modules: &[(&str, &str)],
) -> Result<AmeRuntime, Diagnostic> {
    let root_name = root_name.into();
    let mut imported_lines = Vec::new();
    for (module_name, module_source) in modules {
        for (index, line) in module_source.lines().enumerate() {
            if parse_import_line(line.trim()).is_none() {
                imported_lines.push((
                    line.to_owned(),
                    SourceLocation {
                        source: (*module_name).to_owned(),
                        line: index + 1,
                    },
                ));
            }
        }
    }

    let mut own_lines: Vec<(String, SourceLocation)> = Vec::new();
    let mut first_import_pos = None;

    for (index, line) in root_source.lines().enumerate() {
        if parse_import_line(line.trim()).is_some() {
            if first_import_pos.is_none() {
                first_import_pos = Some(own_lines.len());
            }
        } else {
            own_lines.push((
                line.to_owned(),
                SourceLocation {
                    source: root_name.clone(),
                    line: index + 1,
                },
            ));
        }
    }

    if !imported_lines.is_empty() {
        let insert_idx = first_import_pos.unwrap_or(own_lines.len());
        own_lines.splice(insert_idx..insert_idx, imported_lines);
    }

    let text = own_lines
        .iter()
        .map(|(line, _)| line.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let locations = own_lines
        .into_iter()
        .map(|(_, location)| location)
        .collect::<Vec<_>>();

    parser::parse(root_name, &text).map_err(|mut diagnostic| {
        let flattened_line = diagnostic.line;
        remap_expanded_diagnostic(&mut diagnostic, &locations);
        add_previous_declaration_location(
            &mut diagnostic,
            &ExpandedAmeFile { text, locations },
            flattened_line,
        );
        diagnostic
    })
}
