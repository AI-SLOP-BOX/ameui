//! IANA timezone name and UTC offset discovery (#2622).
//!
//! Maps to `NSTimeZone.localTimeZone` on Apple platforms,
//! `java.util.TimeZone.getDefault()` on Android, and `TZ` / `/etc/localtime`
//! on Linux/desktop.

use std::path::Path;

/// Maximum accepted IANA timezone name length.
pub const MAX_TIMEZONE_NAME_LEN: usize = 64;

/// Local timezone information.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimezoneInfo {
    /// IANA identifier such as `Asia/Tokyo` or `UTC`.
    pub iana_name: String,
    /// Offset from UTC in seconds (east positive).
    pub utc_offset_seconds: i32,
}

impl TimezoneInfo {
    /// Returns the offset formatted as `±HH:MM`.
    #[must_use]
    pub fn offset_string(&self) -> String {
        let sign = if self.utc_offset_seconds < 0 {
            '-'
        } else {
            '+'
        };
        let abs = self.utc_offset_seconds.unsigned_abs();
        format!("{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60)
    }
}

/// Errors reported by timezone backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimezoneError {
    Unsupported,
    NotConfigured,
    InvalidName(String),
    InvalidOffset(i32),
    Backend(String),
}

impl std::fmt::Display for TimezoneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("timezone discovery is unsupported on this host"),
            Self::NotConfigured => f.write_str("local timezone is not configured"),
            Self::InvalidName(reason) => write!(f, "invalid timezone name: {reason}"),
            Self::InvalidOffset(offset) => write!(f, "UTC offset out of range: {offset}"),
            Self::Backend(reason) => write!(f, "timezone backend error: {reason}"),
        }
    }
}

impl std::error::Error for TimezoneError {}

/// Validates an IANA timezone identifier (e.g. `Asia/Tokyo`, `UTC`,
/// `America/Argentina/Buenos_Aires`).
pub fn validate_timezone_name(name: &str) -> Result<(), TimezoneError> {
    if name.is_empty() || name.len() > MAX_TIMEZONE_NAME_LEN {
        return Err(TimezoneError::InvalidName(
            "name must be 1..=64 characters".to_string(),
        ));
    }
    if name.contains("..") || name.starts_with('/') || name.ends_with('/') {
        return Err(TimezoneError::InvalidName(
            "name must not contain traversal or empty path segments".to_string(),
        ));
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
    {
        return Err(TimezoneError::InvalidName(
            "name contains disallowed characters".to_string(),
        ));
    }
    Ok(())
}

/// Validates a UTC offset; real-world offsets fit in ±14 hours.
pub fn validate_utc_offset(seconds: i32) -> Result<(), TimezoneError> {
    if (-50_400..=50_400).contains(&seconds) {
        Ok(())
    } else {
        Err(TimezoneError::InvalidOffset(seconds))
    }
}

/// Parses a `TZ` environment value / zoneinfo name, stripping an optional
/// leading `:` (POSIX syntax).
#[must_use]
pub fn parse_tz_env(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_start_matches(':');
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.contains("..") {
        return None;
    }
    validate_timezone_name(trimmed).ok()?;
    Some(trimmed.to_string())
}

/// Extracts the IANA name from a zoneinfo path such as
/// `/usr/share/zoneinfo/Asia/Tokyo`.
#[must_use]
pub fn iana_from_zoneinfo_path(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let (_, rest) = text.split_once("zoneinfo/")?;
    let name = rest.trim_start_matches(':');
    let name = if let Some(rel) = name.strip_prefix('/') {
        rel
    } else {
        name
    };
    validate_timezone_name(name).ok()?;
    Some(name.to_string())
}

/// Parses a numeric offset such as `+0900`, `-0530`, or `+09:00` into seconds.
#[must_use]
pub fn parse_utc_offset(text: &str) -> Option<i32> {
    let text = text.trim();
    let bytes = text.as_bytes();
    let (sign, digits) = match bytes.first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => (1, text),
    };
    let digits: String = digits.chars().filter(|c| *c != ':').collect();
    if digits.len() != 4 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[0..2].parse().ok()?;
    let minutes: i32 = digits[2..4].parse().ok()?;
    if hours > 14 || minutes > 59 {
        return None;
    }
    let seconds = sign * (hours * 3600 + minutes * 60);
    validate_utc_offset(seconds).ok()?;
    Some(seconds)
}

/// Backend contract for local timezone discovery.
pub trait TimezoneBackend: Send + Sync {
    fn local_timezone(&self) -> Result<TimezoneInfo, TimezoneError>;
}

/// No-op backend reporting [`TimezoneError::Unsupported`].
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTimezoneBackend;

impl TimezoneBackend for NoopTimezoneBackend {
    fn local_timezone(&self) -> Result<TimezoneInfo, TimezoneError> {
        Err(TimezoneError::Unsupported)
    }
}

/// Resolves the local timezone from standard OS sources.
///
/// 1. `TZ` environment variable (if a valid IANA name)
/// 2. `/etc/timezone` (Debian/Ubuntu)
/// 3. `/etc/localtime` symlink into `zoneinfo/`
/// 4. Falls back to `UTC` with offset `0`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemTimezoneBackend;

/// Pure resolution helper taking the raw environment and file contents so it
/// can be tested without touching the host.
#[must_use]
pub fn resolve_timezone_name_from(
    tz_env: Option<&str>,
    etc_timezone: Option<&str>,
    localtime_target: Option<&Path>,
) -> Option<String> {
    if let Some(name) = tz_env.and_then(parse_tz_env) {
        return Some(name);
    }
    if let Some(name) = etc_timezone
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter(|s| validate_timezone_name(s).is_ok())
    {
        return Some(name.to_string());
    }
    localtime_target.and_then(iana_from_zoneinfo_path)
}

#[cfg(unix)]
fn system_utc_offset_seconds() -> Option<i32> {
    let mut command = super::cli_runner::CliCommand::new("date");
    command
        .arg("+%z")
        .timeout(std::time::Duration::from_secs(3));
    let output = command.run_checked().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    parse_utc_offset(&text)
}

#[cfg(not(unix))]
fn system_utc_offset_seconds() -> Option<i32> {
    None
}

impl TimezoneBackend for SystemTimezoneBackend {
    fn local_timezone(&self) -> Result<TimezoneInfo, TimezoneError> {
        let env = std::env::var("TZ").ok();
        let etc = std::fs::read_to_string("/etc/timezone").ok();
        let localtime = std::fs::read_link("/etc/localtime").ok();
        let name = resolve_timezone_name_from(env.as_deref(), etc.as_deref(), localtime.as_deref())
            .unwrap_or_else(|| "UTC".to_string());
        let offset = system_utc_offset_seconds().unwrap_or(0);
        Ok(TimezoneInfo {
            iana_name: name,
            utc_offset_seconds: offset,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_names_and_offsets() {
        assert!(validate_timezone_name("Asia/Tokyo").is_ok());
        assert!(validate_timezone_name("UTC").is_ok());
        assert!(validate_timezone_name("").is_err());
        assert!(validate_timezone_name("../etc/passwd").is_err());
        assert!(validate_timezone_name("/Asia/Tokyo").is_err());
        assert!(validate_timezone_name("Asia/Tok yo").is_err());
        assert!(validate_utc_offset(32_400).is_ok());
        assert!(validate_utc_offset(50_401).is_err());
    }

    #[test]
    fn parses_tz_env_and_zoneinfo_paths() {
        assert_eq!(parse_tz_env(":Asia/Tokyo"), Some("Asia/Tokyo".to_string()));
        assert_eq!(
            parse_tz_env(" Europe/Berlin "),
            Some("Europe/Berlin".to_string())
        );
        assert_eq!(parse_tz_env("/etc/passwd"), None);
        assert_eq!(parse_tz_env(""), None);
        assert_eq!(
            iana_from_zoneinfo_path(Path::new("/usr/share/zoneinfo/America/New_York")),
            Some("America/New_York".to_string())
        );
        assert_eq!(iana_from_zoneinfo_path(Path::new("/etc/passwd")), None);
    }

    #[test]
    fn parses_numeric_offsets_and_formats() {
        assert_eq!(parse_utc_offset("+0900"), Some(32_400));
        assert_eq!(parse_utc_offset("-0530"), Some(-19_800));
        assert_eq!(parse_utc_offset("+09:00"), Some(32_400));
        assert_eq!(parse_utc_offset("+2500"), None);
        assert_eq!(parse_utc_offset("bogus"), None);
        let info = TimezoneInfo {
            iana_name: "Asia/Tokyo".to_string(),
            utc_offset_seconds: 32_400,
        };
        assert_eq!(info.offset_string(), "+09:00");
        let negative = TimezoneInfo {
            iana_name: "America/St_Johns".to_string(),
            utc_offset_seconds: -12_600,
        };
        assert_eq!(negative.offset_string(), "-03:30");
    }

    #[test]
    fn resolves_in_priority_order_and_falls_back_to_utc() {
        assert_eq!(
            resolve_timezone_name_from(
                Some("Asia/Tokyo"),
                Some("Europe/Berlin"),
                Some(Path::new("/usr/share/zoneinfo/America/New_York")),
            ),
            Some("Asia/Tokyo".to_string())
        );
        assert_eq!(
            resolve_timezone_name_from(
                Some("/bad"),
                Some("Europe/Berlin"),
                Some(Path::new("/usr/share/zoneinfo/America/New_York")),
            ),
            Some("Europe/Berlin".to_string())
        );
        assert_eq!(
            resolve_timezone_name_from(None, None, Some(Path::new("/usr/share/zoneinfo/UTC"))),
            Some("UTC".to_string())
        );
        assert_eq!(resolve_timezone_name_from(None, None, None), None);
        let backend = SystemTimezoneBackend;
        let info = backend.local_timezone().unwrap();
        assert!(validate_timezone_name(&info.iana_name).is_ok());
        assert!(validate_utc_offset(info.utc_offset_seconds).is_ok());
        assert_eq!(
            NoopTimezoneBackend.local_timezone(),
            Err(TimezoneError::Unsupported)
        );
    }
}
