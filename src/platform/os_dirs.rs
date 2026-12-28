//! Well-known OS directory discovery (`app_config_dir` / `app_cache_dir` / `app_data_dir` / `downloads_dir`) (#888).

use std::path::PathBuf;

/// Resolves standard OS directories from explicit environment variable values.
pub fn resolve_xdg_or_home_dir(
    xdg_value: Option<&str>,
    home: Option<&str>,
    fallback_suffix: &str,
) -> Option<PathBuf> {
    if let Some(dir) = xdg_value.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    home.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|h| PathBuf::from(h).join(fallback_suffix))
}

/// Returns the user's configuration directory according to OS-standard conventions.
pub fn app_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return resolve_xdg_or_home_dir(
            None,
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            "Library/Application Support",
        );
    }
    #[cfg(target_os = "windows")]
    {
        return std::env::var_os("APPDATA").map(PathBuf::from);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolve_xdg_or_home_dir(
            std::env::var_os("XDG_CONFIG_HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            ".config",
        )
    }
}

/// Returns the user's cache directory according to OS-standard conventions.
pub fn app_cache_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return resolve_xdg_or_home_dir(
            None,
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            "Library/Caches",
        );
    }
    #[cfg(target_os = "windows")]
    {
        return std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolve_xdg_or_home_dir(
            std::env::var_os("XDG_CACHE_HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            ".cache",
        )
    }
}

/// Returns the user's persistent application data directory according to OS-standard conventions.
pub fn app_data_dir() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        return resolve_xdg_or_home_dir(
            None,
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            "Library/Application Support",
        );
    }
    #[cfg(target_os = "windows")]
    {
        return std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("APPDATA"))
            .map(PathBuf::from);
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        resolve_xdg_or_home_dir(
            std::env::var_os("XDG_DATA_HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            ".local/share",
        )
    }
}

/// Returns the user's Downloads directory according to OS-standard conventions.
pub fn downloads_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        return std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Downloads"));
    }
    #[cfg(not(target_os = "windows"))]
    {
        resolve_xdg_or_home_dir(
            std::env::var_os("XDG_DOWNLOAD_DIR")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
            std::env::var_os("HOME")
                .map(|v| v.to_string_lossy().into_owned())
                .as_deref(),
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
}
