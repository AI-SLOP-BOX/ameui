//! Shared hardened runner for external CLI tools used by platform backends
//! (`osascript`, `powershell`, `zenity`, `kdialog`, `notify-send`, ...).

#![warn(clippy::undocumented_unsafe_blocks)]
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

/// Maximum bytes retained from each captured output stream.
pub(crate) const DEFAULT_MAX_OUTPUT_BYTES: usize = 256 * 1024;

/// Default timeout applied to non-interactive external helpers so a hung tool
/// cannot block its caller indefinitely. Interactive dialogs and pickers opt
/// out via [`CliCommand::no_timeout`].
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Structured failure returned by [`CliCommand::run`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CliError {
    Missing {
        program: String,
    },
    Launch {
        program: String,
        message: String,
    },
    Exit {
        program: String,
        code: Option<i32>,
        stderr: String,
    },
    Timeout {
        program: String,
        timeout: Duration,
    },
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing { program } => write!(f, "{program} is not installed on this host"),
            Self::Launch { program, message } => {
                write!(f, "{program} could not be launched: {message}")
            }
            Self::Exit {
                program,
                code,
                stderr,
            } => {
                let code = code
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal".to_string());
                let stderr = stderr.trim();
                if stderr.is_empty() {
                    write!(f, "{program} exited with status {code}")
                } else {
                    write!(f, "{program} exited with status {code}: {stderr}")
                }
            }
            Self::Timeout { program, timeout } => {
                write!(f, "{program} timed out after {}ms", timeout.as_millis())
            }
        }
    }
}

impl std::error::Error for CliError {}

/// Escape a string for safe interpolation inside a PowerShell single-quoted literal.
///
/// Windows PowerShell treats ASCII `'` and the Unicode single-quote terminators
/// (`‘`, `’`, `‚`, `‛`) as string delimiters, so every one is doubled. Control
/// characters are replaced with spaces so they cannot break out of the literal.
#[must_use]
pub(crate) fn escape_powershell_single_quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 8);
    for ch in value.chars() {
        match ch {
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' => out.push_str("''"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Append a `--` option terminator and then user-supplied positional values so
/// values starting with `-` can never be parsed as options.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn push_positional_args<I, S>(args: &mut Vec<String>, values: I)
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    if !args.iter().any(|arg| arg == "--") {
        args.push("--".to_string());
    }
    args.extend(values.into_iter().map(Into::into));
}

/// Builder around a hardened `Command` invocation:
/// - applies `CREATE_NO_WINDOW` on Windows,
/// - bounds captured stdout/stderr to [`DEFAULT_MAX_OUTPUT_BYTES`] by default,
/// - applies [`DEFAULT_TIMEOUT`] unless the caller opts out with
///   [`CliCommand::no_timeout`] or overrides it with [`CliCommand::timeout`],
/// - on timeout terminates the child (and its process group on Unix) without
///   blocking on pipe reader threads held open by surviving descendants,
/// - maps missing binaries and non-zero exits to [`CliError`].
pub(crate) struct CliCommand {
    program: String,
    args: Vec<OsString>,
    env: Vec<(OsString, OsString)>,
    stdin: Option<Vec<u8>>,
    timeout: Option<Duration>,
}

impl CliCommand {
    pub(crate) fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            env: Vec::new(),
            stdin: None,
            timeout: Some(DEFAULT_TIMEOUT),
        }
    }

    pub(crate) fn arg(&mut self, arg: impl AsRef<OsStr>) -> &mut Self {
        self.args.push(arg.as_ref().to_os_string());
        self
    }

    pub(crate) fn args<I, S>(&mut self, args: I) -> &mut Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.args
            .extend(args.into_iter().map(|arg| arg.as_ref().to_os_string()));
        self
    }

    pub(crate) fn env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        self.env
            .push((key.as_ref().to_os_string(), value.as_ref().to_os_string()));
        self
    }

    pub(crate) fn stdin(&mut self, input: impl AsRef<[u8]>) -> &mut Self {
        self.stdin = Some(input.as_ref().to_vec());
        self
    }

    pub(crate) fn timeout(&mut self, timeout: Duration) -> &mut Self {
        self.timeout = Some(timeout);
        self
    }

    /// Opt out of the default timeout for interactive dialogs and pickers that
    /// must wait for user input.
    pub(crate) fn no_timeout(&mut self) -> &mut Self {
        self.timeout = None;
        self
    }

    fn spawn_error(&self, error: std::io::Error) -> CliError {
        if error.kind() == std::io::ErrorKind::NotFound {
            CliError::Missing {
                program: self.program.clone(),
            }
        } else {
            CliError::Launch {
                program: self.program.clone(),
                message: error.to_string(),
            }
        }
    }

    /// Run the command, returning captured output for any exit status.
    pub(crate) fn run(&self) -> Result<Output, CliError> {
        let mut command = Command::new(&self.program);
        command
            .args(&self.args)
            .envs(
                self.env
                    .iter()
                    .map(|(key, value)| (key.as_os_str(), value.as_os_str())),
            )
            .stdin(if self.stdin.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // Make the child its own process group leader so a timeout can
            // terminate descendants that inherited the stdout/stderr pipes.
            command.process_group(0);
        }

        let mut child = command.spawn().map_err(|error| self.spawn_error(error))?;
        let stdin_thread = self.stdin.as_ref().and_then(|input| {
            child.stdin.take().map(|mut pipe| {
                let input = input.clone();
                std::thread::spawn(move || {
                    use std::io::Write as _;
                    let _ = pipe.write_all(&input);
                })
            })
        });
        let limit = DEFAULT_MAX_OUTPUT_BYTES;
        let stdout_pipe = child.stdout.take();
        let stderr_pipe = child.stderr.take();
        let stdout_thread = std::thread::spawn(move || {
            stdout_pipe.map_or_else(Vec::new, |pipe| read_bounded(pipe, limit))
        });
        let stderr_thread = std::thread::spawn(move || {
            stderr_pipe.map_or_else(Vec::new, |pipe| read_bounded(pipe, limit))
        });

        let wait = match self.timeout {
            Some(timeout) => wait_with_timeout(&mut child, timeout),
            None => child.wait().map(Some),
        };
        match wait {
            Ok(Some(status)) => {
                let stdout = stdout_thread.join().unwrap_or_default();
                let stderr = stderr_thread.join().unwrap_or_default();
                if let Some(thread) = stdin_thread {
                    let _ = thread.join();
                }
                Ok(Output {
                    status,
                    stdout,
                    stderr,
                })
            }
            // Do not join the reader threads here: a surviving descendant that
            // inherited the pipes would keep them open and block the join.
            Ok(None) => Err(CliError::Timeout {
                program: self.program.clone(),
                timeout: self.timeout.unwrap_or_default(),
            }),
            Err(error) => {
                terminate_process_tree(&mut child);
                let _ = child.wait();
                Err(CliError::Launch {
                    program: self.program.clone(),
                    message: error.to_string(),
                })
            }
        }
    }

    /// Run the command and treat any non-zero exit status as an error.
    pub(crate) fn run_checked(&self) -> Result<Output, CliError> {
        let output = self.run()?;
        if output.status.success() {
            Ok(output)
        } else {
            Err(CliError::Exit {
                program: self.program.clone(),
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            })
        }
    }
}

/// Build a hidden PowerShell invocation with `-NoProfile -Sta -Command <script>`.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn powershell_command(script: &str) -> CliCommand {
    let mut command = CliCommand::new("powershell");
    command.arg("-NoProfile").args(["-Sta", "-Command", script]);
    command
}

/// Build an `osascript -e <script>` invocation.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn osascript_command(script: &str) -> CliCommand {
    let mut command = CliCommand::new("osascript");
    command.arg("-e").args([script]);
    command
}

fn wait_with_timeout(child: &mut Child, timeout: Duration) -> std::io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            terminate_process_tree(child);
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(unix)]
fn terminate_process_tree(child: &mut Child) {
    const SIGKILL: i32 = 9;
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let pid = child.id() as i32;
    if pid > 0 {
        // SAFETY: `pid` is the child we spawned as leader of its own process
        // group, so `-pid` targets only that child and its descendants.
        unsafe {
            kill(-pid, SIGKILL);
        }
    }
    let _ = child.kill();
}

#[cfg(not(unix))]
fn terminate_process_tree(child: &mut Child) {
    let _ = child.kill();
}

fn read_bounded(mut reader: impl Read, limit: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if out.len() < limit {
                    let take = n.min(limit - out.len());
                    out.extend_from_slice(&chunk[..take]);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn powershell_quoting_doubles_quotes_and_neutralizes_controls() {
        assert_eq!(
            escape_powershell_single_quoted("a'b\u{2019}c\n\0"),
            "a''b''c  "
        );
    }

    #[test]
    fn positional_args_insert_a_single_terminator() {
        let mut args = vec!["--app-name".to_string(), "AmeUI".to_string()];
        push_positional_args(&mut args, ["--title", "-body"]);
        assert_eq!(args, vec!["--app-name", "AmeUI", "--", "--title", "-body"]);
        push_positional_args(&mut args, ["again"]);
        assert_eq!(
            args,
            vec!["--app-name", "AmeUI", "--", "--title", "-body", "again"]
        );
    }

    #[cfg(any(target_os = "windows", test))]
    #[test]
    fn powershell_command_uses_hidden_non_interactive_flags() {
        let command = powershell_command("Get-Date");
        assert_eq!(command.program, "powershell");
        assert_eq!(
            command.args,
            vec![
                OsString::from("-NoProfile"),
                OsString::from("-Sta"),
                OsString::from("-Command"),
                OsString::from("Get-Date"),
            ]
        );
    }

    #[cfg(any(target_os = "macos", test))]
    #[test]
    fn osascript_command_passes_the_script_with_e() {
        let command = osascript_command("return 1");
        assert_eq!(command.program, "osascript");
        assert_eq!(
            command.args,
            vec![OsString::from("-e"), OsString::from("return 1")]
        );
    }

    #[test]
    fn read_bounded_truncates_and_drains_the_stream() {
        let data = vec![b'x'; 1000];
        let mut reader = Cursor::new(data);
        let output = read_bounded(&mut reader, 64);
        assert_eq!(output.len(), 64);
        assert!(output.iter().all(|byte| *byte == b'x'));
        // Remaining bytes were drained so a child process cannot block on a full pipe.
        assert_eq!(reader.position(), 1000);
    }

    #[cfg(unix)]
    #[test]
    fn missing_binary_maps_to_missing_error() {
        let error = CliCommand::new("ameui-definitely-missing-cli-binary")
            .run()
            .unwrap_err();
        assert!(matches!(error, CliError::Missing { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn nonzero_exit_maps_to_exit_error() {
        let mut command = CliCommand::new("sh");
        command.args(["-c", "printf boom >&2; exit 3"]);
        let error = command.run_checked().unwrap_err();
        assert!(matches!(error, CliError::Exit { code: Some(3), .. }));
        assert!(error.to_string().contains("boom"));
    }

    #[test]
    fn new_commands_default_to_a_bounded_timeout() {
        let mut command = CliCommand::new("sh");
        assert_eq!(command.timeout, Some(DEFAULT_TIMEOUT));
        command.no_timeout();
        assert_eq!(command.timeout, None);
    }

    #[cfg(unix)]
    #[test]
    fn timeout_kills_the_child_process() {
        let mut command = CliCommand::new("sh");
        command
            .args(["-c", "sleep 30"])
            .timeout(Duration::from_millis(50));
        let error = command.run().unwrap_err();
        assert!(matches!(error, CliError::Timeout { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn run_forwards_env_and_stdin() {
        let mut command = CliCommand::new("sh");
        command
            .args(["-c", "printf '%s:' \"$AMEUI_TEST_ENV\"; cat"])
            .env("AMEUI_TEST_ENV", "value")
            .stdin("payload");
        let output = command.run().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"value:payload");
    }

    #[cfg(unix)]
    #[test]
    fn timeout_returns_without_waiting_for_grandchild_pipes() {
        let mut command = CliCommand::new("sh");
        command
            .args(["-c", "sleep 30 & sleep 30"])
            .timeout(Duration::from_millis(50));
        let started = Instant::now();
        let error = command.run().unwrap_err();
        assert!(matches!(error, CliError::Timeout { .. }));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn run_captures_stdout_and_stderr() {
        let mut command = CliCommand::new("sh");
        command.args(["-c", "printf out; printf err >&2"]);
        let output = command.run().unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout, b"out");
        assert_eq!(output.stderr, b"err");
    }
}
