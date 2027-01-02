//! Android SDK / JDK tool discovery for the direct APK build (#3354).
//!
//! Resolution order: `ANDROID_HOME` / `ANDROID_SDK_ROOT`, common per-user SDK
//! locations, then `PATH`. Every missing tool is reported together with the
//! exact environment variable or install step that fixes it.

use std::env;
use std::path::{Path, PathBuf};

pub const REQUIRED_TOOLS: [&str; 4] = ["aapt2", "d8", "zipalign", "apksigner"];

#[derive(Clone, Debug)]
pub struct SdkTools {
    pub android_home: Option<PathBuf>,
    pub aapt2: PathBuf,
    pub d8: PathBuf,
    pub zipalign: PathBuf,
    pub apksigner: PathBuf,
    pub android_jar: PathBuf,
    pub ndk_home: Option<PathBuf>,
    pub r8: Option<PathBuf>,
}

pub fn env_or_default_homes() -> Vec<PathBuf> {
    let mut homes = Vec::new();
    for key in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(value) = env::var(key) {
            if !value.trim().is_empty() {
                homes.push(PathBuf::from(value));
            }
        }
    }
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        homes.push(home.join("Android/Sdk"));
        homes.push(home.join("Library/Android/sdk"));
    }
    homes
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if is_executable(&candidate) {
            return Some(candidate);
        }
        if cfg!(windows) {
            for suffix in ["exe", "bat", "cmd"] {
                let candidate = dir.join(format!("{name}.{suffix}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn version_key(name: &str) -> Vec<u32> {
    name.split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u32>().ok())
        .collect()
}

fn newest_dir_with(parent: &Path, predicate: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(parent)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|dir| dir.is_dir() && predicate(dir))
        .collect();
    dirs.sort_by_key(|dir| {
        version_key(
            &dir.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
    });
    dirs.pop()
}

pub fn discover_build_tools(android_home: Option<&Path>) -> Option<PathBuf> {
    let home = android_home?;
    newest_dir_with(&home.join("build-tools"), |dir| {
        REQUIRED_TOOLS.iter().all(|tool| dir.join(tool).is_file())
    })
    .or_else(|| {
        newest_dir_with(&home.join("build-tools"), |dir| dir.join("aapt2").is_file())
    })
}

pub fn discover_android_jar(android_home: Option<&Path>, target_sdk: u32) -> Option<PathBuf> {
    let home = android_home?;
    let exact = home
        .join("platforms")
        .join(format!("android-{target_sdk}"))
        .join("android.jar");
    if exact.is_file() {
        return Some(exact);
    }
    let platforms = home.join("platforms");
    let mut jars: Vec<PathBuf> = std::fs::read_dir(&platforms)
        .ok()?
        .flatten()
        .map(|entry| entry.path().join("android.jar"))
        .filter(|jar| jar.is_file())
        .collect();
    jars.sort_by_key(|jar| {
        version_key(
            &jar.parent()
                .and_then(Path::file_name)
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        )
    });
    jars.pop()
}

pub fn discover_ndk(android_home: Option<&Path>) -> Option<PathBuf> {
    for key in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT", "NDK_HOME"] {
        if let Ok(value) = env::var(key) {
            let path = PathBuf::from(value);
            if path.is_dir() {
                return Some(path);
            }
        }
    }
    newest_dir_with(&android_home?.join("ndk"), |_| true)
}

/// Resolve the Android SDK toolchain for a direct build.
pub fn discover_sdk_tools(target_sdk: u32) -> Result<SdkTools, String> {
    let android_home = env_or_default_homes()
        .into_iter()
        .find(|home| home.is_dir());
    let build_tools = discover_build_tools(android_home.as_deref());

    let mut tool_paths: Vec<Option<PathBuf>> = Vec::new();
    for name in REQUIRED_TOOLS {
        let from_sdk = build_tools.as_ref().map(|dir| dir.join(name));
        let resolved = from_sdk
            .filter(|path| path.is_file())
            .or_else(|| find_on_path(name));
        tool_paths.push(resolved);
    }
    let missing: Vec<&str> = REQUIRED_TOOLS
        .iter()
        .zip(&tool_paths)
        .filter_map(|(name, path)| path.is_none().then_some(*name))
        .collect();
    if !missing.is_empty() {
        let sdk_hint = match &android_home {
            Some(home) => home.display().to_string(),
            None => "$ANDROID_HOME".to_owned(),
        };
        return Err(format!(
            "missing Android SDK build tool(s): {}; install Android SDK build-tools (35.0.0+) and set ANDROID_HOME (looked in {sdk_hint}) or add the tools to PATH",
            missing.join(", ")
        ));
    }
    let aapt2 = tool_paths[0].clone().expect("checked above");
    let d8 = tool_paths[1].clone().expect("checked above");
    let zipalign = tool_paths[2].clone().expect("checked above");
    let apksigner = tool_paths[3].clone().expect("checked above");

    let android_jar = discover_android_jar(android_home.as_deref(), target_sdk).ok_or_else(|| {
        format!(
            "missing Android platform android.jar for API {target_sdk}; install Android SDK Platform {target_sdk} under $ANDROID_HOME/platforms (e.g. platforms/android-{target_sdk}/android.jar)"
        )
    })?;

    let r8 = build_tools
        .as_ref()
        .map(|dir| dir.join("r8"))
        .filter(|path| path.is_file())
        .or_else(|| find_on_path("r8"));
    let ndk_home = discover_ndk(android_home.as_deref());

    Ok(SdkTools {
        android_home,
        aapt2,
        d8,
        zipalign,
        apksigner,
        android_jar,
        ndk_home,
        r8,
    })
}

/// Locate a JDK tool (`javac`, `keytool`, `jar`) via `JAVA_HOME`, `PATH`,
/// and common per-user JDK install roots.
pub fn find_jdk_tool(name: &str) -> Option<PathBuf> {
    if let Ok(java_home) = env::var("JAVA_HOME") {
        let candidate = PathBuf::from(java_home).join("bin").join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(found) = find_on_path(name) {
        return Some(found);
    }
    let mut roots = Vec::new();
    if let Some(home) = env::var_os("HOME") {
        roots.push(PathBuf::from(home).join("jdk"));
    }
    roots.push(PathBuf::from("/usr/lib/jvm"));
    for root in roots {
        let Ok(read) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut candidates: Vec<PathBuf> = read
            .flatten()
            .map(|entry| entry.path().join("bin").join(name))
            .filter(|path| path.is_file())
            .collect();
        candidates.sort();
        if let Some(found) = candidates.pop() {
            return Some(found);
        }
    }
    None
}

pub fn find_kotlinc() -> Option<PathBuf> {
    find_on_path("kotlinc")
}

pub fn find_cargo() -> Option<PathBuf> {
    env::var_os("CARGO")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .or_else(|| find_on_path("cargo"))
        .or_else(|| {
            env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".cargo/bin/cargo"))
                .filter(|path| path.is_file())
        })
}

/// Resolve the Kotlin standard library jar that ships next to `kotlinc`.
pub fn kotlin_stdlib(kotlinc: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(kotlinc).unwrap_or_else(|_| kotlinc.to_path_buf());
    let home = real.parent()?.parent()?;
    let jar = home.join("lib/kotlin-stdlib.jar");
    jar.is_file().then_some(jar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_keys_sort_numerically() {
        assert!(version_key("36.0.0") > version_key("35.0.0"));
        assert!(version_key("android-36") > version_key("android-9"));
        assert_eq!(version_key("no-digits"), Vec::<u32>::new());
    }
}
