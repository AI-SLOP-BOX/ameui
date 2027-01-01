use super::*;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

static PROBE_TEMP_LOCK: Mutex<()> = Mutex::new(());

fn write_probe_script(name: &str, body: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "amec-host-probe-test-{name}-{}.sh",
        std::process::id()
    ));
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut permissions = std::fs::metadata(&path).unwrap().permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(&path, permissions).unwrap();
    path
}

fn process_alive(pid: u32) -> bool {
    Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[test]
fn returns_parsed_probe_response() {
    let script = write_probe_script(
        "ok",
        "read line\necho '{\"ok\":true,\"data\":{\"value\":7}}'",
    );
    let mut client = ProbeClient::spawn(&script).unwrap();
    let data = client.call(json!({ "op": "state" })).unwrap();
    assert_eq!(data["value"], 7);
    assert!(client.shutdown().is_ok());
    let _ = std::fs::remove_file(script);
}

#[test]
fn rejects_oversized_probe_response() {
    let script = write_probe_script(
        "oversized",
        &format!("read line\nhead -c {} /dev/zero", MAX_PROBE_LINE_BYTES + 16),
    );
    let mut client = ProbeClient::spawn(&script).unwrap();
    let err = client.call(json!({ "op": "state" })).unwrap_err();
    assert!(err.contains("exceeded"), "unexpected error: {err}");
    assert!(client.shutdown().is_ok());
    let _ = std::fs::remove_file(script);
}

#[test]
fn shutdown_kills_hanging_child() {
    let script = write_probe_script("hang", "read line\nexec sleep 30 1>/dev/null");
    let client = ProbeClient::spawn(&script).unwrap();
    let pid = client.child.id();
    let started = Instant::now();
    client.shutdown().unwrap();
    assert!(
        started.elapsed() < PROBE_SHUTDOWN_TIMEOUT + Duration::from_secs(2),
        "shutdown took {:?}",
        started.elapsed()
    );
    assert!(!process_alive(pid), "child {pid} survived shutdown");
    let _ = std::fs::remove_file(script);
}

#[test]
fn drop_kills_child_without_shutdown() {
    let script = write_probe_script("drop", "exec sleep 30");
    let client = ProbeClient::spawn(&script).unwrap();
    let pid = client.child.id();
    drop(client);
    assert!(!process_alive(pid), "child {pid} survived drop");
    let _ = std::fs::remove_file(script);
}

#[test]
fn text_assertions_honor_exact_atomically() {
    let texts = vec!["Hello world".to_owned(), "Other".to_owned()];
    let exact = TextRequest {
        expected: "Hello".to_owned(),
        match_mode: TextMatchMode::Exact,
    };
    let exact_full = TextRequest {
        expected: "Hello world".to_owned(),
        match_mode: TextMatchMode::Exact,
    };
    let contains = TextRequest {
        expected: "Hello".to_owned(),
        match_mode: TextMatchMode::Contains,
    };
    assert!(!text_assertion_passed(&texts, &exact));
    assert!(text_assertion_passed(&texts, &exact_full));
    assert!(text_assertion_passed(&texts, &contains));
}

#[test]
fn rejects_unsupported_interaction() {
    let script = write_probe_script(
        "unsupported",
        "while read line; do echo '{\"ok\":true,\"data\":{}}'; done",
    );
    let err =
        run_host_app_probe(script.clone(), vec!["--tab".into(), "next".into()]).unwrap_err();
    assert!(err.contains("does not support"), "unexpected error: {err}");
    let _ = std::fs::remove_file(script);
}

#[test]
fn rejects_assertions_the_probe_does_not_evaluate() {
    let script = write_probe_script(
        "unused",
        "while read line; do echo '{\"ok\":true,\"data\":{}}'; done",
    );
    for args in [
        vec!["--assert-bounds".to_owned(), "Save=0,0,10,10".to_owned()],
        vec!["--assert-state".to_owned(), "count=1".to_owned()],
        vec!["--assert-focused".to_owned(), "Save".to_owned()],
        vec!["--assert-centered".to_owned(), "Save".to_owned()],
        vec!["--assert-a11y-complete".to_owned()],
        vec!["--find-min-width".to_owned(), "100:400:50:10".to_owned()],
        vec![
            "--click".to_owned(),
            "10,10".to_owned(),
            "--sample-ms".to_owned(),
            "100".to_owned(),
        ],
    ] {
        let err = run_host_app_probe(script.clone(), args.clone()).unwrap_err();
        assert!(
            err.contains("does not support"),
            "{args:?}: unexpected error: {err}"
        );
    }
    let _ = std::fs::remove_file(script);
}

#[cfg(unix)]
#[test]
fn removes_probe_temp_dir_when_a_probe_call_fails() {
    let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let probe_dirs = || {
        std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("amec-host-probe-")
                    && entry.file_type().is_ok_and(|kind| kind.is_dir())
            })
            .count()
    };
    let before = probe_dirs();
    let script = write_probe_script(
        "snapshot_fail",
        "while read line; do case \"$line\" in *snapshot*) echo '{\"ok\":false,\"error\":\"boom\"}';; *) echo '{\"ok\":true,\"data\":{}}';; esac; done",
    );
    let err =
        run_host_app_probe(script.clone(), vec!["--assert-visual-changed".into()]).unwrap_err();
    assert!(err.contains("boom"), "unexpected error: {err}");
    assert_eq!(before, probe_dirs(), "probe temp directory leaked");
    let _ = std::fs::remove_file(script);
}

#[test]
fn drag_modifiers_are_sent_and_no_jump_is_evaluated() {
    let log = std::env::temp_dir().join(format!(
        "amec-host-probe-drag-modifiers-{}.log",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&log);
    let body = format!(
        r#"while read line; do
  printf '%s\n' "$line" >> '{log}'
  case "$line" in
*'"op":"drag_canvas"'*) echo '{{"ok":true,"data":{{"steps":4,"per_step_delta_px":[2.5,2.5,2.5,2.5],"max_step_delta_px":2.5}}}}' ;;
*) echo '{{"ok":true,"data":{{}}}}' ;;
  esac
done"#,
        log = log.display()
    );
    let script = write_probe_script("drag_modifiers", &body);
    let args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@4".to_owned(),
        "--drag-modifiers".to_owned(),
        "shift".to_owned(),
        "--drag-modifiers-at".to_owned(),
        "0.5=".to_owned(),
        "--assert-no-jump".to_owned(),
        "5".to_owned(),
    ];
    run_host_app_probe(script.clone(), args).expect("probe should pass");
    let recorded = std::fs::read_to_string(&log).unwrap();
    assert!(
        recorded.contains("\"modifiers\":[\"shift\"]"),
        "drag request missing modifiers: {recorded}"
    );
    assert!(
        recorded.contains("\"modifiers_at\":{\"0.5\":[]}"),
        "drag request missing modifiers_at: {recorded}"
    );
    let failing_args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@4".to_owned(),
        "--assert-no-jump".to_owned(),
        "1".to_owned(),
    ];
    let err = run_host_app_probe(script.clone(), failing_args).unwrap_err();
    assert!(err.contains("--assert-no-jump failed"), "unexpected: {err}");
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_file(log);
}

fn write_snapshot_region_script(
    name: &str,
    before: &Path,
    after: &Path,
    alternate: bool,
) -> PathBuf {
    let dir = before.parent().unwrap();
    let count = dir.join(format!("snapshot-count-{name}"));
    let _ = std::fs::remove_file(&count);
    let tail = if alternate {
        format!(
            "      if [ \"$n\" -eq 1 ]; then cp '{}' \"$path\"; elif [ \"$n\" -eq 2 ]; then cp '{}' \"$path\"; elif [ $((n % 2)) -eq 0 ]; then cp '{}' \"$path\"; else cp '{}' \"$path\"; fi",
            before.display(),
            after.display(),
            before.display(),
            after.display()
        )
    } else {
        format!(
            "      if [ \"$n\" -eq 1 ]; then cp '{}' \"$path\"; else cp '{}' \"$path\"; fi",
            before.display(),
            after.display()
        )
    };
    let body = format!(
        r#"while read line; do
  case "$line" in
*'"op":"snapshot"'*)
  path=$(printf '%s' "$line" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
  n=$(cat '{count}' 2>/dev/null || echo 0)
  n=$((n + 1))
  printf '%s' "$n" > '{count}'
{tail}
  echo '{{"ok":true,"data":{{}}}}'
  ;;
*) echo '{{"ok":true,"data":{{}}}}' ;;
  esac
done"#,
        count = count.display(),
        tail = tail,
    );
    write_probe_script(name, &body)
}

fn write_test_snapshots() -> (PathBuf, PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("amec-region-fixture-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let before_path = dir.join("fixture-before.png");
    let after_path = dir.join("fixture-after.png");
    let before = image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
    let mut after = before.clone();
    for y in 10..30 {
        for x in 10..30 {
            after.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        }
    }
    ame_ui::testing::save_snapshot_png(&before, &before_path).unwrap();
    ame_ui::testing::save_snapshot_png(&after, &after_path).unwrap();
    (dir, before_path, after_path)
}

#[test]
fn region_color_and_region_diff_are_evaluated() {
    let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, before_path, after_path) = write_test_snapshots();
    let script = write_snapshot_region_script("region_ok", &before_path, &after_path, false);
    let args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@2".to_owned(),
        "--assert-region-diff".to_owned(),
        "10,10,20,20=0.9".to_owned(),
        "--assert-region-color".to_owned(),
        "10,10,20,20=#ff0000,2,0.9".to_owned(),
    ];
    run_host_app_probe(script.clone(), args).expect("region assertions should pass");
    let _ = std::fs::remove_file(&dir.join(format!("snapshot-count-region_ok")));
    let bad_diff = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@2".to_owned(),
        "--assert-region-diff".to_owned(),
        "40,40,10,10=0.5".to_owned(),
    ];
    let err = run_host_app_probe(script.clone(), bad_diff).unwrap_err();
    assert!(
        err.contains("region diff assertion failed"),
        "unexpected: {err}"
    );
    let _ = std::fs::remove_file(&dir.join("snapshot-count-region_ok"));
    let bad_color = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@2".to_owned(),
        "--assert-region-color".to_owned(),
        "10,10,20,20=#00ff00,2,0.9".to_owned(),
    ];
    let err = run_host_app_probe(script.clone(), bad_color).unwrap_err();
    assert!(
        err.contains("region color assertion failed"),
        "unexpected: {err}"
    );
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn snap_stability_requires_identical_frames() {
    let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, before_path, after_path) = write_test_snapshots();
    let script = write_snapshot_region_script("stable", &before_path, &after_path, false);
    let args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@2".to_owned(),
        "--assert-snap-stable".to_owned(),
        "3".to_owned(),
    ];
    run_host_app_probe(script.clone(), args).expect("stable frames should pass");
    let _ = std::fs::remove_file(dir.join("snapshot-count-stable"));
    let wobble_script = write_snapshot_region_script("wobble", &before_path, &after_path, true);
    let wobble_args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@2".to_owned(),
        "--assert-snap-stable".to_owned(),
        "4".to_owned(),
    ];
    let err = run_host_app_probe(wobble_script.clone(), wobble_args).unwrap_err();
    assert!(
        err.contains("--assert-snap-stable failed"),
        "unexpected: {err}"
    );
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_file(wobble_script);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn no_jump_prefers_target_channel_with_source_reporting() {
    let jump = vec![json!({
        "max_step_delta_px": 2.5,
        "max_target_step_delta_px": 200.0,
    })];
    let (report, failed) = evaluate_no_jump(&jump, 12.0).unwrap();
    assert!(failed);
    assert_eq!(report["source"], "target_position");
    assert_eq!(report["max_step_delta_px"], 200.0);
    let smooth = vec![json!({
        "max_step_delta_px": 200.0,
        "max_target_step_delta_px": 1.0,
    })];
    let (report, failed) = evaluate_no_jump(&smooth, 12.0).unwrap();
    assert!(!failed);
    assert_eq!(report["source"], "target_position");
    let fallback = vec![json!({ "max_step_delta_px": 2.5 })];
    let (report, failed) = evaluate_no_jump(&fallback, 12.0).unwrap();
    assert!(!failed);
    assert_eq!(report["source"], "pointer_interpolation");
}

#[test]
fn no_jump_fails_when_target_jumps_even_if_pointer_is_smooth() {
    let script = write_probe_script(
        "target_jump",
        r#"while read line; do
  case "$line" in
*'"op":"drag_canvas"'*) echo '{"ok":true,"data":{"steps":4,"per_step_delta_px":[2.5,2.5,2.5,2.5],"max_step_delta_px":2.5,"max_target_step_delta_px":200.0}}' ;;
*) echo '{"ok":true,"data":{}}' ;;
  esac
done"#,
    );
    let args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@4".to_owned(),
        "--assert-no-jump".to_owned(),
        "12".to_owned(),
    ];
    let err = run_host_app_probe(script.clone(), args).unwrap_err();
    assert!(err.contains("--assert-no-jump failed"), "unexpected: {err}");
    let _ = std::fs::remove_file(script);
}

fn write_during_snapshot_script(
    name: &str,
    before: &Path,
    during: &Path,
    after: &Path,
) -> PathBuf {
    let body = format!(
        r#"while read line; do
  case "$line" in
*'"op":"snapshot"'*)
  path=$(printf '%s' "$line" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
  case "$path" in
    *during*) cp '{during}' "$path" ;;
    *before.png*) cp '{before}' "$path" ;;
    *) cp '{after}' "$path" ;;
  esac
  echo '{{"ok":true,"data":{{}}}}'
  ;;
*'"op":"drag_canvas"'*)
  paths=$(printf '%s' "$line" | grep -o '"/[^"]*during-[^"]*"' | tr -d '"')
  for p in $paths; do cp '{during}' "$p"; done
  echo '{{"ok":true,"data":{{"steps":4,"max_step_delta_px":2.5,"max_target_step_delta_px":1.0}}}}'
  ;;
*) echo '{{"ok":true,"data":{{}}}}' ;;
  esac
done"#,
        before = before.display(),
        during = during.display(),
        after = after.display(),
    );
    write_probe_script(name, &body)
}

#[test]
fn region_diff_during_detects_transient_drag_visual() {
    let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, before_path, after_path) = write_test_snapshots();
    let during_path = dir.join("fixture-during.png");
    let mut during = image::RgbaImage::from_pixel(64, 64, image::Rgba([0, 0, 0, 255]));
    for y in 10..30 {
        for x in 10..30 {
            during.put_pixel(x, y, image::Rgba([255, 0, 0, 255]));
        }
    }
    ame_ui::testing::save_snapshot_png(&during, &during_path).unwrap();
    let script =
        write_during_snapshot_script("during_ok", &before_path, &during_path, &after_path);
    let args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@4".to_owned(),
        "--assert-region-diff-during".to_owned(),
        "10,10,20,20=0.9".to_owned(),
    ];
    run_host_app_probe(script.clone(), args).expect("during snapshot diff should pass");
    let _ = std::fs::remove_file(script);
    let script_flat =
        write_during_snapshot_script("during_flat", &before_path, &before_path, &after_path);
    let fail_args = vec![
        "--drag-canvas".to_owned(),
        "probe.canvas:10,0@4".to_owned(),
        "--assert-region-diff-during".to_owned(),
        "10,10,20,20=0.9".to_owned(),
    ];
    let err = run_host_app_probe(script_flat.clone(), fail_args).unwrap_err();
    assert!(
        err.contains("region diff during-gesture assertion failed"),
        "unexpected: {err}"
    );
    let _ = std::fs::remove_file(script_flat);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn undo_coalesced_and_label_assertions_use_probe_history_channel() {
    let log =
        std::env::temp_dir().join(format!("amec-host-probe-undo-{}.log", std::process::id()));
    let script = write_probe_script(
        "undo",
        r#"while read line; do
  case "$line" in
*'"op":"init"'*) echo '{"ok":true,"data":{"history":{"undo_len":0,"redo_len":0,"last_undo_label":null,"last_redo_label":null}}}' ;;
*'"op":"state"'*) echo '{"ok":true,"data":{"history":{"undo_len":1,"redo_len":0,"last_undo_label":"自動キーフレーム: 位置","last_redo_label":null}}}' ;;
*) echo '{"ok":true,"data":{}}' ;;
  esac
done"#,
    );
    run_host_app_probe(
        script.clone(),
        vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@4".to_owned(),
            "--assert-undo-coalesced".to_owned(),
            "1".to_owned(),
            "--assert-undo-label".to_owned(),
            "自動キーフレーム".to_owned(),
        ],
    )
    .expect("undo assertions should pass");
    let err = run_host_app_probe(
        script.clone(),
        vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@4".to_owned(),
            "--assert-undo-coalesced".to_owned(),
            "2".to_owned(),
        ],
    )
    .unwrap_err();
    assert!(err.contains("undo assertion failed"), "unexpected: {err}");
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_file(log);
    let no_history = write_probe_script(
        "undo_unsupported",
        "while read line; do echo '{\"ok\":true,\"data\":{}}'; done",
    );
    let err = run_host_app_probe(
        no_history.clone(),
        vec![
            "--drag-canvas".to_owned(),
            "probe.canvas:10,0@4".to_owned(),
            "--assert-undo-coalesced".to_owned(),
            "1".to_owned(),
        ],
    )
    .unwrap_err();
    assert!(err.contains("unsupported"), "unexpected: {err}");
    let _ = std::fs::remove_file(no_history);
}

#[test]
fn scenario_runs_over_app_bin_and_rejects_unsupported_steps() {
    let _guard = PROBE_TEMP_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (dir, before_path, _after_path) = write_test_snapshots();
    let script = write_probe_script(
        "scenario",
        &format!(
            r#"while read line; do
  case "$line" in
*'"op":"snapshot"'*)
  path=$(printf '%s' "$line" | sed -n 's/.*"path":"\([^"]*\)".*/\1/p')
  cp '{}' "$path"
  echo '{{"ok":true,"data":{{}}}}'
  ;;
*'"op":"drag"'*) echo '{{"ok":true,"data":{{"steps":4,"max_step_delta_px":2.5,"max_target_step_delta_px":1.0}}}}' ;;
*) echo '{{"ok":true,"data":{{}}}}' ;;
  esac
done"#,
            before_path.display()
        ),
    );
    let scenario_path = dir.join("tactile.json");
    let scenario = serde_json::json!([
        {"op": "canvas_pointer", "canvas_id": "probe.canvas", "phase": "move", "x": 10, "y": 10},
        {"op": "drag", "from": [10, 10], "to": [60, 10], "steps": 4, "modifiers": ["shift"], "assert_no_jump": 5},
        {"op": "assert_snap_stable", "frames": 3, "interval_ms": 0}
    ]);
    std::fs::write(&scenario_path, serde_json::to_string(&scenario).unwrap()).unwrap();
    run_host_app_probe(
        script.clone(),
        vec!["--scenario".to_owned(), scenario_path.display().to_string()],
    )
    .expect("scenario should run over app-bin probe");
    let unsupported_path = dir.join("unsupported.json");
    std::fs::write(
        &unsupported_path,
        serde_json::to_string(&serde_json::json!([{"op": "action", "name": "x"}])).unwrap(),
    )
    .unwrap();
    let err = run_host_app_probe(
        script.clone(),
        vec![
            "--scenario".to_owned(),
            unsupported_path.display().to_string(),
        ],
    )
    .unwrap_err();
    assert!(
        err.contains("unsupported step 'action' for --app-bin"),
        "unexpected: {err}"
    );
    let _ = std::fs::remove_file(script);
    let _ = std::fs::remove_dir_all(dir);
}
