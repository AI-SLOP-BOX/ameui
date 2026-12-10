//! Host-side filesystem adapter for the AmeUI filer flagship.
//!
//! `ame_ui::filer_model` is deliberately pure (no OS I/O). This module is the
//! thin, panic-free boundary that turns `std::fs` into `Vec<FileEntry>` and
//! performs the optional, gated "Reveal in Finder" style open. Everything here
//! is total: a permission error, a vanished file or a hostile timestamp yields
//! a sensible default instead of unwinding through the event loop.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ame_ui::filer_model::{FileEntry, FileKind};

/// Upper bound on thumbnails generated for one directory listing. Decoding a
/// few hundred images synchronously on navigation would make the filer feel
/// sluggish; rows past this cap simply use the glyph fallback.
pub const MAX_THUMBNAILS: usize = 160;

/// Pick the first directory that actually exists: `$PWD` (handy when launched
/// from a terminal), then the user's home, then the filesystem root.
pub fn initial_directory() -> PathBuf {
    let candidates = std::env::var_os("PWD")
        .map(PathBuf::from)
        .into_iter()
        .chain(std::env::var_os("HOME").map(PathBuf::from))
        .chain(std::env::home_dir());
    for candidate in candidates {
        if candidate.is_dir() {
            return candidate;
        }
    }
    PathBuf::from(std::path::MAIN_SEPARATOR.to_string())
}

/// Unix dot-file rule. A leading dot is the only hidden signal we use; macOS
/// `UF_HIDDEN` and Windows' `FILE_ATTRIBUTE_HIDDEN` are intentionally not read
/// so this adapter stays portable and dependency-free.
pub fn is_hidden_name(name: &str) -> bool {
    name.starts_with('.') && name != "." && name != ".."
}

/// Convert a `SystemTime` into signed Unix epoch milliseconds. Pre-1970
/// timestamps remain negative; out-of-range values saturate rather than panic.
pub fn modified_ms_from(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => {
            let behind = error.duration().as_millis();
            i64::try_from(behind)
                .map(|value| -value)
                .unwrap_or(i64::MIN)
        }
    }
}

/// Howard Hinnant's days-from-civil inverse: days since 1970-01-01 -> Y/M/D.
/// Pure integer arithmetic, valid for the whole `i64` millisecond range.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    (year + i64::from(month <= 2), month as u32, day as u32)
}

/// Stable `YYYY-MM-DD HH:MM` UTC label for a modified_ms value. No locale,
/// clock or timezone database is consulted, so the output is reproducible in
/// tests and identical on every host.
pub fn format_modified(modified_ms: i64) -> String {
    const DAY_MS: i64 = 86_400_000;
    let days = modified_ms.div_euclid(DAY_MS);
    let second_of_day = modified_ms.rem_euclid(DAY_MS) / 1000;
    let (year, month, day) = civil_from_days(days);
    let hour = second_of_day / 3600;
    let minute = (second_of_day % 3600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// Walk one directory. Directories are classified explicitly (extension-based
/// classification can never discover them) and every I/O error degrades to an
/// empty/default value rather than propagating.
pub fn read_entries(dir: &Path) -> Vec<FileEntry> {
    let Ok(handle) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in handle.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let is_hidden = is_hidden_name(&name);
        let path = item.path();
        let metadata = item.metadata().ok();
        let is_dir = metadata.as_ref().is_some_and(|meta| meta.is_dir());
        let kind = if is_dir {
            FileKind::Directory
        } else {
            FileKind::from_path(&path)
        };
        let size_bytes = metadata
            .as_ref()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len())
            .unwrap_or(0);
        let modified_ms = metadata
            .as_ref()
            .and_then(|meta| meta.modified().ok())
            .map(modified_ms_from)
            .unwrap_or(0);
        entries.push(FileEntry {
            name,
            path,
            kind,
            size_bytes,
            modified_ms,
            is_hidden,
            selected: false,
        });
    }
    entries
}

/// Whether a real OS open was requested through the `AME_FILER_LIVE=1` opt-in.
/// The default is a safe dry run: Enter records the path in `last_open` but
/// never spawns a process.
pub fn live_backend() -> bool {
    std::env::var("AME_FILER_LIVE").ok().as_deref() == Some("1")
}

/// Best-effort native open. Returns `true` only when a process was spawned;
/// failure is logged and swallowed so the UI never crashes on a bad association.
pub fn open_live(path: &Path) -> bool {
    let spawned = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(path).spawn()
    } else if cfg!(target_os = "windows") {
        std::process::Command::new("explorer.exe").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path).spawn()
    };
    match spawned {
        Ok(_) => true,
        Err(error) => {
            eprintln!("ame filer: could not open {}: {error}", path.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_modified_is_stable_utc() {
        assert_eq!(format_modified(0), "1970-01-01 00:00");
        assert_eq!(format_modified(86_400_000), "1970-01-02 00:00");
        assert_eq!(format_modified(-86_400_000), "1969-12-31 00:00");
        assert_eq!(format_modified(1_700_000_000_000), "2023-11-14 22:13");
    }

    #[test]
    fn hidden_name_rule_ignores_dot_entries() {
        assert!(is_hidden_name(".DS_Store"));
        assert!(!is_hidden_name("notes.md"));
        assert!(!is_hidden_name("."));
        assert!(!is_hidden_name(".."));
    }
}
