//! Pipeline stages for the Gradle-less Android direct build (#3354).

use super::{DirectOptions, ProjectLayout, ResolvedConfig, config, tools};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) fn run_tool(
    program: &Path,
    args: &[String],
    cwd: Option<&Path>,
    envs: &[(&str, OsString)],
    label: &str,
) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args);
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    for (key, value) in envs {
        command.env(key, value);
    }
    eprintln!("[direct-apk] {label}");
    let output = command.output().map_err(|error| {
        format!(
            "{label}: failed to run {}: {error}",
            program.display()
        )
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let mut detail = String::new();
        if !stderr.trim().is_empty() {
            detail.push_str(stderr.trim());
        } else if !stdout.trim().is_empty() {
            detail.push_str(stdout.trim());
        }
        if detail.chars().count() > 4000 {
            detail = detail.chars().take(4000).collect();
        }
        return Err(format!(
            "{label} failed ({}): {detail}",
            output.status
        ));
    }
    Ok(stdout)
}

fn collect_sources(dir: &Path, extensions: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_sources(&path, extensions, out);
        } else if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
            if extensions.contains(&ext) {
                out.push(path);
            }
        }
    }
}

pub(super) fn collect_so_files(abis: &[String], jni_libs: &Path) -> Vec<(String, PathBuf)> {
    let mut entries = Vec::new();
    for abi in abis {
        let dir = jni_libs.join(abi);
        let Ok(read) = fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("so"))
            .collect();
        files.sort();
        for file in files {
            if let Some(name) = file.file_name().and_then(|name| name.to_str()) {
                entries.push((format!("lib/{abi}/{name}"), file));
            }
        }
    }
    entries
}


#[derive(Default)]
pub(super) struct HostBuild {
    pub(super) languages: Vec<&'static str>,
    pub(super) dexed: bool,
    kotlin_stdlib: Option<PathBuf>,
    class_jars: Vec<PathBuf>,
}

pub(super) fn build_rust(
    layout: &ProjectLayout,
    config: &ResolvedConfig,
    options: &DirectOptions,
    tools: &tools::SdkTools,
) -> Result<(), String> {
    if options.skip_rust {
        eprintln!("[direct-apk] skipping Rust build (--skip-rust)");
        if collect_so_files(&config.abis, &layout.jni_libs_dir).is_empty() {
            return Err(format!(
                "{} has no lib/<abi>/*.so for the selected ABIs {:?}; drop --skip-rust or prepopulate jniLibs",
                layout.jni_libs_dir.display(),
                config.abis
            ));
        }
        return Ok(());
    }
    let template = layout.rust_dir.join("Cargo.toml.template");
    if !layout.rust_manifest.is_file() && template.is_file() {
        fs::copy(&template, &layout.rust_manifest)
            .map_err(|error| format!("{}: {error}", layout.rust_manifest.display()))?;
    }
    if !layout.rust_manifest.is_file() {
        return Err(format!(
            "missing {}; scaffold the Rust crate (`amec new NAME --android`) or pass --skip-rust with existing jniLibs",
            layout.rust_manifest.display()
        ));
    }
    let cargo = tools::find_cargo().ok_or_else(|| {
        "missing cargo; install a Rust toolchain and make sure cargo is on PATH".to_owned()
    })?;
    let ndk_home = tools.ndk_home.clone().ok_or_else(|| {
        "missing Android NDK; install an NDK under $ANDROID_HOME/ndk or set ANDROID_NDK_HOME".to_owned()
    })?;
    let mut envs: Vec<(&str, OsString)> = vec![
        ("ANDROID_NDK_HOME", ndk_home.into_os_string()),
        ("ANDROID_NDK_ROOT", ndk_home_for_env(tools)),
    ];
    if let Some(home) = &tools.android_home {
        envs.push(("ANDROID_HOME", home.as_os_str().to_os_string()));
    }
    let mut args = vec!["ndk".to_owned()];
    for abi in &config.abis {
        args.push("-t".to_owned());
        args.push(abi.clone());
    }
    args.push("-o".to_owned());
    args.push(layout.jni_libs_dir.display().to_string());
    args.push("build".to_owned());
    if options.release {
        args.push("--release".to_owned());
    }
    args.push("--manifest-path".to_owned());
    args.push(layout.rust_manifest.display().to_string());
    run_tool(&cargo, &args, Some(&layout.rust_dir), &envs, "cargo ndk build")
        .map_err(|error| {
            if error.contains("no such command") || error.contains("no such subcommand") {
                format!(
                    "{error}\nhint: install cargo-ndk with `cargo install cargo-ndk`"
                )
            } else {
                error
            }
        })?;
    if collect_so_files(&config.abis, &layout.jni_libs_dir).is_empty() {
        return Err(format!(
            "cargo ndk produced no .so under {} for ABIs {:?}",
            layout.jni_libs_dir.display(),
            config.abis
        ));
    }
    Ok(())
}

fn ndk_home_for_env(tools: &tools::SdkTools) -> OsString {
    tools
        .ndk_home
        .as_ref()
        .map(|path| path.as_os_str().to_os_string())
        .unwrap_or_default()
}

pub(super) fn link_resources(
    layout: &ProjectLayout,
    config: &ResolvedConfig,
    tools: &tools::SdkTools,
    stage: &Path,
    base_apk: &Path,
) -> Result<(), String> {
    let mut res_zip: Option<PathBuf> = None;
    let res_has_files = layout.res_dir.is_dir()
        && fs::read_dir(&layout.res_dir)
            .map(|mut entries| entries.next().is_some())
            .unwrap_or(false);
    if res_has_files {
        let compiled = stage.join("res/compiled.zip");
        run_tool(
            &tools.aapt2,
            &[
                "compile".to_owned(),
                "--dir".to_owned(),
                layout.res_dir.display().to_string(),
                "-o".to_owned(),
                compiled.display().to_string(),
            ],
            None,
            &[],
            "aapt2 compile",
        )?;
        res_zip = Some(compiled);
    }
    // aapt2 link (unlike AGP 8) insists on a `package` attribute in the
    // manifest. Gradle projects intentionally omit it, so link from a staged
    // copy that injects the resolved applicationId.
    let manifest_text =
        crate::io_guard::read_text_bounded(&layout.manifest, crate::io_guard::MAX_TEXT_BYTES)?;
    let link_manifest =
        stage_manifest_with_package(&manifest_text, &config.package, &layout.manifest, stage)?;
    let mut args = vec![
        "link".to_owned(),
        "-o".to_owned(),
        base_apk.display().to_string(),
        "-I".to_owned(),
        tools.android_jar.display().to_string(),
        "--manifest".to_owned(),
        link_manifest.display().to_string(),
        "--rename-manifest-package".to_owned(),
        config.package.clone(),
        "--min-sdk-version".to_owned(),
        config.min_sdk.to_string(),
        "--target-sdk-version".to_owned(),
        config.target_sdk.to_string(),
        "--version-code".to_owned(),
        config.version_code.to_string(),
        "--version-name".to_owned(),
        config.version_name.clone(),
        "--java".to_owned(),
        stage.join("gen").display().to_string(),
        "--auto-add-overlay".to_owned(),
    ];
    if layout.assets_dir.is_dir() {
        args.push("-A".to_owned());
        args.push(layout.assets_dir.display().to_string());
    }
    if let Some(zip) = res_zip {
        args.push(zip.display().to_string());
    }
    run_tool(&tools.aapt2, &args, None, &[], "aapt2 link")?;
    if !base_apk.is_file() {
        return Err(format!(
            "aapt2 link did not produce {}",
            base_apk.display()
        ));
    }
    Ok(())
}

fn stage_manifest_with_package(
    manifest_text: &str,
    package: &str,
    original: &Path,
    stage: &Path,
) -> Result<PathBuf, String> {
    if package.is_empty()
        || !package
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.')
    {
        return Err(format!(
            "invalid Android package `{package}`; use dot-separated ASCII identifier segments"
        ));
    }
    let start = manifest_text
        .find("<manifest")
        .ok_or_else(|| "AndroidManifest.xml has no <manifest> root element".to_owned())?;
    let tag_end = manifest_text[start..]
        .find('>')
        .map(|offset| start + offset)
        .ok_or_else(|| "AndroidManifest.xml <manifest> tag is not closed".to_owned())?;
    let tag = &manifest_text[start..tag_end];
    if tag.contains("package=") {
        return Ok(original.to_path_buf());
    }
    let mut staged = String::with_capacity(manifest_text.len() + package.len() + 16);
    staged.push_str(&manifest_text[..tag_end]);
    staged.push_str(&format!(" package=\"{package}\""));
    staged.push_str(&manifest_text[tag_end..]);
    let path = stage.join("link-manifest.xml");
    fs::write(&path, staged).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(path)
}

fn prepare_libraries(
    libraries: &[PathBuf],
    stage: &Path,
) -> Result<Vec<PathBuf>, String> {
    let mut jars = Vec::new();
    for library in libraries {
        if !library.is_file() {
            return Err(format!("--library {}: file not found", library.display()));
        }
        let ext = library
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "jar" => jars.push(library.clone()),
            "aar" => {
                let unzip = tools::find_jdk_tool("unzip")
                    .or_else(|| which("unzip"))
                    .ok_or_else(|| {
                        format!(
                            "--library {} is an .aar and needs `unzip` to extract classes.jar",
                            library.display()
                        )
                    })?;
                let stem = library
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .unwrap_or("library");
                let classes_jar = stage.join("libs").join(format!("{stem}-classes.jar"));
                let output = Command::new(&unzip)
                    .args(["-p"])
                    .arg(library)
                    .arg("classes.jar")
                    .output()
                    .map_err(|error| format!("{}: {error}", unzip.display()))?;
                if !output.status.success() {
                    return Err(format!(
                        "--library {}: failed to extract classes.jar: {}",
                        library.display(),
                        String::from_utf8_lossy(&output.stderr).trim()
                    ));
                }
                fs::write(&classes_jar, &output.stdout)
                    .map_err(|error| format!("{}: {error}", classes_jar.display()))?;
                jars.push(classes_jar);
            }
            other => {
                return Err(format!(
                    "--library {}: unsupported extension `.{}`; use .jar or .aar",
                    library.display(),
                    other
                ));
            }
        }
    }
    Ok(jars)
}

fn which(name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn classpath(parts: &[PathBuf]) -> String {
    env::join_paths(parts)
        .map(|joined| joined.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn compile_host(
    layout: &ProjectLayout,
    options: &DirectOptions,
    tools: &tools::SdkTools,
    stage: &Path,
) -> Result<HostBuild, String> {
    let mut java_sources = Vec::new();
    let mut kotlin_sources = Vec::new();
    collect_sources(&layout.java_dir, &["java"], &mut java_sources);
    collect_sources(&layout.kotlin_dir, &["kt"], &mut kotlin_sources);
    let mut generated_r = Vec::new();
    collect_sources(&stage.join("gen"), &["java"], &mut generated_r);
    java_sources.extend(generated_r);
    java_sources.sort();
    kotlin_sources.sort();

    let mut host = HostBuild::default();
    host.class_jars = prepare_libraries(&options.libraries, stage)?;
    if java_sources.is_empty() && kotlin_sources.is_empty() {
        eprintln!("[direct-apk] no Java/Kotlin host sources found; skipping dex");
        return Ok(host);
    }

    let classes_dir = stage.join("classes");
    let mut cp_parts = vec![tools.android_jar.clone()];
    cp_parts.extend(host.class_jars.clone());
    if !kotlin_sources.is_empty() {
        let kotlinc = tools::find_kotlinc().ok_or_else(|| {
            format!(
                "found {} Kotlin source(s) but kotlinc is not on PATH; install the Kotlin compiler or keep the host in .java files",
                kotlin_sources.len()
            )
        })?;
        host.languages.push("kotlin");
        host.kotlin_stdlib = tools::kotlin_stdlib(&kotlinc);
        let mut args = vec![
            "-jvm-target".to_owned(),
            "1.8".to_owned(),
            "-no-reflect".to_owned(),
            "-classpath".to_owned(),
            classpath(&cp_parts),
            "-d".to_owned(),
            classes_dir.display().to_string(),
        ];
        for source in kotlin_sources.iter().chain(java_sources.iter()) {
            args.push(source.display().to_string());
        }
        run_tool(&kotlinc, &args, None, &[], "kotlinc host sources")?;
        cp_parts.push(classes_dir.clone());
    }
    if !java_sources.is_empty() {
        let javac = tools::find_jdk_tool("javac").ok_or_else(|| {
            format!(
                "found {} Java source(s) but javac is not available; set JAVA_HOME to a JDK 17+ or add javac to PATH",
                java_sources.len()
            )
        })?;
        host.languages.push("java");
        let argfile = stage.join("javac-sources.txt");
        let quoted: Vec<String> = java_sources
            .iter()
            .map(|source| {
                format!(
                    "\"{}\"",
                    source.display().to_string().replace('\\', "\\\\").replace('"', "\\\"")
                )
            })
            .collect();
        fs::write(&argfile, format!("{}\n", quoted.join("\n")))
            .map_err(|error| format!("{}: {error}", argfile.display()))?;
        let args = vec![
            "-source".to_owned(),
            "8".to_owned(),
            "-target".to_owned(),
            "8".to_owned(),
            "-Xlint:-options".to_owned(),
            "-encoding".to_owned(),
            "UTF-8".to_owned(),
            "-classpath".to_owned(),
            classpath(&cp_parts),
            "-d".to_owned(),
            classes_dir.display().to_string(),
            format!("@{}", argfile.display()),
        ];
        run_tool(&javac, &args, None, &[], "javac host sources")?;
    }
    Ok(host)
}

pub(super) fn build_dex(
    layout: &ProjectLayout,
    config: &ResolvedConfig,
    options: &DirectOptions,
    tools: &tools::SdkTools,
    stage: &Path,
    host: &HostBuild,
) -> Result<Option<PathBuf>, String> {
    let classes_dir = stage.join("classes");
    let mut class_files = Vec::new();
    collect_sources(&classes_dir, &["class"], &mut class_files);
    class_files.sort();
    if class_files.is_empty() {
        return Ok(None);
    }
    let dex_dir = stage.join("dex");
    let mut extra_inputs = host.class_jars.clone();
    if let Some(stdlib) = &host.kotlin_stdlib {
        extra_inputs.push(stdlib.clone());
    }
    if options.minify {
        let r8 = tools.r8.clone().ok_or_else(|| {
            "--minify requires R8 (`r8` in build-tools or PATH); rerun without --minify or install R8".to_owned()
        })?;
        let manifest_xml = crate::io_guard::read_text_bounded(
            &layout.manifest,
            crate::io_guard::MAX_TEXT_BYTES,
        )
        .unwrap_or_default();
        let activity = config::parse_manifest_activity(&manifest_xml);
        let rules = stage.join("r8.pro");
        let mut rules_text =
            String::from("-dontwarn **\n-keepclasseswithmembernames class * { native <methods>; }\n");
        if let Some(activity) = activity {
            rules_text.push_str(&format!("-keep class {activity} {{ *; }}\n"));
        }
        fs::write(&rules, rules_text)
            .map_err(|error| format!("{}: {error}", rules.display()))?;
        let mut args = vec![
            "--release".to_owned(),
            "--min-api".to_owned(),
            config.min_sdk.to_string(),
            "--lib".to_owned(),
            tools.android_jar.display().to_string(),
            "--pg-conf".to_owned(),
            rules.display().to_string(),
            "--output".to_owned(),
            dex_dir.display().to_string(),
        ];
        for file in &class_files {
            args.push(file.display().to_string());
        }
        for jar in &extra_inputs {
            args.push(jar.display().to_string());
        }
        run_tool(&r8, &args, None, &[], "r8 dex")?;
    } else {
        let mut args = vec![
            "--min-api".to_owned(),
            config.min_sdk.to_string(),
            "--lib".to_owned(),
            tools.android_jar.display().to_string(),
            "--output".to_owned(),
            dex_dir.display().to_string(),
            if options.release {
                "--release".to_owned()
            } else {
                "--debug".to_owned()
            },
        ];
        for file in &class_files {
            args.push(file.display().to_string());
        }
        for jar in &extra_inputs {
            args.push(jar.display().to_string());
        }
        run_tool(&tools.d8, &args, None, &[], "d8 dex")?;
    }
    let dex = dex_dir.join("classes.dex");
    if !dex.is_file() {
        return Err(format!(
            "dex tool produced no {}",
            dex.display()
        ));
    }
    Ok(Some(dex))
}

pub(super) fn sign_apk(
    options: &DirectOptions,
    tools: &tools::SdkTools,
    aligned: &Path,
    final_apk: &Path,
) -> Result<bool, String> {
    if options.unsigned {
        fs::copy(aligned, final_apk)
            .map_err(|error| format!("{}: {error}", final_apk.display()))?;
        eprintln!("[direct-apk] --unsigned: skipping apksigner");
        return Ok(false);
    }

    let (keystore, alias, ks_pass) = if let Some(keystore) = &options.keystore {
        let alias = options.key_alias.clone().ok_or_else(|| {
            "release signing requires --key-alias ALIAS".to_owned()
        })?;
        let pass = match (&options.ks_pass, env::var("AMEC_KS_PASS").ok()) {
            (Some(pass), _) => format!("pass:{pass}"),
            (None, Some(_)) => "env:AMEC_KS_PASS".to_owned(),
            (None, None) => {
                return Err(
                    "signing requires --ks-pass PASSWORD or the AMEC_KS_PASS environment variable"
                        .to_owned(),
                );
            }
        };
        (keystore.clone(), alias, pass)
    } else if !options.release {
        let home = env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let keystore = home.join(".android/debug.keystore");
        if !keystore.is_file() {
            ensure_debug_keystore(&keystore)?;
        }
        (
            keystore,
            options
                .key_alias
                .clone()
                .unwrap_or_else(|| "androiddebugkey".to_owned()),
            options
                .ks_pass
                .clone()
                .map(|pass| format!("pass:{pass}"))
                .unwrap_or_else(|| "pass:android".to_owned()),
        )
    } else {
        return Err(
            "release signing requires --keystore FILE and --key-alias ALIAS (plus --ks-pass or AMEC_KS_PASS); pass --unsigned for an unsigned APK"
                .to_owned(),
        );
    };
    if !keystore.is_file() {
        return Err(format!("keystore {} not found", keystore.display()));
    }
    let key_pass = match &options.key_pass {
        Some(pass) => format!("pass:{pass}"),
        None if env::var("AMEC_KEY_PASS").is_ok() => "env:AMEC_KEY_PASS".to_owned(),
        None => ks_pass.clone(),
    };
    let args = vec![
        "sign".to_owned(),
        "--ks".to_owned(),
        keystore.display().to_string(),
        "--ks-key-alias".to_owned(),
        alias,
        "--ks-pass".to_owned(),
        ks_pass,
        "--key-pass".to_owned(),
        key_pass,
        "--out".to_owned(),
        final_apk.display().to_string(),
        aligned.display().to_string(),
    ];
    run_tool(&tools.apksigner, &args, None, &[], "apksigner sign")?;
    run_tool(
        &tools.apksigner,
        &[
            "verify".to_owned(),
            "--verbose".to_owned(),
            final_apk.display().to_string(),
        ],
        None,
        &[],
        "apksigner verify",
    )?;
    Ok(true)
}

fn ensure_debug_keystore(keystore: &Path) -> Result<(), String> {
    let keytool = tools::find_jdk_tool("keytool").ok_or_else(|| {
        "no debug keystore at ~/.android/debug.keystore and keytool is not available; install a JDK or pass --keystore/--unsigned".to_owned()
    })?;
    if let Some(parent) = keystore.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    run_tool(
        &keytool,
        &[
            "-genkeypair".to_owned(),
            "-keystore".to_owned(),
            keystore.display().to_string(),
            "-storepass".to_owned(),
            "android".to_owned(),
            "-alias".to_owned(),
            "androiddebugkey".to_owned(),
            "-keypass".to_owned(),
            "android".to_owned(),
            "-keyalg".to_owned(),
            "RSA".to_owned(),
            "-keysize".to_owned(),
            "2048".to_owned(),
            "-validity".to_owned(),
            "10000".to_owned(),
            "-dname".to_owned(),
            "CN=Android Debug,O=Android,C=US".to_owned(),
        ],
        None,
        &[],
        "generate debug keystore",
    )?;
    Ok(())
}

