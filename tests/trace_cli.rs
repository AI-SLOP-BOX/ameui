//! REQ-512 discriminating pin: `amec trace` must emit a valid Chrome Trace /
//! Perfetto JSON array containing both `layout` and `paint` events.

use std::{path::PathBuf, process::Command};

const TRACE_SOURCE: &str = r#"app Req512Trace {
  window { title: "Req512" size: 640, 480 min_size: 320, 240 }
  view {
    VStack(spacing: 4) {
      Text("trace layout")
      Text("trace paint")
    }
  }
}
"#;

fn trace_workspace(test_name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory = std::env::temp_dir().join(format!(
        "amec-trace-{test_name}-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("app.ame"), TRACE_SOURCE).unwrap();
    directory
}

fn run_trace(directory: &PathBuf, extra: &[&str]) -> std::process::Output {
    let mut args = vec!["trace", "app.ame"];
    args.extend_from_slice(extra);
    Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(directory)
        .args(args)
        .output()
        .expect("amec trace runs")
}

fn assert_chrome_trace(text: &str, minimum_events: usize) {
    let value: serde_json::Value = serde_json::from_str(text).expect("emitted trace is valid JSON");
    let events = value
        .as_array()
        .expect("Chrome Trace payload is a top-level event array");
    assert!(
        events.len() >= minimum_events,
        "expected at least {minimum_events} events, got {}",
        events.len()
    );

    let names: Vec<&str> = events
        .iter()
        .filter_map(|event| event["name"].as_str())
        .collect();
    assert!(
        names.contains(&"layout"),
        "trace must contain a `layout` event; got {names:?}"
    );
    assert!(
        names.contains(&"paint"),
        "trace must contain a `paint` event; got {names:?}"
    );

    // Every event must be a well-formed Chrome Trace complete event.
    for event in events {
        assert_eq!(event["ph"].as_str(), Some("X"), "event: {event}");
        assert!(event["ts"].as_u64().is_some(), "missing ts: {event}");
        assert!(event["dur"].as_u64().is_some(), "missing dur: {event}");
        assert!(event["pid"].as_u64().is_some(), "missing pid: {event}");
        assert!(event["tid"].as_u64().is_some(), "missing tid: {event}");
        assert!(
            event["cat"].as_str().is_some(),
            "missing category: {event}"
        );
    }
}

#[test]
fn amec_trace_output_file_is_valid_chrome_trace_with_layout_and_paint() {
    let directory = trace_workspace("file");
    let trace_path = directory.join("trace.json");
    let output = run_trace(
        &directory,
        &["--output", trace_path.to_str().unwrap()],
    );
    assert!(
        output.status.success(),
        "amec trace must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = std::fs::read_to_string(&trace_path).expect("trace file was written");
    assert_chrome_trace(&text, 2);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn amec_trace_stdout_emits_multiple_frame_events() {
    let directory = trace_workspace("stdout");
    let output = run_trace(&directory, &["--frames", "2"]);
    assert!(
        output.status.success(),
        "amec trace --frames 2 must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("trace stdout is UTF-8");
    // compile + (layout, paint) * 2 frames.
    assert_chrome_trace(&text, 5);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let events = value.as_array().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event["name"].as_str() == Some("layout"))
            .count(),
        2
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event["name"].as_str() == Some("paint"))
            .count(),
        2
    );
    std::fs::remove_dir_all(directory).unwrap();
}
