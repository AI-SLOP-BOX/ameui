use serde_json::{Value, json};
use std::process::Command;

pub(super) struct EnvCheck {
    pub name: &'static str,
    pub category: &'static str,
    pub target: &'static str,
    pub probe: &'static str,
    pub args: &'static [&'static str],
    pub hint: &'static str,
}

const ENV_CHECKS: &[EnvCheck] = &[
    EnvCheck {
        name: "rustc",
        category: "rust",
        target: "all",
        probe: "rustc",
        args: &["--version"],
        hint: "Install Rust via https://rustup.rs",
    },
    EnvCheck {
        name: "cargo",
        category: "rust",
        target: "all",
        probe: "cargo",
        args: &["--version"],
        hint: "Install Rust via https://rustup.rs",
    },
    EnvCheck {
        name: "rustup",
        category: "rust",
        target: "all",
        probe: "rustup",
        args: &["target", "list", "--installed"],
        hint: "Install Rust via https://rustup.rs",
    },
    EnvCheck {
        name: "java",
        category: "android",
        target: "android",
        probe: "java",
        args: &["-version"],
        hint: "Install a JDK 17+",
    },
    EnvCheck {
        name: "adb",
        category: "android",
        target: "android",
        probe: "adb",
        args: &["version"],
        hint: "Install Android platform-tools",
    },
    EnvCheck {
        name: "cargo-ndk",
        category: "android",
        target: "android",
        probe: "cargo",
        args: &["ndk", "--version"],
        hint: "cargo install cargo-ndk",
    },
    EnvCheck {
        name: "gradle",
        category: "android",
        target: "android",
        probe: "gradle",
        args: &["--version"],
        hint: "Use the project Gradle wrapper or install Gradle",
    },
    EnvCheck {
        name: "xcodebuild",
        category: "apple",
        target: "ios/macos",
        probe: "xcodebuild",
        args: &["-version"],
        hint: "Install Xcode from the App Store",
    },
    EnvCheck {
        name: "xcrun",
        category: "apple",
        target: "ios/macos",
        probe: "xcrun",
        args: &["--version"],
        hint: "Install Xcode command line tools",
    },
    EnvCheck {
        name: "pod",
        category: "apple",
        target: "ios/macos",
        probe: "pod",
        args: &["--version"],
        hint: "gem install cocoapods",
    },
    EnvCheck {
        name: "pkg-config",
        category: "linux",
        target: "linux",
        probe: "pkg-config",
        args: &["--version"],
        hint: "Install pkg-config and development headers",
    },
    EnvCheck {
        name: "cl",
        category: "windows",
        target: "windows",
        probe: "cl",
        args: &[],
        hint: "Install Visual Studio Build Tools with the MSVC toolchain",
    },
    EnvCheck {
        name: "wasm-pack",
        category: "web",
        target: "web",
        probe: "wasm-pack",
        args: &["--version"],
        hint: "cargo install wasm-pack",
    },
    EnvCheck {
        name: "wasm-bindgen",
        category: "web",
        target: "web",
        probe: "wasm-bindgen",
        args: &["--version"],
        hint: "cargo install wasm-bindgen-cli",
    },
];

fn parse_probe_version(success: bool, stdout: &[u8], stderr: &[u8]) -> Option<String> {
    if !success {
        return None;
    }
    let stdout = String::from_utf8_lossy(stdout);
    let stderr = String::from_utf8_lossy(stderr);
    let line = stdout
        .lines()
        .chain(stderr.lines())
        .find(|line| !line.trim().is_empty())?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.chars().take(120).collect())
    }
}

fn probe_version(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    parse_probe_version(output.status.success(), &output.stdout, &output.stderr)
}

pub(super) fn evaluate_checks(probe: &dyn Fn(&str, &[&str]) -> Option<String>) -> Vec<Value> {
    ENV_CHECKS
        .iter()
        .map(|check| {
            let version = probe(check.probe, check.args);
            json!({
                "name": check.name,
                "category": check.category,
                "target": check.target,
                "found": version.is_some(),
                "version": version,
                "hint": check.hint,
            })
        })
        .collect()
}

/// Runs `amec doctor --env [--json]`.
pub(super) fn run_env(args: &[String]) -> Result<(), String> {
    let mut json_output = false;
    let mut enabled_targets: Vec<String> = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--json" => json_output = true,
            "--format" => {
                let value = iter.next().ok_or("--format requires json or text")?;
                match value.as_str() {
                    "json" => json_output = true,
                    "text" => json_output = false,
                    _ => return Err("--format must be json or text".to_string()),
                }
            }
            "--target" => {
                let value = iter.next().ok_or("--target requires a value")?;
                enabled_targets.push(value.to_ascii_lowercase());
            }
            other if other.starts_with('-') => {
                return Err(format!("unexpected doctor --env argument `{other}`"));
            }
            other => enabled_targets.push(other.to_ascii_lowercase()),
        }
    }

    const KNOWN_TARGET_FILTERS: &[&str] =
        &["all", "android", "ios", "macos", "linux", "windows", "web"];
    if let Some(unknown) = enabled_targets
        .iter()
        .find(|target| !KNOWN_TARGET_FILTERS.contains(&target.as_str()))
    {
        return Err(format!(
            "unknown doctor --env target `{unknown}`; use all, android, ios, macos, linux, windows, or web"
        ));
    }

    let checks = evaluate_checks(&|program, args| probe_version(program, args));
    let checks: Vec<Value> = checks
        .into_iter()
        .filter(|check| {
            if enabled_targets.is_empty() {
                return true;
            }
            let target = check["target"].as_str().unwrap_or("");
            enabled_targets
                .iter()
                .any(|t| target.contains(t.as_str()) || t == "all")
        })
        .collect();

    let (found, missing) = checks
        .iter()
        .fold((0usize, 0usize), |(found, missing), check| {
            if check["found"].as_bool().unwrap_or(false) {
                (found + 1, missing)
            } else {
                (found, missing + 1)
            }
        });

    if json_output {
        let report = json!({
            "ok": missing == 0,
            "found": found,
            "missing": missing,
            "checks": checks,
        });
        print!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
        println!();
    } else {
        for check in &checks {
            let found = check["found"].as_bool().unwrap_or(false);
            if found {
                println!(
                    "OK   {:<14} {}",
                    check["name"].as_str().unwrap_or(""),
                    check["version"].as_str().unwrap_or("")
                );
            } else {
                println!(
                    "MISS {:<14} {} ({})",
                    check["name"].as_str().unwrap_or(""),
                    check["hint"].as_str().unwrap_or(""),
                    check["target"].as_str().unwrap_or("")
                );
            }
        }
        println!("doctor --env: {found} found, {missing} missing");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_found_and_missing_tools() {
        let results =
            evaluate_checks(&|program, _| (program == "rustc").then(|| "rustc 1.99.0".to_string()));
        let rustc = results.iter().find(|r| r["name"] == "rustc").unwrap();
        assert_eq!(rustc["found"], true);
        assert_eq!(rustc["version"], "rustc 1.99.0");
        let java = results.iter().find(|r| r["name"] == "java").unwrap();
        assert_eq!(java["found"], false);
        assert!(java["version"].is_null());
        assert!(java["hint"].as_str().unwrap().contains("JDK"));
    }

    #[test]
    fn failed_probe_reports_missing_subcommand() {
        assert_eq!(
            parse_probe_version(false, b"", b"error: no such command: ndk\n"),
            None
        );
        assert_eq!(
            parse_probe_version(true, b"cargo-ndk 3.5.4\n", b""),
            Some("cargo-ndk 3.5.4".to_string())
        );
        assert_eq!(
            parse_probe_version(true, b"", b"warning: something\n"),
            Some("warning: something".to_string())
        );
    }

    #[test]
    fn rejects_unknown_flags() {
        assert!(run_env(&["--bogus".to_string()]).is_err());
        assert!(run_env(&["--format".to_string()]).is_err());
    }

    #[test]
    fn rejects_unknown_target_filter() {
        let err = run_env(&["--target".to_string(), "bogus".to_string()]).unwrap_err();
        assert!(err.contains("unknown doctor --env target `bogus`"), "{err}");
        assert!(run_env(&["--target".to_string(), "android".to_string()]).is_ok());
    }
}
