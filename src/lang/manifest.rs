use std::path::Path;

use super::Diagnostic;

/// The parser and runtime semantics selected for an `.ame` project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AmeEdition {
    /// Unversioned source keeps the original Ame dialect.
    Legacy,
    /// First pinned language edition. New breaking syntax belongs in a later edition.
    Edition2026,
}

impl AmeEdition {
    pub const CURRENT: Self = Self::Edition2026;

    pub const fn label(self) -> &'static str {
        match self {
            Self::Legacy => "legacy",
            Self::Edition2026 => "2026",
        }
    }
}

/// Find the nearest `ame.toml` and resolve the language edition. Existing
/// standalone `.ame` files without a project manifest keep the legacy dialect.
pub(super) fn edition_for_source(path: &Path) -> Result<AmeEdition, Diagnostic> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let Some(manifest) = find_manifest(directory) else {
        return Ok(AmeEdition::Legacy);
    };

    let source = std::fs::read_to_string(&manifest).map_err(|error| Diagnostic {
        source: manifest.display().to_string(),
        line: 1,
        column: 1,
        message: format!("could not read Ame project manifest: {error}"),
        related: Vec::new(),
    })?;
    #[cfg(not(feature = "compiler"))]
    let edition = {
        let _ = &manifest;
        let _ = &source;
        "legacy".to_owned()
    };
    #[cfg(feature = "compiler")]
    let edition = {
        let document = source.parse::<toml_edit::DocumentMut>().map_err(|error| {
            let location = error
                .span()
                .map(|span| span.start)
                .unwrap_or_default()
                .min(source.len());
            manifest_error_at(
                &manifest,
                &source,
                location,
                &format!("invalid Ame project manifest: {error}"),
            )
        })?;
        let Some(language_item) = document.get("language") else {
            // `ame.toml` may exist for project metadata or other tools. Keep such
            // projects on the original dialect until they explicitly opt in.
            return Ok(AmeEdition::Legacy);
        };
        let language = language_item
            .as_table()
            .ok_or_else(|| manifest_error(&manifest, "`[language]` must be a table"))?;
        // Reject misspelled settings instead of silently compiling with an
        // unintended dialect; unrelated manifest tables remain available to tools.
        if let Some((key, _)) = language.iter().find(|(key, _)| *key != "edition") {
            return Err(manifest_error(
                &manifest,
                &format!("unknown `[language]` setting `{key}`; supported setting: `edition`"),
            ));
        }
        let edition_item = language
            .get("edition")
            .ok_or_else(|| manifest_error(&manifest, "expected `[language] edition = \"2026\"`"))?;
        edition_item
            .as_str()
            .map(str::to_owned)
            .or_else(|| edition_item.as_integer().map(|value| value.to_string()))
            .ok_or_else(|| {
                manifest_error(&manifest, "language edition must be a string or integer")
            })?
    };

    match edition.as_str() {
        "legacy" => Ok(AmeEdition::Legacy),
        "2026" => Ok(AmeEdition::Edition2026),
        _ => Err(manifest_error(
            &manifest,
            &format!(
                "unsupported Ame language edition `{edition}`; this compiler supports `legacy` and `2026`"
            ),
        )),
    }
}

fn find_manifest(directory: &Path) -> Option<std::path::PathBuf> {
    directory
        .ancestors()
        .map(|ancestor| ancestor.join("ame.toml"))
        .find(|candidate| candidate.is_file())
}

fn manifest_error(path: &Path, message: &str) -> Diagnostic {
    Diagnostic {
        source: path.display().to_string(),
        line: 1,
        column: 1,
        message: message.to_owned(),
        related: Vec::new(),
    }
}

#[cfg(feature = "compiler")]
fn manifest_error_at(path: &Path, source: &str, offset: usize, message: &str) -> Diagnostic {
    let offset = (0..=offset)
        .rev()
        .find(|&index| source.is_char_boundary(index))
        .unwrap_or(0);
    let prefix = &source[..offset];
    let line = prefix.bytes().filter(|&byte| byte == b'\n').count() + 1;
    let column = prefix
        .rsplit('\n')
        .next()
        .map_or(1, |line| line.chars().count() + 1);
    Diagnostic {
        source: path.display().to_string(),
        line,
        column,
        message: message.to_owned(),
        related: Vec::new(),
    }
}
