use ame_ui::atomic_file::atomic_write;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[path = "new_cmd/android.rs"]
mod android;
#[path = "new_cmd/ios.rs"]
mod ios;
#[cfg(test)]
#[path = "new_cmd/tests.rs"]
mod tests;
#[path = "new_cmd/web.rs"]
mod web;

pub(super) fn new_usage() -> &'static str {
    "usage: amec new NAME --android|--ios|--web [options]\n\nScaffolds a starter project for the selected target.\n\n  --android               Android NativeActivity project (Gradle + Rust crate)\n  --ios                   iOS app project (Info.plist + Rust crate)\n  --web                   browser/WASM starter project\n  --output DIR            destination directory (default: NAME)\n  --capability NAME       add an Android permission (network, camera, microphone,\n                          location, notifications, biometrics); repeatable\n  --package ID            Android package / iOS bundle identifier\n  --display-name NAME     user-visible app name\n  --version-name V        Android versionName / iOS short version (default 1.0)\n  --version-code N        Android versionCode / iOS build number (default 1)\n  --help, -h              show this help"
}

pub(super) fn new_project(arguments: Vec<String>) -> Result<(), String> {
    let Some(name) = arguments.first() else {
        return Err(new_usage().to_owned());
    };
    if matches!(name.as_str(), "--help" | "-h") {
        println!("{}", new_usage());
        return Ok(());
    }
    if !valid_project_name(name) {
        return Err(format!(
            "invalid project name `{name}`; use ASCII letters, digits, `_` or `-`, starting with a letter"
        ));
    }

    let mut output = PathBuf::from(name);
    let mut android = false;
    let mut ios = false;
    let mut web = false;
    let mut capabilities: Vec<String> = Vec::new();
    let mut package_override: Option<String> = None;
    let mut display_name_override: Option<String> = None;
    let mut version_name = "1.0".to_owned();
    let mut version_code: u32 = 1;
    let mut index = 1;
    while index < arguments.len() {
        let flag = arguments[index].as_str();
        let take_value = |expectation: &str| -> Result<String, String> {
            let value =
                crate::require_option_value(arguments.get(index + 1).cloned(), flag, expectation)?;
            Ok(value)
        };
        match flag {
            "--android" if !android && !ios && !web => android = true,
            "--ios" if !ios && !android && !web => ios = true,
            "--web" if !web && !android && !ios => web = true,
            "--output" => {
                output = take_value("a directory path")?.into();
                index += 1;
            }
            "--capability" => {
                capabilities.push(take_value("a capability name")?);
                index += 1;
            }
            "--package" => {
                package_override = Some(take_value("a package identifier")?);
                index += 1;
            }
            "--display-name" => {
                display_name_override = Some(take_value("a display name")?);
                index += 1;
            }
            "--version-name" => {
                version_name = take_value("a version name")?;
                index += 1;
            }
            "--help" | "-h" => {
                println!("{}", new_usage());
                return Ok(());
            }
            "--version-code" => {
                let raw = take_value("an integer >= 1")?;
                version_code = raw.parse::<u32>().ok().filter(|v| *v >= 1).ok_or_else(|| {
                    format!("invalid --version-code `{raw}`; expected integer >= 1")
                })?;
                index += 1;
            }
            _ => return Err(new_usage().to_owned()),
        }
        index += 1;
    }
    if !android && !ios && !web {
        return Err("choose a target with `--android`, `--ios`, or `--web`".to_owned());
    }
    if !android && !capabilities.is_empty() {
        return Err("--capability is only supported for --android projects".to_owned());
    }
    if let Some(package) = &package_override
        && !valid_package_id(package)
    {
        return Err(format!(
            "invalid --package `{package}`; use dot-separated ASCII identifier segments starting with a letter"
        ));
    }
    if let Some(display) = &display_name_override
        && !valid_display_name(display)
    {
        return Err(format!(
            "invalid --display-name `{display}`; names must be non-empty and cannot contain quotes, backslashes, `<`, `>`, `&`, or control characters"
        ));
    }
    if !valid_version_name(&version_name) {
        return Err(format!(
            "invalid --version-name `{version_name}`; use ASCII letters, digits, `.`, `-`, `_`, or `+`"
        ));
    }
    let permissions = android_permissions_for_capabilities(&capabilities)?;

    let current_dir = env::current_dir().map_err(|error| error.to_string())?;
    if output.is_relative() {
        output = current_dir.join(output);
    }
    if output.exists() {
        return Err(format!("{} already exists", output.display()));
    }
    let parent = output.parent().ok_or_else(|| new_usage().to_owned())?;
    fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    let temp = output.with_file_name(format!(
        ".{}.amec-{}-tmp",
        output
            .file_name()
            .and_then(|part| part.to_str())
            .unwrap_or("app"),
        std::process::id()
    ));
    if temp.exists() {
        return Err(format!("{} already exists", temp.display()));
    }

    let app_ident = name.replace('-', "_");

    if web {
        let display_name = display_name_override.unwrap_or_else(|| name.to_owned());
        return web::scaffold_web_project(name, &app_ident, &output, &temp, &display_name);
    }

    let ame_ui_dependency =
        ame_ui_dependency_line(resolve_ame_ui_path().as_deref(), env!("CARGO_PKG_VERSION"))?;

    if ios {
        return ios::scaffold_ios_project(
            name,
            &output,
            &temp,
            &package_override.unwrap_or_else(|| {
                format!("dev.ameui.{}", name.to_ascii_lowercase().replace('_', "-"))
            }),
            &display_name_override.unwrap_or_else(|| name.to_owned()),
            &version_name,
            version_code,
            &ame_ui_dependency,
        );
    }
    let slug = name.to_ascii_lowercase().replace('-', "_");
    let package = package_override.unwrap_or_else(|| format!("dev.ameui.{slug}"));
    let display_name = display_name_override.unwrap_or_else(|| name.to_owned());
    let library = format!("ame_{slug}");
    return android::scaffold_android_project(
        name,
        &app_ident,
        &output,
        &temp,
        &package,
        &display_name,
        &version_name,
        version_code,
        &library,
        &slug,
        &permissions,
        &ame_ui_dependency,
    );
}

pub(super) fn valid_project_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(first) if first.is_ascii_alphabetic())
        && chars.all(|character| {
            character.is_ascii_alphanumeric() || character == '_' || character == '-'
        })
}

pub(super) fn valid_package_id(id: &str) -> bool {
    if id.len() > 128 {
        return false;
    }
    let mut segments = id.split('.');
    let mut count = 0usize;
    for segment in segments.by_ref() {
        let mut bytes = segment.bytes();
        let Some(first) = bytes.next() else {
            return false;
        };
        if !first.is_ascii_alphabetic()
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return false;
        }
        count += 1;
    }
    count >= 2
}

pub(super) fn valid_display_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 128
        && !name.chars().any(|character| {
            character.is_control() || matches!(character, '"' | '\\' | '<' | '>' | '&')
        })
}

pub(super) fn valid_version_name(version: &str) -> bool {
    !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

pub(super) fn format_file(path: &str, check_only: bool) -> Result<(), String> {
    let source = crate::io_guard::read_text_bounded(
        std::path::Path::new(path),
        crate::io_guard::MAX_TEXT_BYTES,
    )?;
    let formatted = ame_ui::lang::format_source(&source);
    if check_only {
        if formatted == source {
            println!("{path}: formatted");
            Ok(())
        } else {
            Err(format!("{path}: needs formatting; run `amec fmt {path}`"))
        }
    } else if formatted == source {
        println!("{path}: already formatted");
        Ok(())
    } else {
        atomic_write(std::path::Path::new(path), formatted.as_bytes())
            .map_err(|error| format!("{path}: {error}"))?;
        println!("{path}: formatted");
        Ok(())
    }
}

fn strip_windows_verbatim_prefix(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text.into_owned()
    }
}

/// Maps explicit opt-in project capabilities to Android `<uses-permission>` names (#1372).
/// Returns an error for unknown capability identifiers so typos never silently drop declarations.
pub(crate) fn android_permissions_for_capabilities(
    capabilities: &[String],
) -> Result<Vec<&'static str>, String> {
    let mut permissions: Vec<&'static str> = Vec::new();
    for raw in capabilities {
        let cap = raw.trim().to_ascii_lowercase();
        let perm = match cap.as_str() {
            "network" | "internet" => "android.permission.INTERNET",
            "camera" => "android.permission.CAMERA",
            "microphone" | "audio_record" => "android.permission.RECORD_AUDIO",
            "location" => "android.permission.ACCESS_FINE_LOCATION",
            "notifications" => "android.permission.POST_NOTIFICATIONS",
            "biometrics" => "android.permission.USE_BIOMETRIC",
            other => {
                return Err(format!(
                    "unknown Android capability `{other}`; supported: network, camera, microphone, location, notifications, biometrics"
                ));
            }
        };
        if !permissions.contains(&perm) {
            permissions.push(perm);
        }
    }
    Ok(permissions)
}

/// Inserts `<uses-permission>` declarations into an `AndroidManifest.xml` string before `<application` (#1372).
pub(crate) fn inject_manifest_permissions(manifest: &str, permissions: &[&str]) -> String {
    if permissions.is_empty() {
        return manifest.to_string();
    }
    let mut block = String::new();
    for perm in permissions {
        let line = format!("    <uses-permission android:name=\"{perm}\" />\n");
        if !manifest.contains(perm) {
            block.push_str(&line);
        }
    }
    if block.is_empty() {
        return manifest.to_string();
    }
    if let Some(idx) = manifest.find("<application") {
        let mut out = String::with_capacity(manifest.len() + block.len());
        out.push_str(&manifest[..idx]);
        out.push_str(&block);
        out.push_str(&manifest[idx..]);
        out
    } else {
        format!("{manifest}\n{block}")
    }
}

#[cfg(test)]
#[path = "new_cmd/capability_permission_tests.rs"]
mod capability_permission_tests;

fn resolve_ame_ui_path() -> Option<PathBuf> {
    let from_env = std::env::var_os("AME_UI_PATH").map(PathBuf::from);
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    from_env
        .into_iter()
        .chain(from_manifest.ancestors().map(Path::to_path_buf))
        .filter_map(|path| path.canonicalize().ok())
        .find(|path| is_ame_ui_crate(path))
}

fn is_ame_ui_crate(path: &Path) -> bool {
    fs::read_to_string(path.join("Cargo.toml")).is_ok_and(|manifest| {
        manifest
            .lines()
            .any(|line| line.trim() == "name = \"ame-ui\"")
    })
}

fn ame_ui_dependency_line(
    resolved: Option<&std::path::Path>,
    version: &str,
) -> Result<String, String> {
    match resolved {
        Some(path) => {
            let rendered =
                serde_json::to_string(&strip_windows_verbatim_prefix(path).replace('\\', "/"))
                    .map_err(|error| error.to_string())?;
            Ok(format!("ame-ui = {{ path = {rendered} }}"))
        }
        None => Ok(format!("ame-ui = \"{version}\"")),
    }
}
