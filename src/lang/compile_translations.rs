use super::*;

pub(super) fn compile_with_edition_and_translations(
    source_name: String,
    source: &str,
    edition: AmeEdition,
    external: Option<&parser::ExternalTranslations>,
) -> Result<AmeRuntime, Diagnostic> {
    if external.is_none() {
        return compile_with_edition(source_name, source, edition);
    }
    if source.len() > 8 * 1024 * 1024 {
        return Err(Diagnostic {
            source: source_name,
            line: 1,
            column: 1,
            message: "source exceeds the 8 MiB limit".to_owned(),
            related: Vec::new(),
        });
    }
    #[cfg(target_arch = "wasm32")]
    {
        parser::parse_with_edition_and_translations(source_name, source, edition, external)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        const PARSER_STACK_SIZE: usize = 64 * 1024 * 1024;
        let error_source = source_name.clone();
        let external_owned = external.cloned();
        let worker_result: Result<Result<AmeRuntime, Diagnostic>, String> =
            std::thread::scope(|scope| {
                let worker = std::thread::Builder::new()
                    .name("ame-parser".to_owned())
                    .stack_size(PARSER_STACK_SIZE)
                    .spawn_scoped(scope, move || {
                        parser::parse_with_edition_and_translations(
                            source_name,
                            source,
                            edition,
                            external_owned.as_ref(),
                        )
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

pub(super) fn load_external_translations(
    sources: &ExternalTranslationSources,
) -> Result<parser::ExternalTranslations, Diagnostic> {
    let mut merged = parser::ExternalTranslations::default();
    for ame_path in &sources.ame_files {
        let source_name = ame_path.display().to_string();
        let raw = std::fs::read_to_string(ame_path).map_err(|error| Diagnostic {
            source: source_name.clone(),
            line: 1,
            column: 1,
            message: format!("failed to read translations `{source_name}`: {error}"),
            related: Vec::new(),
        })?;
        let parsed = parser::parse_external_translations_ame(source_name, &raw)?;
        for (locale, entries) in parsed.catalogs {
            merged.catalogs.entry(locale).or_default().extend(entries);
        }
        if merged.locale_binding.is_none() && merged.literal_locale.is_none() {
            merged.locale_binding = parsed.locale_binding;
            merged.literal_locale = parsed.literal_locale;
        }
        if merged.fallback_locale.is_none() {
            merged.fallback_locale = parsed.fallback_locale;
        }
    }
    for dir in &sources.locales_dirs {
        let dir_str = dir.display().to_string();
        let read_dir = std::fs::read_dir(dir).map_err(|error| Diagnostic {
            source: dir_str.clone(),
            line: 1,
            column: 1,
            message: format!("failed to read locales directory `{dir_str}`: {error}"),
            related: Vec::new(),
        })?;
        let mut json_paths: Vec<PathBuf> = read_dir
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("json"))
            .collect();
        json_paths.sort();
        if json_paths.is_empty() {
            return Err(Diagnostic {
                source: dir_str.clone(),
                line: 1,
                column: 1,
                message: format!("locales directory `{dir_str}` contains no `.json` files"),
                related: Vec::new(),
            });
        }
        for json_path in json_paths {
            let path_str = json_path.display().to_string();
            let Some(locale) = json_path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            if !parser::valid_locale_tag(&locale) {
                return Err(Diagnostic {
                    source: path_str.clone(),
                    line: 1,
                    column: 1,
                    message: format!(
                        "invalid locale filename `{locale}.json`: locale tags must be 1–64 ASCII letters, digits, or hyphens"
                    ),
                    related: Vec::new(),
                });
            }
            const MAX_LOCALE_BYTES: u64 = 16 * 1024 * 1024;
            if std::fs::metadata(&json_path).map(|m| m.len()).unwrap_or(0) > MAX_LOCALE_BYTES {
                return Err(Diagnostic {
                    source: path_str.clone(),
                    line: 1,
                    column: 1,
                    message: format!("locale file `{path_str}` exceeds 16 MiB limit"),
                    related: Vec::new(),
                });
            }
            let raw = std::fs::read_to_string(&json_path).map_err(|error| Diagnostic {
                source: path_str.clone(),
                line: 1,
                column: 1,
                message: format!("failed to read locale `{path_str}`: {error}"),
                related: Vec::new(),
            })?;
            let parsed: serde_json::Value =
                serde_json::from_str(&raw).map_err(|error| Diagnostic {
                    source: path_str.clone(),
                    line: 1,
                    column: 1,
                    message: format!("invalid JSON in `{path_str}`: {error}"),
                    related: Vec::new(),
                })?;
            let Some(obj) = parsed.as_object() else {
                return Err(Diagnostic {
                    source: path_str.clone(),
                    line: 1,
                    column: 1,
                    message: format!("locale `{path_str}` must be a JSON object"),
                    related: Vec::new(),
                });
            };
            let catalog = merged.catalogs.entry(locale).or_default();
            for (key, value) in obj {
                // Skip host metadata keys (e.g. `_meta`) so `--locales`
                // can check the same JSON files that host loaders consume.
                if key.starts_with('_') {
                    continue;
                }
                if key.is_empty() || key.len() > 128 {
                    return Err(Diagnostic {
                        source: path_str.clone(),
                        line: 1,
                        column: 1,
                        message: format!("invalid translation key `{key}` in `{path_str}`"),
                        related: Vec::new(),
                    });
                }
                let entry = if let Some(text) = value.as_str() {
                    super::TranslationEntry::Plain(text.to_owned())
                } else if let Some(plural_obj) = value.as_object() {
                    for (branch_key, branch_val) in plural_obj {
                        if !matches!(
                            branch_key.as_str(),
                            "zero" | "one" | "two" | "few" | "many" | "other"
                        ) {
                            return Err(Diagnostic {
                                source: path_str.clone(),
                                line: 1,
                                column: 1,
                                message: format!(
                                    "unknown plural branch `{branch_key}` for translation `{key}` in `{path_str}`"
                                ),
                                related: Vec::new(),
                            });
                        }
                        if !branch_val.is_string() {
                            return Err(Diagnostic {
                                source: path_str.clone(),
                                line: 1,
                                column: 1,
                                message: format!(
                                    "plural branch `{branch_key}` for translation `{key}` in `{path_str}` must be a string"
                                ),
                                related: Vec::new(),
                            });
                        }
                    }
                    let str_field = |name: &str| {
                        plural_obj
                            .get(name)
                            .and_then(|v| v.as_str())
                            .map(str::to_owned)
                    };
                    let Some(other) = str_field("other") else {
                        return Err(Diagnostic {
                            source: path_str.clone(),
                            line: 1,
                            column: 1,
                            message: format!(
                                "plural translation `{key}` in `{path_str}` requires an `other` branch"
                            ),
                            related: Vec::new(),
                        });
                    };
                    super::TranslationEntry::Plural(super::PluralForms {
                        zero: str_field("zero"),
                        one: str_field("one"),
                        two: str_field("two"),
                        few: str_field("few"),
                        many: str_field("many"),
                        other,
                    })
                } else {
                    return Err(Diagnostic {
                        source: path_str.clone(),
                        line: 1,
                        column: 1,
                        message: format!(
                            "translation `{key}` in `{path_str}` must be a string or plural object"
                        ),
                        related: Vec::new(),
                    });
                };
                catalog.insert(key.clone(), entry);
            }
        }
    }
    if merged.fallback_locale.is_none() && !merged.catalogs.is_empty() {
        let fallback = if merged.catalogs.contains_key("en") {
            "en".to_owned()
        } else {
            let mut keys: Vec<&str> = merged.catalogs.keys().map(String::as_str).collect();
            keys.sort_unstable();
            keys[0].to_owned()
        };
        merged.fallback_locale = Some(fallback.clone());
        if merged.locale_binding.is_none() && merged.literal_locale.is_none() {
            merged.literal_locale = Some(fallback);
        }
    }
    Ok(merged)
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
        if let Some(location) = locations.get(index) {
            diagnostic.source.clone_from(&location.source);
            diagnostic.line = location.line;
        } else if let Some(last) = locations.last() {
            diagnostic.source.clone_from(&last.source);
            diagnostic.line = last.line;
        } else {
            // Empty or comment-only source: keep the caller-provided root
            // `diagnostic.source` and original message, clamping line/column.
            diagnostic.line = 1;
            diagnostic.column = diagnostic.column.max(1);
            return;
        }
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
    root_source: Option<&str>,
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
    let source = match (is_root, root_source) {
        (true, Some(source)) => source.to_owned(),
        _ => {
            let mut bytes = Vec::with_capacity(remaining_bytes.min(8 * 1024));
            std::fs::File::open(&canonical)
                .map_err(|error| {
                    import_diagnostic(&canonical, 1, &format!("cannot read file: {error}"))
                })?
                .take((remaining_bytes as u64).saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(|error| {
                    import_diagnostic(&canonical, 1, &format!("cannot read file: {error}"))
                })?;
            if bytes.len() > remaining_bytes {
                active.remove(&canonical);
                return Err(import_diagnostic(
                    &canonical,
                    1,
                    "combined imported source exceeds 8 MiB",
                ));
            }
            String::from_utf8(bytes).map_err(|error| {
                import_diagnostic(
                    &canonical,
                    1,
                    &format!("source file is not valid UTF-8: {error}"),
                )
            })?
        }
    };
    if source.len() > remaining_bytes {
        active.remove(&canonical);
        return Err(import_diagnostic(
            &canonical,
            1,
            "combined imported source exceeds 8 MiB",
        ));
    }
    *total_bytes += source.len();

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
            let contents = expand_ame_file(
                &child,
                false,
                None,
                visited,
                active,
                total_bytes,
                sandbox_root,
            )?;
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
                    source: display_path_without_verbatim(&canonical),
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

pub(crate) fn display_path_without_verbatim(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text
    }
}

pub(crate) fn import_diagnostic(path: &std::path::Path, line: usize, message: &str) -> Diagnostic {
    Diagnostic {
        source: display_path_without_verbatim(path),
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

#[cfg(test)]
mod verbatim_path_tests {
    use super::display_path_without_verbatim;
    use std::path::Path;

    #[test]
    fn display_path_strips_windows_verbatim_prefix() {
        assert_eq!(
            display_path_without_verbatim(Path::new(r"\\?\Z:\tmp\app.ame")),
            r"Z:\tmp\app.ame"
        );
        assert_eq!(
            display_path_without_verbatim(Path::new(r"\\?\UNC\srv\share\app.ame")),
            r"\\srv\share\app.ame"
        );
        assert_eq!(
            display_path_without_verbatim(Path::new("/tmp/app.ame")),
            "/tmp/app.ame"
        );
    }

    #[test]
    fn remap_expanded_diagnostic_preserves_root_source_when_empty() {
        let mut diag = crate::lang::Diagnostic {
            source: "empty.ame".to_owned(),
            line: 1,
            column: 1,
            message: "expected `app`".to_owned(),
            related: Vec::new(),
        };
        super::remap_expanded_diagnostic(&mut diag, &[]);
        assert_eq!(diag.source, "empty.ame");
        assert_eq!(diag.line, 1);
        assert_eq!(diag.message, "expected `app`");
    }
}
