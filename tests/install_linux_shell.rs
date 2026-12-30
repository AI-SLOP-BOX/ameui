#![cfg(target_os = "linux")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct FakeEnv {
    root: PathBuf,
    bin_dir: PathBuf,
    metadata: PathBuf,
    target_dir: String,
}

impl FakeEnv {
    fn new(tag: &str, target_dir: String) -> Self {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "ameui-install-shell-{tag}-{}-{nonce}",
            std::process::id()
        ));
        let bin_dir = root.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();

        let metadata = root.join("metadata.json");
        let json = serde_json::json!({ "target_directory": target_dir });
        fs::write(&metadata, serde_json::to_vec(&json).unwrap()).unwrap();

        let cargo = bin_dir.join("cargo");
        fs::write(
            &cargo,
            "#!/usr/bin/env bash\nset -eu\ncat \"$FAKE_CARGO_METADATA\"\n",
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).unwrap();
        }

        Self {
            root,
            bin_dir,
            metadata,
            target_dir,
        }
    }

    fn path_env(&self) -> String {
        let current = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![self.bin_dir.clone()];
        dirs.extend(std::env::split_paths(&current));
        std::env::join_paths(dirs)
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn expected_binary(&self) -> String {
        format!("{}/debug/examples/control_center_mac", self.target_dir)
    }

    fn run(&self, args: &[&str], home: &Path, xdg: Option<(&Path, &Path)>) -> String {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/install-linux-shell.sh");
        let mut command = Command::new("bash");
        command
            .arg(script)
            .args(args)
            .env("PATH", self.path_env())
            .env("FAKE_CARGO_METADATA", &self.metadata)
            .env("HOME", home)
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CONFIG_HOME");
        if let Some((data, config)) = xdg {
            command
                .env("XDG_DATA_HOME", data)
                .env("XDG_CONFIG_HOME", config);
        }
        let output = command.output().expect("install script runs");
        assert!(
            output.status.success(),
            "install script failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }
}

impl Drop for FakeEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn decode_key_string(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('\\') => out.push('\\'),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('s') => out.push(' '),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn decode_exec_arg(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars().peekable();
    let quoted = chars.peek() == Some(&'"');
    if quoted {
        chars.next();
    }
    while let Some(ch) = chars.next() {
        if quoted && ch == '"' {
            break;
        }
        match ch {
            '\\' => match chars.next() {
                Some(escaped) => out.push(escaped),
                None => out.push('\\'),
            },
            '%' => {
                assert_eq!(chars.next(), Some('%'), "unexpected field code in {value}");
                out.push('%');
            }
            _ => out.push(ch),
        }
    }
    out
}

fn exec_binary_from_desktop(desktop: &str) -> String {
    let exec_line = desktop
        .lines()
        .find(|line| line.starts_with("Exec="))
        .expect("desktop entry has Exec line");
    let raw = exec_line.strip_prefix("Exec=").unwrap();
    let decoded = decode_key_string(raw);
    let rest = decoded
        .strip_prefix("env AMEUI_CC_SHELL=1 ")
        .expect("Exec runs env AMEUI_CC_SHELL=1");
    decode_exec_arg(rest)
}

#[test]
fn escapes_exec_path_and_honors_xdg_dirs() {
    let target_dir = "/tmp/ameui target 50% $HOME \"quoted\" `tick` \\slash\\".to_string();
    let env = FakeEnv::new("xdg", target_dir);

    let data_home = env.root.join("xdg data 100%");
    let config_home = env.root.join("xdg config");
    let home = env.root.join("home");
    fs::create_dir_all(&home).unwrap();

    let dry_run = env.run(&["--dry-run"], &home, Some((&data_home, &config_home)));
    assert!(dry_run.contains("DRY_RUN: no files written"));
    let dry_desktop = dry_run
        .lines()
        .take_while(|line| *line != "DRY_RUN: no files written")
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        exec_binary_from_desktop(&dry_desktop),
        env.expected_binary()
    );

    env.run(&["--autostart"], &home, Some((&data_home, &config_home)));

    let desktop_file = data_home
        .join("applications")
        .join("ameui-control-center.desktop");
    let installed = fs::read_to_string(&desktop_file).expect("desktop entry installed");
    assert_eq!(exec_binary_from_desktop(&installed), env.expected_binary());
    assert_eq!(installed.trim_end(), dry_desktop.trim_end());

    let autostart_file = config_home
        .join("autostart")
        .join("ameui-control-center.desktop");
    let autostarted = fs::read_to_string(&autostart_file).expect("autostart entry installed");
    assert_eq!(autostarted, installed);
    assert!(!home.join(".local/share/applications").exists());
    assert!(!home.join(".config/autostart").exists());
}

#[test]
fn falls_back_to_home_xdg_defaults() {
    let target_dir = "/tmp/ameui-default-target".to_string();
    let env = FakeEnv::new("home", target_dir);
    let home = env.root.join("home");
    fs::create_dir_all(&home).unwrap();

    env.run(&["--autostart"], &home, None);

    let desktop_file = home
        .join(".local/share/applications")
        .join("ameui-control-center.desktop");
    let installed = fs::read_to_string(&desktop_file).expect("desktop entry installed");
    assert_eq!(exec_binary_from_desktop(&installed), env.expected_binary());
    assert!(
        home.join(".config/autostart/ameui-control-center.desktop")
            .exists()
    );
}
