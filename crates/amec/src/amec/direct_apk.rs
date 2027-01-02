//! RFC #3354: opt-in Gradle-less direct APK build (`amec build --android --direct`).
//!
//! Orchestrates the five-step pipeline without Gradle or Maven:
//! 1. Rust core via `cargo ndk` -> `lib/<abi>/*.so`
//! 2. `aapt2 compile` + `aapt2 link` -> base APK container
//! 3. Optional Kotlin/Java host compiled against `android.jar`
//! 4. `d8` (or `r8 --minify`) -> `classes.dex`
//! 5. ZIP assembly + `zipalign -P 16 4` + `apksigner sign`/`verify`
//!
//! Third-party Maven dependencies, AAR resource merging and AAB bundles stay
//! out of scope; projects that need them keep using the Gradle template.

pub(crate) use amec::direct_apk_config as config;
#[path = "direct_apk/pipeline.rs"]
mod pipeline;
#[path = "direct_apk/tools.rs"]
mod tools;
#[path = "direct_apk/zip.rs"]
mod zip;

use ame_ui::atomic_file::atomic_write;
use std::fs;
use std::path::{Path, PathBuf};

const ZIPAIGN_PAGE_SIZE_KB: &str = "16";

pub(super) fn direct_usage() -> &'static str {
    "usage: amec build --android --direct [PROJECT_DIR] [options]

Opt-in Gradle-less APK build using Android SDK CLI tools (aapt2 + d8 +
zipalign -P 16 + apksigner). The project directory must be an `amec new
--android` layout (app/src/main/AndroidManifest.xml + rust/) and can still be
opened in Android Studio via Gradle; the Gradle project stays the default.

  --project DIR        project directory (default: positional DIR or .)
  --out DIR            output directory (default: PROJECT/build/amec-direct)
  --release            build the Rust core and DEX in release mode (default: debug)
  --debug              force debug mode (default)
  --abi ABI            target ABI; repeatable (default: from build.gradle.kts or
                       arm64-v8a + x86_64)
  --package ID         override applicationId / manifest package
  --min-sdk N          override minSdk
  --target-sdk N       override targetSdk / android.jar platform
  --version-code N     override versionCode
  --version-name V     override versionName
  --library PATH       add a local .jar or .aar classes.jar to the host classpath; repeatable
  --minify             run R8 instead of d8 (requires --release and an `r8` tool)
  --skip-rust          reuse existing app/src/main/jniLibs instead of running cargo ndk
  --keystore FILE      signing keystore (release requires this; debug defaults to ~/.android/debug.keystore)
  --key-alias ALIAS    signing key alias (default for debug: androiddebugkey)
  --ks-pass PASS       keystore password (or env AMEC_KS_PASS)
  --key-pass PASS      key password (or env AMEC_KEY_PASS; defaults to the keystore password)
  --unsigned           skip apksigner and emit an unsigned aligned APK
  --help, -h           show this help

Environment: ANDROID_HOME (or ANDROID_SDK_ROOT), JAVA_HOME for javac/keytool,
NDK detection via ANDROID_NDK_HOME/ANDROID_NDK_ROOT or $ANDROID_HOME/ndk, and
~/.cargo/bin/cargo-ndk for the Rust step."
}

#[derive(Clone, Debug)]
struct DirectOptions {
    project: PathBuf,
    out_dir: Option<PathBuf>,
    release: bool,
    abis: Vec<String>,
    package: Option<String>,
    min_sdk: Option<u32>,
    target_sdk: Option<u32>,
    version_code: Option<u32>,
    version_name: Option<String>,
    libraries: Vec<PathBuf>,
    skip_rust: bool,
    minify: bool,
    keystore: Option<PathBuf>,
    key_alias: Option<String>,
    ks_pass: Option<String>,
    key_pass: Option<String>,
    unsigned: bool,
}

impl Default for DirectOptions {
    fn default() -> Self {
        Self {
            project: PathBuf::from("."),
            out_dir: None,
            release: false,
            abis: Vec::new(),
            package: None,
            min_sdk: None,
            target_sdk: None,
            version_code: None,
            version_name: None,
            libraries: Vec::new(),
            skip_rust: false,
            minify: false,
            keystore: None,
            key_alias: None,
            ks_pass: None,
            key_pass: None,
            unsigned: false,
        }
    }
}

fn parse_u32_flag(value: &str, flag: &str) -> Result<u32, String> {
    value
        .parse::<u32>()
        .map_err(|_| format!("invalid {flag} `{value}`; expected a non-negative integer"))
}

fn parse_direct_options(args: Vec<String>) -> Result<Option<DirectOptions>, String> {
    let mut options = DirectOptions::default();
    let mut android = false;
    let mut direct = false;
    let mut project_arg: Option<PathBuf> = None;
    let mut iter = args.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--android" => android = true,
            "--direct" => direct = true,
            "--project" => {
                project_arg = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--project",
                    "a project directory",
                )?));
            }
            "--out" => {
                options.out_dir = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--out",
                    "an output directory",
                )?));
            }
            "--release" => options.release = true,
            "--debug" => options.release = false,
            "--abi" => options.abis.push(crate::require_option_value(
                iter.next(),
                "--abi",
                "an ABI name",
            )?),
            "--package" => {
                options.package = Some(crate::require_option_value(
                    iter.next(),
                    "--package",
                    "a package id",
                )?);
            }
            "--min-sdk" => {
                let raw = crate::require_option_value(iter.next(), "--min-sdk", "an API level")?;
                options.min_sdk = Some(parse_u32_flag(&raw, "--min-sdk")?);
            }
            "--target-sdk" => {
                let raw =
                    crate::require_option_value(iter.next(), "--target-sdk", "an API level")?;
                options.target_sdk = Some(parse_u32_flag(&raw, "--target-sdk")?);
            }
            "--version-code" => {
                let raw = crate::require_option_value(iter.next(), "--version-code", "an integer")?;
                let code = parse_u32_flag(&raw, "--version-code")?;
                if code == 0 {
                    return Err("--version-code must be >= 1".to_owned());
                }
                options.version_code = Some(code);
            }
            "--version-name" => {
                options.version_name = Some(crate::require_option_value(
                    iter.next(),
                    "--version-name",
                    "a version name",
                )?);
            }
            "--library" => options.libraries.push(PathBuf::from(crate::require_option_value(
                iter.next(),
                "--library",
                "a .jar or .aar path",
            )?)),
            "--minify" => options.minify = true,
            "--skip-rust" => options.skip_rust = true,
            "--keystore" => {
                options.keystore = Some(PathBuf::from(crate::require_option_value(
                    iter.next(),
                    "--keystore",
                    "a keystore path",
                )?));
            }
            "--key-alias" => {
                options.key_alias = Some(crate::require_option_value(
                    iter.next(),
                    "--key-alias",
                    "a key alias",
                )?);
            }
            "--ks-pass" => {
                options.ks_pass = Some(crate::require_option_value(
                    iter.next(),
                    "--ks-pass",
                    "a keystore password",
                )?);
            }
            "--key-pass" => {
                options.key_pass = Some(crate::require_option_value(
                    iter.next(),
                    "--key-pass",
                    "a key password",
                )?);
            }
            "--unsigned" => options.unsigned = true,
            "--help" | "-h" => {
                println!("{}", direct_usage());
                return Ok(None);
            }
            other if other.ends_with(".apk") || other.starts_with('-') => {
                return Err(format!("unexpected android direct-build argument `{other}`"));
            }
            other => {
                if project_arg.is_some() {
                    return Err(format!("unexpected android direct-build argument `{other}`"));
                }
                project_arg = Some(PathBuf::from(other));
            }
        }
    }
    if !android {
        return Err("`--direct` requires `--android`: use `amec build --android --direct`".to_owned());
    }
    if !direct {
        return Err(
            "`amec build --android` requires `--direct`; the default Android flow is the Gradle project (`./gradlew :app:assembleDebug`)"
                .to_owned(),
        );
    }
    if options.minify && !options.release {
        return Err("--minify requires --release".to_owned());
    }
    if let Some(project) = project_arg {
        options.project = project;
    }
    Ok(Some(options))
}

#[derive(Debug)]
struct ProjectLayout {
    root: PathBuf,
    res_dir: PathBuf,
    assets_dir: PathBuf,
    java_dir: PathBuf,
    kotlin_dir: PathBuf,
    jni_libs_dir: PathBuf,
    rust_dir: PathBuf,
    rust_manifest: PathBuf,
    gradle_file: Option<PathBuf>,
    manifest: PathBuf,
}

fn locate_project(root: &Path) -> Result<ProjectLayout, String> {
    let root = root
        .canonicalize()
        .map_err(|error| format!("{}: {error}", root.display()))?;
    let candidates = [
        root.join("app/src/main"),
        root.join("src/main"),
    ];
    let main_dir = candidates
        .into_iter()
        .find(|dir| dir.join("AndroidManifest.xml").is_file())
        .ok_or_else(|| {
            format!(
                "{} is not an Android project: expected app/src/main/AndroidManifest.xml (scaffold one with `amec new NAME --android`)",
                root.display()
            )
        })?;
    let gradle_file = [root.join("app/build.gradle.kts"), root.join("build.gradle.kts")]
        .into_iter()
        .find(|path| path.is_file());
    let rust_dir = root.join("rust");
    let rust_manifest = rust_dir.join("Cargo.toml");
    Ok(ProjectLayout {
        manifest: main_dir.join("AndroidManifest.xml"),
        res_dir: main_dir.join("res"),
        assets_dir: main_dir.join("assets"),
        java_dir: main_dir.join("java"),
        kotlin_dir: main_dir.join("kotlin"),
        jni_libs_dir: main_dir.join("jniLibs"),
        rust_manifest,
        rust_dir,
        gradle_file,
        root,
    })
}

struct ResolvedConfig {
    package: String,
    min_sdk: u32,
    target_sdk: u32,
    version_code: u32,
    version_name: String,
    abis: Vec<String>,
}

impl ResolvedConfig {
    fn resolve(
        layout: &ProjectLayout,
        options: &DirectOptions,
    ) -> Result<Self, String> {
        let gradle = match &layout.gradle_file {
            Some(path) => {
                let text = crate::io_guard::read_text_bounded(
                    path,
                    crate::io_guard::MAX_TEXT_BYTES,
                )?;
                config::parse_gradle_kts(&text)
            }
            None => config::GradleConfig::default(),
        };
        let mut abis = if options.abis.is_empty() {
            gradle.abis
        } else {
            options.abis.clone()
        };
        abis.sort();
        abis.dedup();
        Ok(Self {
            package: options.package.clone().unwrap_or(gradle.package),
            min_sdk: options.min_sdk.unwrap_or(gradle.min_sdk),
            target_sdk: options.target_sdk.unwrap_or(gradle.target_sdk),
            version_code: options.version_code.unwrap_or(gradle.version_code),
            version_name: options
                .version_name
                .clone()
                .unwrap_or(gradle.version_name),
            abis,
        })
    }
}

pub(super) fn run_direct(args: Vec<String>) -> Result<(), String> {
    let Some(options) = parse_direct_options(args)? else {
        return Ok(());
    };
    let layout = locate_project(&options.project)?;
    let config = ResolvedConfig::resolve(&layout, &options)?;
    if config.abis.is_empty() {
        return Err("no Android ABI configured; pass --abi arm64-v8a (or x86_64)".to_owned());
    }
    let tools = tools::discover_sdk_tools(config.target_sdk)?;
    let out_dir = options
        .out_dir
        .clone()
        .unwrap_or_else(|| layout.root.join("build/amec-direct"));
    fs::create_dir_all(&out_dir)
        .map_err(|error| format!("{}: {error}", out_dir.display()))?;
    let stage = out_dir.join("work");
    if stage.exists() {
        fs::remove_dir_all(&stage)
            .map_err(|error| format!("{}: {error}", stage.display()))?;
    }
    for sub in ["res", "classes", "gen", "dex", "libs"] {
        let dir = stage.join(sub);
        fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    }

    pipeline::build_rust(&layout, &config, &options, &tools)?;

    let base_apk = stage.join("base.apk");
    pipeline::link_resources(&layout, &config, &tools, &stage, &base_apk)?;

    let mut dex_entries: Vec<(String, PathBuf)> = Vec::new();
    let mut host_used = pipeline::compile_host(&layout, &options, &tools, &stage)?;
    if let Some(dex) = pipeline::build_dex(&layout, &config, &options, &tools, &stage, &host_used)? {
        host_used.dexed = true;
        dex_entries.push(("classes.dex".to_owned(), dex));
    }
    let so_entries = pipeline::collect_so_files(&config.abis, &layout.jni_libs_dir);
    if !so_entries.is_empty() {
        eprintln!(
            "[direct-apk] packaging {} native library file(s)",
            so_entries.len()
        );
    }

    let unsigned_unaligned = stage.join("unsigned-unaligned.apk");
    fs::copy(&base_apk, &unsigned_unaligned)
        .map_err(|error| format!("{}: {error}", unsigned_unaligned.display()))?;
    let mut entries = dex_entries;
    entries.extend(so_entries);
    if !entries.is_empty() {
        zip::append_stored(&unsigned_unaligned, &entries)?;
    }

    let aligned = stage.join("aligned-unsigned.apk");
    pipeline::run_tool(
        &tools.zipalign,
        &[
            "-f".to_owned(),
            "-P".to_owned(),
            ZIPAIGN_PAGE_SIZE_KB.to_owned(),
            "4".to_owned(),
            unsigned_unaligned.display().to_string(),
            aligned.display().to_string(),
        ],
        None,
        &[],
        "zipalign -P 16 4",
    )?;

    let slug = config
        .package
        .rsplit('.')
        .next()
        .unwrap_or("app")
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect::<String>();
    let variant = if options.release { "release" } else { "debug" };
    let final_apk = out_dir.join(format!("{slug}-{variant}.apk"));
    let signing = pipeline::sign_apk(&options, &tools, &aligned, &final_apk)?;

    pipeline::run_tool(
        &tools.zipalign,
        &[
            "-c".to_owned(),
            "-P".to_owned(),
            ZIPAIGN_PAGE_SIZE_KB.to_owned(),
            "4".to_owned(),
            final_apk.display().to_string(),
        ],
        None,
        &[],
        "verify 16 KB page alignment",
    )?;

    let manifest = serde_json::json!({
        "request": "RFC #3354",
        "mode": "android-direct",
        "project": layout.root.display().to_string(),
        "package": config.package,
        "variant": variant,
        "min_sdk": config.min_sdk,
        "target_sdk": config.target_sdk,
        "version_code": config.version_code,
        "version_name": config.version_name,
        "abis": config.abis,
        "rust_built": !options.skip_rust,
        "host_languages": host_used.languages,
        "dexed": host_used.dexed,
        "minify": options.minify,
        "unsigned": options.unsigned,
        "signed": signing,
        "zipalign_page_size_kb": 16,
        "apk": final_apk.display().to_string(),
    });
    let manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|error| error.to_string())?;
    let manifest_path = out_dir.join("direct-build.json");
    atomic_write(&manifest_path, format!("{manifest_text}\n").as_bytes())
        .map_err(|error| format!("{}: {error}", manifest_path.display()))?;
    eprintln!("wrote APK to {}", final_apk.display());
    println!("{}", final_apk.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn direct_flags_must_be_paired() {
        let err = parse_direct_options(owned(&["--android"])).unwrap_err();
        assert!(err.contains("--direct"), "{err}");
        let err = parse_direct_options(owned(&["--direct"])).unwrap_err();
        assert!(err.contains("--android"), "{err}");
        let err = parse_direct_options(owned(&["--android", "--direct", "--minify"]))
            .unwrap_err();
        assert!(err.contains("--minify requires --release"), "{err}");
    }

    #[test]
    fn direct_options_parse_project_and_overrides() {
        let options = parse_direct_options(owned(&[
            "--android",
            "--direct",
            "demo",
            "--release",
            "--abi",
            "arm64-v8a",
            "--package",
            "com.example.demo",
            "--min-sdk",
            "28",
            "--target-sdk",
            "35",
            "--version-code",
            "4",
            "--version-name",
            "1.2.3",
            "--skip-rust",
            "--unsigned",
            "--library",
            "libs/a.jar",
        ]))
        .unwrap()
        .expect("options");
        assert_eq!(options.project, PathBuf::from("demo"));
        assert!(options.release);
        assert_eq!(options.abis, vec!["arm64-v8a"]);
        assert_eq!(options.package.as_deref(), Some("com.example.demo"));
        assert_eq!(options.min_sdk, Some(28));
        assert_eq!(options.target_sdk, Some(35));
        assert_eq!(options.version_code, Some(4));
        assert_eq!(options.version_name.as_deref(), Some("1.2.3"));
        assert!(options.skip_rust);
        assert!(options.unsigned);
        assert_eq!(options.libraries, vec![PathBuf::from("libs/a.jar")]);
    }

    #[test]
    fn direct_help_is_not_an_error() {
        assert!(parse_direct_options(owned(&["--help"])).unwrap().is_none());
    }

    #[test]
    fn locate_project_requires_android_manifest() {
        let dir = std::env::temp_dir().join(format!("amec_direct_noproj_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let err = locate_project(&dir).unwrap_err();
        assert!(err.contains("AndroidManifest.xml"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }
}
