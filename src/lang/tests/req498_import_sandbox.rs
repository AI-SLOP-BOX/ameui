use super::*;

const APP_BODY: &str = "app SandboxProbe { window { title: \"Sandbox\" size: 640, 480 min_size: 400, 300 } view { Text(\"safe\") } }\n";

fn temp_project(tag: &str) -> std::path::PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base =
        std::env::temp_dir().join(format!("ame-req498-{tag}-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(base.join("project")).unwrap();
    // A real fragment that lives just outside the project root. Without the
    // sandbox guard it is expanded into the program.
    std::fs::write(
        base.join("secret.ame"),
        "component Leaked() { Text(\"secret\") }\n",
    )
    .unwrap();
    base
}

/// REQ-498 pin: in sandbox mode an import that walks out of the project root
/// must fail with a diagnostic that names the import and its source line.
#[test]
fn sandbox_mode_rejects_import_escaping_project_root() {
    let base = temp_project("escape");
    let project = base.join("project");
    let root = project.join("main.ame");
    std::fs::write(&root, format!("import \"../secret.ame\";\n{APP_BODY}")).unwrap();

    let error = compile_file_with_options(
        &root,
        &CompileOptions {
            sandbox_root: Some(project.clone()),
        },
    )
    .unwrap_err();

    assert!(error.source.ends_with("main.ame"), "{error}");
    assert_eq!(
        error.line, 1,
        "must point at the offending import line: {error}"
    );
    assert!(
        error.message.contains("escapes the sandbox root"),
        "{error}"
    );
    assert!(error.message.contains("../secret.ame"), "{error}");

    std::fs::remove_dir_all(base).unwrap();
}

/// A transitive import must be checked too: the root file stays inside the
/// sandbox, but a nested fragment reaches back out with `../../secret.ame`.
#[test]
fn sandbox_mode_rejects_transitive_import_escaping_project_root() {
    let base = temp_project("transitive");
    let project = base.join("project");
    std::fs::create_dir_all(project.join("sub")).unwrap();
    std::fs::write(
        project.join("sub/inner.ame"),
        "import \"../../secret.ame\";\ncomponent Inner() { Text(\"inner\") }\n",
    )
    .unwrap();
    let root = project.join("main.ame");
    std::fs::write(&root, format!("import \"sub/inner.ame\";\n{APP_BODY}")).unwrap();

    let error = compile_file_with_options(
        &root,
        &CompileOptions {
            sandbox_root: Some(project.clone()),
        },
    )
    .unwrap_err();

    assert!(error.source.ends_with("inner.ame"), "{error}");
    assert_eq!(
        error.line, 1,
        "must point at the nested import line: {error}"
    );
    assert!(
        error.message.contains("escapes the sandbox root"),
        "{error}"
    );

    std::fs::remove_dir_all(base).unwrap();
}

/// Positive control: an in-root import is unaffected by sandbox mode.
#[test]
fn sandbox_mode_allows_import_inside_project_root() {
    let base = temp_project("allowed");
    let project = base.join("project");
    std::fs::write(
        project.join("widget.ame"),
        "component Offered() { Text(\"offered\") }\n",
    )
    .unwrap();
    let root = project.join("main.ame");
    std::fs::write(&root, format!("import \"widget.ame\";\n{APP_BODY}")).unwrap();

    compile_file_with_options(
        &root,
        &CompileOptions {
            sandbox_root: Some(project.clone()),
        },
    )
    .expect("in-root import compiles in sandbox mode");

    std::fs::remove_dir_all(base).unwrap();
}

/// Opt-in control: without a sandbox root the historical behaviour (following
/// `../` imports) is preserved, so the guard is strictly opt-in.
#[test]
fn out_of_root_import_is_allowed_without_sandbox_mode() {
    let base = temp_project("opt_in");
    let project = base.join("project");
    let root = project.join("main.ame");
    std::fs::write(&root, format!("import \"../secret.ame\";\n{APP_BODY}")).unwrap();

    compile_file(&root).expect("no sandbox root means unrestricted imports");

    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn sandbox_mode_rejects_absolute_import_even_inside_project_root() {
    let root = temp_project("absolute_import");
    let helper = root.join("helper.ame");
    std::fs::write(&helper, "component Chip(label: String) { Text(label) }\n").unwrap();
    let app = root.join("main.ame");
    let source = format!(
        "import \"{}\";\napp Test {{ window {{ title: \"T\" size: 320, 240 min_size: 200, 160 }} view {{ Text(\"x\") }} }}\n",
        helper.display()
    );
    std::fs::write(&app, source).unwrap();

    let options = CompileOptions {
        sandbox_root: Some(root.clone()),
    };
    let error = compile_file_with_options(&app, &options).expect_err("absolute import rejected");
    assert!(
        error.message.contains("must be relative") || error.message.contains("escapes"),
        "unexpected error: {error}"
    );
    let _ = std::fs::remove_dir_all(&root);
}
