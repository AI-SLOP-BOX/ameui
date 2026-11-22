//! Measurement pins for the pure launcher action executor (`launcher_actions`).
//!
//! These go through the crate's PUBLIC `ame_ui::launcher_actions` API and assert
//! cross-cutting properties the inline unit tests do not combine in one place:
//! * a single configurable, case-insensitive URL allowlist both admits http(s)
//!   and rejects javascript:/data:/ftp while the mock records the exact request;
//! * lexical path normalisation both accepts a harmless in-root `..` and
//!   rejects escapes, with `validate()` proven side-effect free and identical
//!   to what `execute()` later hands the backend;
//! * the mock accumulates the exact program, verbatim metacharacter args and
//!   kind tag for several actions in order;
//! * on a real (unix) backend the same metacharacters stay literal data and a
//!   would-be shell redirection target is never created.

use ame_ui::launcher_actions::{
    ActionBackend, ActionError, ActionPolicy, DesktopActionBackend, ExecutionKind, ExecutionRequest,
    LauncherAction, MockActionBackend,
};

/// URL allowlist is case-insensitive; only allowed schemes reach the backend,
/// with the opener program and the URL as its single literal argument.
#[test]
fn url_allowlist_admits_http_and_rejects_dangerous_schemes() {
    let policy = ActionPolicy {
        url_schemes: vec!["HTTP".into(), "https".into()],
        file_opener: "open-file".into(),
        url_opener: "open-url".into(),
        ..ActionPolicy::default()
    };
    let mock = MockActionBackend::with_policy(policy.clone());

    let allowed = ["HTTP://example.com/a", "https://example.com/b?q=1"];
    let validated: Vec<_> = allowed
        .iter()
        .map(|url| {
            let action = LauncherAction::OpenUrl { url: (*url).to_owned() };
            let request = action.validate(&policy).expect("allowed scheme validates");
            assert_eq!(request.kind, ExecutionKind::OpenUrl);
            request
        })
        .collect();
    // `validate` is pure: neither call recorded an execution yet.
    assert_eq!(mock.execution_count(), 0, "validate must not call the backend");
    for url in allowed {
        let action = LauncherAction::OpenUrl { url: url.to_owned() };
        assert!(action.execute(&mock).is_ok(), "{url} should execute");
    }
    assert_eq!(mock.executions(), validated, "execute produces exactly what validate built");

    for url in [
        "javascript:alert(1)",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
        "ftp://example.com/x",
        "file:///etc/passwd", // file is allowed by default, not by this policy
        "not-a-url",
    ] {
        let action = LauncherAction::OpenUrl { url: url.to_owned() };
        let error = action.execute(&mock).unwrap_err();
        assert!(
            matches!(error, ActionError::DisallowedUrlScheme { .. } | ActionError::InvalidUrl(_)),
            "{url} -> {error:?}"
        );
    }

    assert_eq!(mock.execution_count(), allowed.len());
    let executions = mock.executions();
    for (request, url) in executions.iter().zip(allowed) {
        assert_eq!(request.program, policy.url_opener);
        assert_eq!(request.args, vec![url]);
        assert_eq!(request.kind, ExecutionKind::OpenUrl);
    }
}

/// Sandboxing is lexical and component-wise: a `..` that stays inside a root
/// is accepted and normalised, while escapes are rejected before any backend
/// call. `validate()` and `execute()` agree exactly on the accepted request.
#[test]
fn sandbox_normalises_in_root_paths_and_rejects_escapes() {
    let root = std::env::temp_dir();
    let policy = ActionPolicy {
        allowed_roots: vec![root.clone()],
        file_opener: "opener".into(),
        url_opener: "opener".into(),
        ..ActionPolicy::default()
    };
    let mock = MockActionBackend::with_policy(policy.clone());

    // A harmless `..` that resolves back inside the root is allowed, and the
    // path handed to the opener is the lexical normal form, not the raw string.
    let inside = root.join("sub/../ameui-in-root.txt").to_string_lossy().into_owned();
    let expected = root.join("ameui-in-root.txt").to_string_lossy().into_owned();
    let action = LauncherAction::OpenFile { path: inside };
    let validated = action.validate(&policy).expect("normalised path stays in root");
    assert_eq!(validated.program, "opener");
    assert_eq!(validated.args, vec![expected]);
    assert_eq!(validated.kind, ExecutionKind::OpenFile);
    assert!(action.execute(&mock).is_ok());
    assert_eq!(mock.executions(), vec![validated], "execute == validate");

    // Relative leading `..`, an absolute path outside the root and a deep
    // traversal are all rejected for both path-carrying actions.
    let escapes = [
        "../secret".to_owned(),
        "/etc/passwd".to_owned(),
        root.join("../../../../etc/passwd").to_string_lossy().into_owned(),
    ];
    for path in escapes {
        let open = LauncherAction::OpenFile { path: path.clone() };
        assert!(matches!(open.validate(&policy), Err(ActionError::PathEscapesSandbox { .. })));
        assert!(open.execute(&mock).is_err());
        let run = LauncherAction::RunScript { script: path, args: Vec::new() };
        assert!(matches!(run.execute(&mock), Err(ActionError::PathEscapesSandbox { .. })));
    }
    assert_eq!(mock.execution_count(), 1, "no escaping path reached the backend");
}

/// The mock records exact values for every action in order: program, verbatim
/// args (including shell metacharacters), and the distinct semantic kind.
#[test]
fn mock_records_exact_program_args_and_kinds_in_order() {
    let mock = MockActionBackend::new();
    let metachar_args = vec![
        "--flag".to_owned(),
        "a b".to_owned(),
        "x; rm -rf /".to_owned(),
        "$(whoami)".to_owned(),
        "`id` && echo pwned".to_owned(),
    ];
    let actions = [
        LauncherAction::LaunchApp { program: "/usr/bin/tool".into(), args: metachar_args.clone() },
        LauncherAction::Custom { program: "custom-bin".into(), args: vec!["*".into()] },
        LauncherAction::SystemSetting { program: "defaults".into(), args: vec!["write".into()] },
    ];

    let mut expected = Vec::<ExecutionRequest>::new();
    for action in &actions {
        let validated = action.validate(mock.policy()).expect("trusted programs validate");
        assert!(action.execute(&mock).is_ok());
        expected.push(validated);
    }

    assert_eq!(mock.execution_count(), actions.len());
    assert_eq!(mock.executions(), expected);
    let executions = mock.executions();
    assert_eq!(executions[0].program, "/usr/bin/tool");
    assert_eq!(executions[0].args, metachar_args, "args are literal, never shell-parsed");
    let kinds: Vec<ExecutionKind> = executions.iter().map(|request| request.kind).collect();
    assert_eq!(kinds, [ExecutionKind::LaunchApp, ExecutionKind::Custom, ExecutionKind::SystemSetting]);

    mock.reset();
    assert_eq!(mock.execution_count(), 0);
    assert!(mock.executions().is_empty());
}

/// On a real backend the same metacharacters are literal process arguments,
/// not a shell program: stdout echoes them verbatim and no redirection file is
/// created. A configured backend failure also surfaces through the public API.
#[cfg(unix)]
#[test]
fn real_backend_keeps_metacharacters_literal() {
    let backend = DesktopActionBackend::new();
    let marker = std::env::temp_dir().join(format!("ameui-no-shell-{}.txt", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let literal = format!("alive; $(echo pwned) > {}", marker.to_string_lossy());

    let action = LauncherAction::LaunchApp {
        program: "/bin/echo".into(),
        args: vec![literal.clone()],
    };
    let outcome = action.execute(&backend).expect("/bin/echo is available on unix");
    assert!(outcome.succeeded, "{:?}", outcome.stderr);
    assert_eq!(String::from_utf8_lossy(&outcome.stdout).trim_end(), literal);
    assert!(!marker.exists(), "shell redirection must not have happened");
    let _ = std::fs::remove_file(&marker);

    // Failure of an arbitrary backend is reported, after recording the request.
    let failing = MockActionBackend::failing("boom");
    let custom = LauncherAction::Custom { program: "tool".into(), args: Vec::new() };
    assert_eq!(custom.execute(&failing).unwrap_err(), ActionError::BackendFailed("boom".into()));
    assert_eq!(failing.execution_count(), 1);
}
