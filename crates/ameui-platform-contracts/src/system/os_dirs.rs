//! Well-known OS directory discovery (`app_config_dir` / `app_cache_dir` / `app_data_dir` / `downloads_dir`) (#888).

use std::ffi::OsStr;
use std::path::PathBuf;

/// Resolves standard OS directories from explicit environment variable values.
pub fn resolve_xdg_or_home_dir(
    xdg_value: Option<&str>,
    home: Option<&str>,
    fallback_suffix: &str,
) -> Option<PathBuf> {
    resolve_xdg_or_home_os_dir(
        xdg_value
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(OsStr::new),
        home.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(OsStr::new),
        fallback_suffix,
    )
}

fn resolve_xdg_or_home_os_dir(
    xdg_value: Option<&OsStr>,
    home: Option<&OsStr>,
    fallback_suffix: &str,
) -> Option<PathBuf> {
    if let Some(dir) = xdg_value.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    home.filter(|value| !value.is_empty())
        .map(|h| PathBuf::from(h).join(fallback_suffix))
}

fn env_dir(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

/// Returns the user's configuration directory according to OS-standard conventions.
pub fn app_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return resolve_xdg_or_home_os_dir(
            None,
            env_dir("HOME").as_deref(),
            "Library/Application Support",
        );
    }
    #[cfg(target_os = "windows")]
    {
        return env_dir("APPDATA").map(PathBuf::from);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolve_xdg_or_home_os_dir(
            env_dir("XDG_CONFIG_HOME").as_deref(),
            env_dir("HOME").as_deref(),
            ".config",
        )
    }
}

/// Returns the user's cache directory according to OS-standard conventions.
pub fn app_cache_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return resolve_xdg_or_home_os_dir(
            None,
            env_dir("HOME").as_deref(),
            "Library/Caches",
        );
    }
    #[cfg(target_os = "windows")]
    {
        return env_dir("LOCALAPPDATA").map(PathBuf::from);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolve_xdg_or_home_os_dir(
            env_dir("XDG_CACHE_HOME").as_deref(),
            env_dir("HOME").as_deref(),
            ".cache",
        )
    }
}

/// Returns the user's persistent application data directory according to OS-standard conventions.
pub fn app_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return resolve_xdg_or_home_os_dir(
            None,
            env_dir("HOME").as_deref(),
            "Library/Application Support",
        );
    }
    #[cfg(target_os = "windows")]
    {
        return env_dir("LOCALAPPDATA")
            .or_else(|| env_dir("APPDATA"))
            .map(PathBuf::from);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolve_xdg_or_home_os_dir(
            env_dir("XDG_DATA_HOME").as_deref(),
            env_dir("HOME").as_deref(),
            ".local/share",
        )
    }
}

/// Returns the user's Downloads directory according to OS-standard conventions.
pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        return env_dir("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        resolve_xdg_or_home_os_dir(
            env_dir("XDG_DOWNLOAD_DIR").as_deref(),
            env_dir("HOME").as_deref(),
            "Downloads",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_xdg_override_and_home_fallback() {
        assert_eq!(
            resolve_xdg_or_home_dir(Some("/custom/cfg"), Some("/home/u"), ".config"),
            Some(PathBuf::from("/custom/cfg"))
        );
        assert_eq!(
            resolve_xdg_or_home_dir(Some("  "), Some("/home/u"), ".cache"),
            Some(PathBuf::from("/home/u/.cache"))
        );
        assert_eq!(resolve_xdg_or_home_dir(None, None, ".local/share"), None);
    }

    #[cfg(unix)]
    #[test]
    fn preserves_non_utf8_and_empty_environment_paths() {
        use std::os::unix::ffi::OsStrExt;
        let xdg = OsStr::from_bytes(b"/tmp/ame-xdg-\xff");
        assert_eq!(
            resolve_xdg_or_home_os_dir(Some(xdg), None, ".config"),
            Some(PathBuf::from(xdg))
        );
        let home = OsStr::from_bytes(b"/home/user-\xff");
        assert_eq!(
            resolve_xdg_or_home_os_dir(None, Some(home), ".cache"),
            Some(PathBuf::from(home).join(".cache"))
        );
        assert_eq!(
            resolve_xdg_or_home_os_dir(Some(OsStr::new("")), Some(home), ".cache"),
            Some(PathBuf::from(home).join(".cache"))
        );
    }
}
