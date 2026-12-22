use super::*;

/// REQ-513: guarded async actions must not double-fire while in flight, and
/// completion/failure must restore the idle state (failure also notifies).
const SOURCE: &str = r#"
app AsyncGuardProbe {
  window { title: "A" size: 320, 200 min_size: 240, 160 }
  state count: Int = 0;
  action load { count = count + 1; }
  view { Button("Load", action: load) }
}
"#;

fn runtime() -> AmeRuntime {
    compile("req513_async_guard.ame", SOURCE).expect("source compiles")
}

#[test]
fn guarded_action_ignores_duplicate_dispatch_until_completed() {
    let mut runtime = runtime();
    runtime.guard_async_action("load").expect("guard registers");
    runtime.invoke_action("load").expect("first dispatch");
    runtime
        .invoke_action("load")
        .expect("duplicate is silently ignored");
    assert_eq!(
        runtime.state("count"),
        Some(&Value::Int(1)),
        "a second click while loading must not re-run the action"
    );
    assert!(runtime.is_async_action_running("load"));

    runtime.complete_async_action("load", Ok(()));
    assert!(!runtime.is_async_action_running("load"));
    runtime
        .invoke_action("load")
        .expect("dispatch after completion");
    assert_eq!(runtime.state("count"), Some(&Value::Int(2)));
}

#[test]
fn failed_async_action_restores_and_notifies() {
    let mut runtime = runtime();
    runtime.guard_async_action("load").expect("guard registers");
    runtime.invoke_action("load").expect("first dispatch");
    runtime.complete_async_action("load", Err("network down".to_owned()));

    assert!(
        !runtime.is_async_action_running("load"),
        "failure clears busy"
    );
    let toasts = runtime.drain_toasts();
    assert!(
        toasts
            .iter()
            .any(|toast| toast.message.contains("network down")),
        "failure must propose an automatic error toast"
    );
}

#[test]
fn cancel_restores_guarded_action() {
    let mut runtime = runtime();
    runtime.guard_async_action("load").expect("guard registers");
    runtime.invoke_action("load").expect("first dispatch");
    runtime.cancel_async_action("load");
    assert!(!runtime.is_async_action_running("load"));
    runtime
        .invoke_action("load")
        .expect("dispatch after cancel");
    assert_eq!(runtime.state("count"), Some(&Value::Int(2)));
}
