//! Pure config readers for the Gradle-less Android direct build (#3354).
//!
//! The direct builder consumes the same `app/build.gradle.kts` values the
//! Gradle plugin uses (`namespace`, `applicationId`, SDK levels, version and
//! ABI filters) plus the activity name from `AndroidManifest.xml` for R8 keep
//! rules. Parsing is deliberately line-based: no Gradle evaluation is invoked.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GradleConfig {
    pub package: String,
    pub min_sdk: u32,
    pub target_sdk: u32,
    pub version_code: u32,
    pub version_name: String,
    pub abis: Vec<String>,
}

impl Default for GradleConfig {
    fn default() -> Self {
        Self {
            package: "dev.ameui.app".to_owned(),
            min_sdk: 26,
            target_sdk: 36,
            version_code: 1,
            version_name: "1.0".to_owned(),
            abis: vec!["arm64-v8a".to_owned(), "x86_64".to_owned()],
        }
    }
}

fn string_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let rest = rest.strip_prefix('"')?;
    rest.find('"').map(|end| &rest[..end])
}

fn integer_after(line: &str, key: &str) -> Option<u32> {
    let rest = line.strip_prefix(key)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim();
    let digits: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn quoted_strings(line: &str) -> Vec<String> {
    let mut values = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('"') {
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('"') {
            values.push(rest[..end].to_owned());
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    values
}

/// Parse the subset of `app/build.gradle.kts` the direct builder needs.
pub fn parse_gradle_kts(text: &str) -> GradleConfig {
    let mut config = GradleConfig::default();
    let mut saw_abis = false;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if let Some(value) = string_after(line, "namespace") {
            config.package = value.to_owned();
        }
        if let Some(value) = string_after(line, "applicationId") {
            config.package = value.to_owned();
        }
        if let Some(value) = integer_after(line, "minSdk") {
            config.min_sdk = value;
        }
        if let Some(value) = integer_after(line, "targetSdk") {
            config.target_sdk = value;
        }
        if let Some(value) = integer_after(line, "versionCode") {
            config.version_code = value;
        }
        if let Some(value) = string_after(line, "versionName") {
            config.version_name = value.to_owned();
        }
        if line.contains("abiFilters") {
            let abis = quoted_strings(line);
            if !abis.is_empty() {
                config.abis = abis;
                saw_abis = true;
            }
        }
    }
    if !saw_abis {
        config.abis = GradleConfig::default().abis;
    }
    config
}

/// Extract the first `<activity android:name="…">` value from a manifest.
pub fn parse_manifest_activity(xml: &str) -> Option<String> {
    let mut in_activity = false;
    for raw_line in xml.lines() {
        let line = raw_line.trim();
        if line.contains("<activity") {
            in_activity = true;
        }
        if in_activity {
            if let Some(start) = line.find("android:name=\"") {
                let rest = &line[start + "android:name=\"".len()..];
                if let Some(end) = rest.find('"') {
                    let name = rest[..end].trim();
                    if !name.is_empty() && !name.starts_with('@') {
                        return Some(name.to_owned());
                    }
                }
            }
            if line.contains('>') {
                in_activity = false;
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRADLE: &str = r#"
android {
    namespace = "dev.example.demo"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.example.app"
        minSdk = 26
        targetSdk = 35
        versionCode = 7
        versionName = "2.3.1"
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }
}
"#;

    #[test]
    fn parses_gradle_config_values() {
        let config = parse_gradle_kts(GRADLE);
        assert_eq!(config.package, "com.example.app");
        assert_eq!(config.min_sdk, 26);
        assert_eq!(config.target_sdk, 35);
        assert_eq!(config.version_code, 7);
        assert_eq!(config.version_name, "2.3.1");
        assert_eq!(config.abis, vec!["arm64-v8a", "x86_64"]);
    }

    #[test]
    fn gradle_defaults_match_template() {
        let config = parse_gradle_kts("");
        assert_eq!(config.package, "dev.ameui.app");
        assert_eq!(config.min_sdk, 26);
        assert_eq!(config.target_sdk, 36);
        assert_eq!(config.version_code, 1);
        assert_eq!(config.version_name, "1.0");
        assert_eq!(config.abis, vec!["arm64-v8a", "x86_64"]);
    }

    #[test]
    fn manifest_activity_is_extracted() {
        let xml = r#"
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application android:label="Demo">
        <activity
            android:name="dev.ameui.starter.MainActivity"
            android:exported="true">
            <intent-filter>
                <action android:name="android.intent.action.MAIN" />
            </intent-filter>
        </activity>
    </application>
</manifest>
"#;
        assert_eq!(
            parse_manifest_activity(xml).as_deref(),
            Some("dev.ameui.starter.MainActivity")
        );
    }
}
