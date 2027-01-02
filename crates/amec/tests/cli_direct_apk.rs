//! RFC #3354 CLI pins for `amec build --android --direct`.
//!
//! These tests never need an Android SDK: they pin flag pairing, project
//! discovery and the actionable missing-tool diagnostics. The full toolchain
//! smoke test is `scripts/android-direct-apk-e2e.sh`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn temp_dir(tag: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "amec-direct-apk-{tag}-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_minimal_project(dir: &Path) {
    let main = dir.join("app/src/main");
    std::fs::create_dir_all(main.join("java/com/example/demo")).unwrap();
    std::fs::create_dir_all(main.join("res/values")).unwrap();
    std::fs::write(
        main.join("AndroidManifest.xml"),
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="Demo" android:hasCode="true">
        <activity
            android:name="com.example.demo.MainActivity"
            android:exported="true">
            <meta-data android:name="android.app.lib_name" android:value="demo" />
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
                <category android:name="android.intent.category.LAUNCHER" />
            </intent-filter>
        </activity>
    </application>
</manifest>
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("app/build.gradle.kts"),
        r#"android {
    namespace = "com.example.demo"
    defaultConfig {
        applicationId = "com.example.demo"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "1.0"
    }
}
"#,
    )
    .unwrap();
}

fn run_amec(cwd: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_amec"));
    command.current_dir(cwd).args(args);
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("amec runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn direct_build_requires_android_and_direct_together() {
    let dir = temp_dir("flags");
    let output = run_amec(&dir, &["build", "--android"], &[]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("requires `--direct`"), "{}", stderr(&output));

    let output = run_amec(&dir, &["build", "--direct"], &[]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("--android"), "{}", stderr(&output));

    let output = run_amec(&dir, &["build", "--android", "--direct", "--minify"], &[]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("--minify requires --release"), "{}", stderr(&output));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn direct_build_rejects_non_android_project_directory() {
    let dir = temp_dir("noproject");
    let output = run_amec(&dir, &["build", "--android", "--direct", "."], &[]);
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("AndroidManifest.xml"), "{err}");
    assert!(err.contains("amec new"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn direct_build_fails_fast_with_actionable_missing_tool_message() {
    let dir = temp_dir("missing-sdk");
    write_minimal_project(&dir);
    let fake_home = dir.join("home");
    std::fs::create_dir_all(&fake_home).unwrap();
    let empty_sdk = dir.join("empty-sdk");
    std::fs::create_dir_all(empty_sdk.join("build-tools")).unwrap();
    std::fs::create_dir_all(empty_sdk.join("platforms")).unwrap();
    let path_env = empty_sdk.join("empty-path");
    std::fs::create_dir_all(&path_env).unwrap();
    let output = run_amec(
        &dir,
        &["build", "--android", "--direct", "--skip-rust", "--unsigned"],
        &[
            ("HOME", fake_home.to_str().unwrap()),
            ("ANDROID_HOME", empty_sdk.to_str().unwrap()),
            ("ANDROID_SDK_ROOT", empty_sdk.to_str().unwrap()),
            ("PATH", path_env.to_str().unwrap()),
        ],
    );
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(err.contains("missing Android SDK build tool(s)"), "{err}");
    for tool in ["aapt2", "d8", "zipalign", "apksigner"] {
        assert!(err.contains(tool), "missing tool `{tool}` not listed: {err}");
    }
    assert!(err.contains("ANDROID_HOME"), "{err}");
    assert!(err.contains("PATH"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn direct_help_is_listed_in_usage() {
    let dir = temp_dir("help");
    let output = run_amec(&dir, &["--help"], &[]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("amec build --android --direct"), "{stdout}");

    let output = run_amec(&dir, &["build", "--android", "--direct", "--help"], &[]);
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("aapt2"), "{stdout}");
    assert!(stdout.contains("zipalign -P 16"), "{stdout}");
    let _ = std::fs::remove_dir_all(&dir);
}
