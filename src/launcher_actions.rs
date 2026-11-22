//! Real, host-facing action execution for the Raycast-style launcher.
//!
//! `launcher_model::ActionKind` is only a tag; this module turns a concrete
//! [`LauncherAction`] into a shell-free [`ExecutionRequest`] and hands it to an
//! [`ActionBackend`]. Validation (URL scheme allowlist, path sandboxing, NUL
//! checks) happens in [`LauncherAction::validate`] / [`LauncherAction::execute`]
//! *before* any backend is called, so a rejected action never reaches a host.
//!
//! Security shape:
//! * Every request is `program + Vec<args>` passed to `std::process::Command`
//!   with **no shell** — metacharacters in args stay literal data
//!   ([`DesktopActionBackend`]).
//! * [`LauncherAction::OpenUrl`] only accepts schemes in
//!   [`ActionPolicy::url_schemes`] (default `http`, `https`, `file`).
//! * [`LauncherAction::OpenFile`] and [`LauncherAction::RunScript`] paths are
//!   lexically normalised and must stay within an allowed root.
//! * [`MockActionBackend`] records exactly what a real backend would receive.
//!
//! HONEST SCOPE / RESIDUAL
//! * Pure `std`, no crate imports: it can be standalone-tested with
//!   `rustc --edition 2024 --test`. It is *not* wired into `lib.rs` by this file.
//! * Sandboxing is lexical (no symlink resolution, no filesystem canonicalise):
//!   a symlink inside an allowed root that points outside is not detected here.
//! * `file://` URLs are only scheme-checked; their path is delegated to the OS
//!   opener. Use [`LauncherAction::OpenFile`] for a sandboxed local path.
//! * Opener programs default per-OS (`open` / `xdg-open` / `explorer.exe`) and
//!   can be overridden in [`ActionPolicy`]; `SystemSetting` and `Custom` carry
//!   their own trusted program and are not sandboxed.
//! * Outcomes report process exit status and captured output; no timeout,
//!   environment control, cwd, privilege drop or async spawning is provided.

use std::cell::RefCell;
use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

/// Semantic tag of a validated request (mirrors `launcher_model::ActionKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutionKind {
    LaunchApp,
    OpenFile,
    OpenUrl,
    RunScript,
    SystemSetting,
    Custom,
}

impl ExecutionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LaunchApp => "launch-app",
            Self::OpenFile => "open-file",
            Self::OpenUrl => "open-url",
            Self::RunScript => "run-script",
            Self::SystemSetting => "system-setting",
            Self::Custom => "custom",
        }
    }
}

/// A launcher command with all data needed to execute it safely.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LauncherAction {
    /// Spawn an application with explicit arguments.
    LaunchApp { program: String, args: Vec<String> },
    /// Open a file whose path must stay inside an allowed root.
    OpenFile { path: String },
    /// Open a URL whose scheme must be allowlisted.
    OpenUrl { url: String },
    /// Execute a script whose path must stay inside an allowed root.
    RunScript { script: String, args: Vec<String> },
    /// Change a system setting via a host-supplied binary + explicit args.
    SystemSetting { program: String, args: Vec<String> },
    /// Arbitrary trusted program + explicit args.
    Custom { program: String, args: Vec<String> },
}

impl LauncherAction {
    pub fn kind(&self) -> ExecutionKind {
        match self {
            Self::LaunchApp { .. } => ExecutionKind::LaunchApp,
            Self::OpenFile { .. } => ExecutionKind::OpenFile,
            Self::OpenUrl { .. } => ExecutionKind::OpenUrl,
            Self::RunScript { .. } => ExecutionKind::RunScript,
            Self::SystemSetting { .. } => ExecutionKind::SystemSetting,
            Self::Custom { .. } => ExecutionKind::Custom,
        }
    }

    /// Validate against `policy` and build a shell-free request. No side effects.
    pub fn validate(&self, policy: &ActionPolicy) -> Result<ExecutionRequest, ActionError> {
        let kind = self.kind();
        let (program, args) = match self {
            Self::LaunchApp { program, args }
            | Self::SystemSetting { program, args }
            | Self::Custom { program, args } => {
                check_text(program, "program")?;
                for arg in args {
                    check_text(arg, "argument")?;
                }
                (program.clone(), args.clone())
            }
            Self::OpenUrl { url } => {
                check_text(url, "url")?;
                validate_scheme(url, policy)?;
                (policy.url_opener.clone(), vec![url.clone()])
            }
            Self::OpenFile { path } => {
                check_text(path, "path")?;
                let safe = sandbox_path(path, policy)?;
                (policy.file_opener.clone(), vec![safe])
            }
            Self::RunScript { script, args } => {
                check_text(script, "script")?;
                for arg in args {
                    check_text(arg, "argument")?;
                }
                let safe = sandbox_path(script, policy)?;
                (safe, args.clone())
            }
        };
        check_text(&program, "program")?;
        Ok(ExecutionRequest { program, args, kind })
    }

    /// Validate then execute through `backend`. Rejected actions never call it.
    pub fn execute(&self, backend: &dyn ActionBackend) -> Result<ActionOutcome, ActionError> {
        let request = self.validate(backend.policy())?;
        backend.run(&request)
    }
}

/// Everything a host needs to spawn one action. Program and args are literal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExecutionRequest {
    pub program: String,
    pub args: Vec<String>,
    pub kind: ExecutionKind,
}

/// Host-configurable validation policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionPolicy {
    /// Paths for `OpenFile` / `RunScript` must live under one of these roots.
    pub allowed_roots: Vec<PathBuf>,
    /// Accepted URL schemes, compared case-insensitively.
    pub url_schemes: Vec<String>,
    /// Program used to open a sandboxed file path.
    pub file_opener: String,
    /// Program used to open an allowlisted URL.
    pub url_opener: String,
}

impl Default for ActionPolicy {
    fn default() -> Self {
        let mut allowed_roots = Vec::new();
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            allowed_roots.push(PathBuf::from(home));
        }
        allowed_roots.push(std::env::temp_dir());
        let opener = default_opener();
        Self {
            allowed_roots,
            url_schemes: vec!["http".into(), "https".into(), "file".into()],
            file_opener: opener.clone(),
            url_opener: opener,
        }
    }
}

fn default_opener() -> String {
    if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer.exe"
    } else {
        "xdg-open"
    }
    .to_owned()
}

/// Result of a successfully dispatched request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionOutcome {
    pub succeeded: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl ActionOutcome {
    pub fn success() -> Self {
        Self { succeeded: true, stdout: Vec::new(), stderr: Vec::new() }
    }

    pub fn failure(stderr: impl Into<Vec<u8>>) -> Self {
        Self { succeeded: false, stdout: Vec::new(), stderr: stderr.into() }
    }
}

/// Why an action could not be validated or executed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    /// Empty program or a NUL byte in a program/arg/path/url.
    InvalidInput(String),
    /// URL had no RFC-3986 scheme.
    InvalidUrl(String),
    /// URL scheme is not in the configured allowlist.
    DisallowedUrlScheme { scheme: String, allowed: Vec<String> },
    /// A path escaped (or was outside) every allowed root.
    PathEscapesSandbox { path: String, roots: Vec<String> },
    /// A real backend could not spawn the program.
    SpawnFailed(String),
    /// A backend reported a failure (e.g. configured mock failure).
    BackendFailed(String),
}

impl fmt::Display for ActionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(what) => write!(formatter, "invalid {what}"),
            Self::InvalidUrl(url) => write!(formatter, "invalid URL: {url}"),
            Self::DisallowedUrlScheme { scheme, allowed } => {
                write!(formatter, "disallowed URL scheme '{scheme}' (allowed: {})", allowed.join(", "))
            }
            Self::PathEscapesSandbox { path, roots } => {
                write!(formatter, "path escapes sandbox: {path} (roots: {})", roots.join(", "))
            }
            Self::SpawnFailed(message) => write!(formatter, "spawn failed: {message}"),
            Self::BackendFailed(message) => write!(formatter, "backend failed: {message}"),
        }
    }
}

impl std::error::Error for ActionError {}

/// Pluggable execution host. Implementors own their policy and spawn strategy.
pub trait ActionBackend {
    fn policy(&self) -> &ActionPolicy;
    /// Execute one already-validated request.
    fn run(&self, request: &ExecutionRequest) -> Result<ActionOutcome, ActionError>;
}

/// Real desktop host: explicit `program + args`, no shell interpretation.
#[derive(Debug)]
pub struct DesktopActionBackend {
    policy: ActionPolicy,
}

impl DesktopActionBackend {
    pub fn new() -> Self {
        Self { policy: ActionPolicy::default() }
    }

    pub fn with_policy(policy: ActionPolicy) -> Self {
        Self { policy }
    }
}

impl Default for DesktopActionBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionBackend for DesktopActionBackend {
    fn policy(&self) -> &ActionPolicy {
        &self.policy
    }

    fn run(&self, request: &ExecutionRequest) -> Result<ActionOutcome, ActionError> {
        // Deliberately NOT `sh -c` / `cmd /c`: args are passed verbatim.
        let output = Command::new(&request.program)
            .args(&request.args)
            .output()
            .map_err(|error| ActionError::SpawnFailed(error.to_string()))?;
        Ok(ActionOutcome {
            succeeded: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}

/// In-process backend that records every request it receives.
#[derive(Debug)]
pub struct MockActionBackend {
    policy: ActionPolicy,
    executions: RefCell<Vec<ExecutionRequest>>,
    response: RefCell<Result<ActionOutcome, String>>,
}

impl MockActionBackend {
    pub fn new() -> Self {
        Self::with_policy(ActionPolicy::default())
    }

    pub fn with_policy(policy: ActionPolicy) -> Self {
        Self {
            policy,
            executions: RefCell::new(Vec::new()),
            response: RefCell::new(Ok(ActionOutcome::success())),
        }
    }

    /// Mock whose `run` fails with `message` after recording the request.
    pub fn failing(message: impl Into<String>) -> Self {
        let backend = Self::new();
        backend.set_response(Err(message.into()));
        backend
    }

    pub fn set_response(&self, response: Result<ActionOutcome, String>) {
        *self.response.borrow_mut() = response;
    }

    pub fn executions(&self) -> Vec<ExecutionRequest> {
        self.executions.borrow().clone()
    }

    pub fn execution_count(&self) -> usize {
        self.executions.borrow().len()
    }

    pub fn reset(&self) {
        self.executions.borrow_mut().clear();
    }
}

impl Default for MockActionBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionBackend for MockActionBackend {
    fn policy(&self) -> &ActionPolicy {
        &self.policy
    }

    fn run(&self, request: &ExecutionRequest) -> Result<ActionOutcome, ActionError> {
        self.executions.borrow_mut().push(request.clone());
        match self.response.borrow().clone() {
            Ok(outcome) => Ok(outcome),
            Err(message) => Err(ActionError::BackendFailed(message)),
        }
    }
}

/// Reject empty strings, embedded NUL bytes and other control characters.
fn check_text(value: &str, what: &str) -> Result<(), ActionError> {
    if value.is_empty() {
        return Err(ActionError::InvalidInput(format!("empty {what}")));
    }
    if value.chars().any(|character| character.is_control()) {
        return Err(ActionError::InvalidInput(format!("control byte in {what}")));
    }
    Ok(())
}

/// RFC-3986 scheme split (`scheme:rest`); case is preserved for error reports.
fn split_scheme(url: &str) -> Option<&str> {
    let colon = url.find(':')?;
    let scheme = &url[..colon];
    let mut bytes = scheme.bytes();
    let first = bytes.next()?;
    if !first.is_ascii_alphabetic()
        || !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
    {
        return None;
    }
    Some(scheme)
}

fn validate_scheme(url: &str, policy: &ActionPolicy) -> Result<(), ActionError> {
    let scheme = split_scheme(url)
        .ok_or_else(|| ActionError::InvalidUrl(url.to_owned()))?
        .to_ascii_lowercase();
    if policy
        .url_schemes
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(&scheme))
    {
        Ok(())
    } else {
        Err(ActionError::DisallowedUrlScheme {
            scheme,
            allowed: policy.url_schemes.clone(),
        })
    }
}

/// Lexically resolve `.` and `..` without touching the filesystem.
fn lexical_normalize(path: &Path) -> Result<PathBuf, ()> {
    let mut normalised = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalised.pop() {
                    return Err(());
                }
            }
            Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                normalised.push(component.as_os_str());
            }
        }
    }
    if normalised.as_os_str().is_empty() {
        normalised.push(".");
    }
    Ok(normalised)
}

/// Confirm `path` is component-wise inside one of `policy.allowed_roots`.
fn sandbox_path(path: &str, policy: &ActionPolicy) -> Result<String, ActionError> {
    let roots: Vec<String> = policy
        .allowed_roots
        .iter()
        .map(|root| root.to_string_lossy().into_owned())
        .collect();
    let escape = || ActionError::PathEscapesSandbox { path: path.to_owned(), roots: roots.clone() };
    let target = lexical_normalize(Path::new(path)).map_err(|_| escape())?;
    let is_allowed = policy.allowed_roots.iter().any(|root| {
        lexical_normalize(root).is_ok_and(|normalised| target.starts_with(normalised))
    });
    if is_allowed {
        Ok(target.to_string_lossy().into_owned())
    } else {
        Err(escape())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_policy() -> ActionPolicy {
        ActionPolicy {
            allowed_roots: vec![std::env::temp_dir()],
            ..ActionPolicy::default()
        }
    }

    // PIN: http/https/file are accepted and reach the backend exactly once.
    #[test]
    fn pin_http_https_and_file_schemes_are_allowed() {
        let mock = MockActionBackend::new();
        for url in ["http://example.com/a", "https://example.com/b", "file:///tmp/a.txt"] {
            let action = LauncherAction::OpenUrl { url: url.to_owned() };
            assert!(action.execute(&mock).is_ok(), "{url} should be allowed");
        }
        assert_eq!(mock.execution_count(), 3);
        let expected_opener = ActionPolicy::default().url_opener;
        let executions = mock.executions();
        assert!(executions.iter().all(|request| request.program == expected_opener));
        assert_eq!(executions[0].args, vec!["http://example.com/a"]);
        assert_eq!(executions[0].kind, ExecutionKind::OpenUrl);
    }

    // PIN: javascript:/data:/vbscript: are rejected before any backend call.
    #[test]
    fn pin_javascript_and_other_dangerous_schemes_are_rejected() {
        let mock = MockActionBackend::new();
        for url in [
            "javascript:alert(1)",
            "data:text/html,<script>",
            "vbscript:msgbox(1)",
            "ftp://example.com/x",
            "not-a-url",
        ] {
            let action = LauncherAction::OpenUrl { url: url.to_owned() };
            let error = action.execute(&mock).unwrap_err();
            assert!(
                matches!(error, ActionError::DisallowedUrlScheme { .. } | ActionError::InvalidUrl(_)),
                "{url} -> {error:?}"
            );
        }
        assert_eq!(mock.execution_count(), 0, "rejected URLs must not reach the backend");
    }

    // PIN: an in-root file is opened via the configured opener.
    #[test]
    fn pin_sandbox_allows_in_root_file() {
        let policy = temp_policy();
        let mock = MockActionBackend::with_policy(policy.clone());
        let path = std::env::temp_dir().join("ameui-note.txt").to_string_lossy().into_owned();
        let action = LauncherAction::OpenFile { path: path.clone() };
        assert!(action.execute(&mock).is_ok());
        let executions = mock.executions();
        assert_eq!(executions.len(), 1);
        assert_eq!(executions[0].program, policy.file_opener);
        assert_eq!(executions[0].args, vec![path]);
        assert_eq!(executions[0].kind, ExecutionKind::OpenFile);
    }

    // PIN: traversal (relative and absolute) is rejected for OpenFile + RunScript.
    #[test]
    fn pin_path_traversal_is_rejected_before_backend() {
        let policy = temp_policy();
        let mock = MockActionBackend::with_policy(policy);
        let root = std::env::temp_dir();
        let escapes = [
            root.join("../../../../etc/passwd").to_string_lossy().into_owned(),
            "/etc/passwd".to_owned(),
            "../secret".to_owned(),
        ];
        for path in escapes {
            let open = LauncherAction::OpenFile { path: path.clone() };
            let error = open.execute(&mock).unwrap_err();
            assert!(matches!(error, ActionError::PathEscapesSandbox { .. }), "{path} -> {error:?}");
            let run = LauncherAction::RunScript { script: path, args: Vec::new() };
            assert!(matches!(run.execute(&mock), Err(ActionError::PathEscapesSandbox { .. })));
        }
        assert_eq!(mock.execution_count(), 0, "no escaping path may reach the backend");
    }

    // PIN: the mock records the exact program and exact, unmodified args.
    #[test]
    fn pin_mock_receives_exact_program_and_args() {
        let mock = MockActionBackend::new();
        let args = vec![
            "--flag".to_owned(),
            "a b".to_owned(),
            "x; rm -rf /".to_owned(),
            "$(whoami)".to_owned(),
        ];
        let action = LauncherAction::LaunchApp {
            program: "/usr/bin/tool".into(),
            args: args.clone(),
        };
        assert!(action.execute(&mock).is_ok());
        let executions = mock.executions();
        assert_eq!(executions.len(), 1);
        assert_eq!(executions[0].program, "/usr/bin/tool");
        assert_eq!(executions[0].args, args);
        assert_eq!(executions[0].kind, ExecutionKind::LaunchApp);
    }

    // PIN: a backend failure propagates to the caller as ActionError.
    #[test]
    fn pin_backend_failure_surfaces_to_caller() {
        let mock = MockActionBackend::failing("disk on fire");
        let action = LauncherAction::Custom { program: "tool".into(), args: Vec::new() };
        let error = action.execute(&mock).unwrap_err();
        assert_eq!(error, ActionError::BackendFailed("disk on fire".into()));
        assert_eq!(mock.execution_count(), 1, "the request still reached the backend");
    }

    // PIN: on a real backend, metacharacters are literal data, never a shell.
    #[cfg(unix)]
    #[test]
    fn pin_no_shell_metacharacter_interpretation_on_real_backend() {
        let backend = DesktopActionBackend::new();
        const LITERAL: &str = "alive; $(echo pwned) > /tmp/ameui-never-created";
        let action = LauncherAction::LaunchApp {
            program: "/bin/echo".into(),
            args: vec![LITERAL.to_owned()],
        };
        let outcome = action.execute(&backend).expect("/bin/echo is available on unix");
        assert!(outcome.succeeded, "{:?}", outcome.stderr);
        assert_eq!(String::from_utf8_lossy(&outcome.stdout).trim_end(), LITERAL);
    }

    // PIN: all six variants map to distinct semantic tags.
    #[test]
    fn pin_every_variant_has_a_distinct_kind() {
        let root = std::env::temp_dir().join("s.rs").to_string_lossy().into_owned();
        let actions = [
            LauncherAction::LaunchApp { program: "p".into(), args: vec![] },
            LauncherAction::OpenFile { path: root.clone() },
            LauncherAction::OpenUrl { url: "https://example.com".into() },
            LauncherAction::RunScript { script: root, args: vec![] },
            LauncherAction::SystemSetting { program: "p".into(), args: vec![] },
            LauncherAction::Custom { program: "p".into(), args: vec![] },
        ];
        let kinds: Vec<ExecutionKind> = actions.iter().map(|action| action.kind()).collect();
        assert_eq!(kinds.len(), 6);
        for (index, kind) in kinds.iter().enumerate() {
            assert!(!kinds[..index].contains(kind), "duplicate kind: {kind:?}");
        }
    }

    // PIN: NUL bytes and empty programs are rejected before execution.
    #[test]
    fn pin_invalid_program_and_nul_bytes_are_rejected() {
        let mock = MockActionBackend::new();
        let empty = LauncherAction::LaunchApp { program: String::new(), args: vec![] };
        assert!(matches!(empty.execute(&mock), Err(ActionError::InvalidInput(_))));
        let nul = LauncherAction::LaunchApp { program: "bad\0name".into(), args: vec![] };
        assert!(matches!(nul.execute(&mock), Err(ActionError::InvalidInput(_))));
        let url = LauncherAction::OpenUrl { url: "https://a\0b".into() };
        assert!(matches!(url.execute(&mock), Err(ActionError::InvalidInput(_))));
        assert_eq!(mock.execution_count(), 0);
    }
}
