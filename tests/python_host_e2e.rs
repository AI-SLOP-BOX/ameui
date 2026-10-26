use std::{
    process::Command,
    thread,
    time::{Duration, Instant},
};

#[test]
fn python_frontend_round_trips_assets_through_the_real_headless_rust_host() {
    let python = if Command::new("python3").arg("--version").output().is_ok() {
        "python3"
    } else {
        "python"
    };
    let script = r##"
import sys
from ame_ui import JsonHost, asset_image, build_tree, text

binary = sys.argv[1]
host = JsonHost([binary, "--headless"])
events = None
try:
    host.send_tree(build_tree(asset_image("gallery.hero", 1, 64, 48, fit="cover")))
    events = host.events()
    ready = next(events)
    assert ready["type"] == "ready" and ready["mode"] == "headless", ready
    requested = next(events)
    assert requested["type"] == "asset_requested", requested
    assert requested["data"] == {"asset_id": "gallery.hero", "revision": 1}, requested
    placeholder = next(events)
    assert placeholder["type"] == "headless_frame", placeholder
    assert placeholder["assets"] == [{"asset_id": "gallery.hero", "revision": 1, "status": "requested"}], placeholder

    host.send_asset(
        "gallery.hero", 1, "image/svg+xml",
        b'<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="#26756d"/></svg>'
    )
    loaded = next(events)
    assert loaded["type"] == "headless_frame" and loaded["scene_recorded"], loaded
    assert not loaded["timed_out"], loaded
    assert loaded["assets"] == [{"asset_id": "gallery.hero", "revision": 1, "status": "ready"}], loaded

    host.send_theme("dark")
    themed = next(events)
    assert themed["theme"] == "dark", themed
    host.send_tree(build_tree(text("asset removed")))
    removed = next(events)
    assert removed["assets"] == [], removed

    # A provider response can race with removal; the host must discard it.
    host.send_asset("gallery.hero", 1, "image/svg+xml", b"<svg/>")
    host.send_tree(build_tree(asset_image("gallery.hero", 2, 64, 48)))
    requested_v2 = next(events)
    assert requested_v2["type"] == "asset_requested", requested_v2
    placeholder_v2 = next(events)
    assert placeholder_v2["assets"][0]["revision"] == 2, placeholder_v2
    host.fail_asset("gallery.hero", 2, "not found")
    failed = next(events)
    assert failed["assets"] == [{"asset_id": "gallery.hero", "revision": 2, "status": "failed"}], failed
    assert not failed["timed_out"], failed

    host.send_tree(build_tree(asset_image("gallery.hero", 3, 64, 48)))
    requested_v3 = next(events)
    assert requested_v3["type"] == "asset_requested", requested_v3
    _ = next(events)  # placeholder while Python supplies the revision
    host.send_asset("gallery.hero", 3, "image/svg+xml", b"<svg")
    decode_failed = next(events)
    assert decode_failed["assets"] == [{"asset_id": "gallery.hero", "revision": 3, "status": "failed"}], decode_failed

    host._write('{"type":"unsupported"}')
    host.send_theme("light")
    recovered = next(events)
    assert recovered["theme"] == "light", recovered
finally:
    host.close()
assert host.returncode == 0, host.returncode
"##;

    let python_path = format!("{}/python", env!("CARGO_MANIFEST_DIR"));
    let mut child = Command::new(python)
        .arg("-c")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_json_host"))
        .env("PYTHONPATH", python_path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("Python must be available to run the cross-language integration test");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        if child
            .try_wait()
            .expect("poll Python host integration")
            .is_some()
        {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let output = child
                .wait_with_output()
                .expect("collect timed-out integration output");
            panic!(
                "Python-to-Rust host integration timed out.\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        thread::sleep(Duration::from_millis(25));
    }
    let result = child
        .wait_with_output()
        .expect("collect integration output");
    assert!(
        result.status.success(),
        "Python-to-Rust host integration failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("ignored invalid host update"),
        "the host must report malformed updates to stderr"
    );
}

#[test]
fn python_host_updates_bindings_in_a_running_ame_program() {
    let python = if Command::new("python3").arg("--version").output().is_ok() {
        "python3"
    } else {
        "python"
    };
    let script = r##"
import sys
from ame_ui import JsonHost

host = JsonHost([sys.argv[1], "--ame", sys.argv[2], "--headless"])
events = host.events()
try:
    ready = next(events)
    assert ready["type"] == "ready" and ready["mode"] == "ame_headless", ready
    assert next(events)["type"] == "headless_frame"

    host.send_binding("query", "東京")
    accepted = next(events)
    assert accepted == {"type": "binding_updated", "name": "query", "value": "東京"}, accepted
    assert next(events)["type"] == "headless_frame"

    for name in ("maybe_count", "maybe_zoom", "maybe_enabled", "maybe_label"):
        host.send_binding(name, None)
        accepted = next(events)
        assert accepted == {"type": "binding_updated", "name": name, "value": None}, accepted
        assert next(events)["type"] == "headless_frame"

    # An integer JSON token must be normalized for a declared Float? binding.
    host.send_binding("maybe_zoom", 1)
    accepted = next(events)
    assert accepted == {"type": "binding_updated", "name": "maybe_zoom", "value": 1}, accepted
    assert next(events)["type"] == "headless_frame"

    for name, value in (("maybe_count", 42), ("maybe_enabled", True), ("maybe_label", "東京")):
        host.send_binding(name, value)
        accepted = next(events)
        assert accepted == {"type": "binding_updated", "name": name, "value": value}, accepted
        assert next(events)["type"] == "headless_frame"

    host.send_binding("query", False)
    rejected = next(events)
    assert rejected["type"] == "error" and rejected["binding"] == "query", rejected

    host.send_theme("dark")
    assert next(events)["theme"] == "dark"
finally:
    host.close()
assert host.returncode == 0, host.returncode
"##;

    let python_path = format!("{}/python", env!("CARGO_MANIFEST_DIR"));
    let source = format!(
        "{}/examples/host_bound_controls.ame",
        env!("CARGO_MANIFEST_DIR")
    );
    let result = Command::new(python)
        .arg("-c")
        .arg(script)
        .arg(env!("CARGO_BIN_EXE_json_host"))
        .arg(source)
        .env("PYTHONPATH", python_path)
        .output()
        .expect("Python must be available for the Ame host integration");
    assert!(
        result.status.success(),
        "Python .ame host integration failed.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}
