//! REQ-512: frame profiler / Chrome Trace (Perfetto) JSON emitter.
//!
//! `amec trace FILE.ame` drives the very same headless harness that
//! `amec measure` uses, so no GPU surface or native window is required.
//! The two phases are timed around existing harness calls:
//!
//! * `layout` — `UiTestHarness::refresh()`, which rebuilds and lays out the
//!   view tree (the `rebuild()` path in `testing/part04.rs`).
//! * `paint` — `UiTestHarness::measurement_report()`, which records the
//!   paint scene through `draw_current()` and collects painted-node geometry.
//!
//! Each phase becomes a Chrome Trace "complete" (`ph: "X"`) event with
//! microsecond `ts`/`dur` fields and stable `pid`/`tid` identifiers.

use std::path::PathBuf;

use ame_ui::{app::Viewport, testing::UiTestHarness};

const MAX_TRACE_DIMENSION: u32 = 32_768;

/// One Chrome Trace Event (the `X` / "complete" flavour).
#[derive(serde::Serialize)]
struct TraceEvent {
    name: &'static str,
    cat: &'static str,
    ph: &'static str,
    /// Microseconds from the start of the trace.
    ts: u64,
    /// Duration in microseconds (clamped to at least 1 so Perfetto shows it).
    dur: u64,
    pid: u32,
    tid: u32,
}

impl TraceEvent {
    fn complete(name: &'static str, started: std::time::Instant, base: std::time::Instant) -> Self {
        Self {
            name,
            cat: "ameui.frame",
            ph: "X",
            ts: started.duration_since(base).as_micros() as u64,
            dur: started.elapsed().as_micros().max(1) as u64,
            pid: 1,
            tid: 1,
        }
    }
}

#[derive(Debug)]
struct TraceArgs {
    output: Option<PathBuf>,
    frames: usize,
    viewport: Viewport,
}

pub(super) fn usage() -> String {
    "usage: amec trace FILE.ame [--output PATH] [--frames N] [--width PX --height PX]\n\nProfiles one or more headless frame rebuilds and writes a Chrome Trace /\nPerfetto JSON event array to stdout (or to --output PATH). Events are named\n`compile`, `warmup`, `layout` and `paint`; each is a complete (ph=\"X\") event with\nmicrosecond `ts`/`dur` and pid/tid fields.\n\n  --output PATH   write the trace JSON to PATH instead of stdout\n  --frames N      number of layout+paint frame pairs to record (default 1)\n  --width PX      logical viewport width (default 1280)\n  --height PX     logical viewport height (default 800)"
        .to_owned()
}

fn parse_args(arguments: Vec<String>) -> Result<TraceArgs, String> {
    let mut output = None;
    let mut frames = 1usize;
    let mut width = 1280u32;
    let mut height = 800u32;
    let mut iter = arguments.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--help" | "-h" => return Err(format!("__HELP__\n{}", usage())),
            "--output" | "-o" => {
                let value = crate::require_option_value(iter.next(), "--output", "a file path")?;
                output = Some(PathBuf::from(value));
            }
            "--frames" => {
                let value =
                    crate::require_option_value(iter.next(), "--frames", "a positive integer")?;
                frames = value
                    .parse::<usize>()
                    .map_err(|error| format!("--frames `{value}`: {error}"))?;
                if frames == 0 {
                    return Err("--frames must be at least 1".to_owned());
                }
                // A typo (extra zero) would otherwise stream a huge event
                // array and look like a hang. Keep interactive runs bounded.
                if frames > 1000 {
                    return Err("--frames must be at most 1000".to_owned());
                }
            }
            "--width" => {
                let value = crate::require_option_value(iter.next(), "--width", "a pixel value")?;
                width = value
                    .parse::<u32>()
                    .map_err(|error| format!("--width `{value}`: {error}"))?;
            }
            "--height" => {
                let value = crate::require_option_value(iter.next(), "--height", "a pixel value")?;
                height = value
                    .parse::<u32>()
                    .map_err(|error| format!("--height `{value}`: {error}"))?;
            }
            other => return Err(format!("unexpected trace argument `{other}`")),
        }
    }
    if width == 0 || height == 0 {
        return Err("viewport dimensions must be positive".to_owned());
    }
    if width > MAX_TRACE_DIMENSION || height > MAX_TRACE_DIMENSION {
        return Err(format!(
            "viewport dimensions must be at most {MAX_TRACE_DIMENSION}"
        ));
    }
    Ok(TraceArgs {
        output,
        frames,
        viewport: Viewport { width, height },
    })
}

pub(super) fn run(path: String, arguments: Vec<String>) -> Result<(), String> {
    let args = match parse_args(arguments) {
        Ok(args) => args,
        Err(error) if error.starts_with("__HELP__\n") => {
            println!("{}", error.trim_start_matches("__HELP__\n"));
            return Ok(());
        }
        Err(error) => return Err(error),
    };

    let base = std::time::Instant::now();
    let runtime = crate::compile_headless(&path)?;
    let compile_event = TraceEvent::complete("compile", base, base);
    let mut events = vec![compile_event];

    let warmup_started = std::time::Instant::now();
    let mut harness =
        UiTestHarness::new(runtime, args.viewport).map_err(|error| error.to_string())?;
    // Warm up font shaping / view construction once so the recorded phases
    // reflect steady-state frame work rather than first-use setup.
    harness.refresh().map_err(|error| error.to_string())?;
    events.push(TraceEvent::complete("warmup", warmup_started, base));

    for _ in 0..args.frames {
        let layout_started = std::time::Instant::now();
        harness.refresh().map_err(|error| error.to_string())?;
        events.push(TraceEvent::complete("layout", layout_started, base));

        let paint_started = std::time::Instant::now();
        harness
            .measurement_report()
            .map_err(|error| error.to_string())?;
        events.push(TraceEvent::complete("paint", paint_started, base));
    }

    let json = serde_json::to_string_pretty(&events).map_err(|error| error.to_string())?;
    match args.output {
        Some(path) => {
            ame_ui::atomic_file::atomic_write(&path, format!("{json}\n").as_bytes())
                .map_err(|error| format!("{}: {error}", path.display()))?;
            eprintln!("wrote Chrome Trace to {}", path.display());
        }
        None => println!("{json}"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn parse_args_rejects_flag_value_swallowing() {
        let err = parse_args(s(&["--output", "--frames"])).unwrap_err();
        assert!(err.contains("--output requires"), "{err}");
        let err = parse_args(s(&["-o", "--height"])).unwrap_err();
        assert!(err.contains("--output requires"), "{err}");
        let err = parse_args(s(&["--width", "--height"])).unwrap_err();
        assert!(err.contains("--width requires"), "{err}");
    }

    #[test]
    fn parse_args_uses_defaults() {
        let args = parse_args(Vec::new()).expect("defaults should parse");
        assert!(args.output.is_none());
        assert_eq!(args.frames, 1);
        assert_eq!(args.viewport.width, 1280);
        assert_eq!(args.viewport.height, 800);
    }

    #[test]
    fn parse_args_accepts_output_frames_and_viewport() {
        let args = parse_args(s(&[
            "-o",
            "trace.json",
            "--frames",
            "5",
            "--width",
            "1920",
            "--height",
            "1080",
        ]))
        .expect("valid flags should parse");
        assert_eq!(args.output, Some(PathBuf::from("trace.json")));
        assert_eq!(args.frames, 5);
        assert_eq!(args.viewport.width, 1920);
        assert_eq!(args.viewport.height, 1080);

        let args_long = parse_args(s(&["--output", "out.json"])).expect("long output flag");
        assert_eq!(args_long.output, Some(PathBuf::from("out.json")));
    }

    #[test]
    fn parse_args_rejects_invalid_and_missing_values() {
        assert!(parse_args(s(&["--output"])).is_err());
        assert!(parse_args(s(&["--frames"])).is_err());
        assert!(parse_args(s(&["--frames", "0"])).is_err());
        assert!(parse_args(s(&["--frames", "1001"])).is_err());
        assert!(parse_args(s(&["--frames", "abc"])).is_err());
        assert!(parse_args(s(&["--width"])).is_err());
        assert!(parse_args(s(&["--width", "0"])).is_err());
        assert!(parse_args(s(&["--width", "32769"])).is_err());
        assert!(parse_args(s(&["--height"])).is_err());
        assert!(parse_args(s(&["--height", "0"])).is_err());
        assert!(parse_args(s(&["--height", "32769"])).is_err());
        assert!(parse_args(s(&["--unknown"])).is_err());
    }

    #[test]
    fn parse_args_returns_help_sentinel() {
        let err = parse_args(s(&["--help"]))
            .err()
            .expect("help should return Err");
        assert!(err.starts_with("__HELP__\n"));
        let err_short = parse_args(s(&["-h"]))
            .err()
            .expect("short help should return Err");
        assert!(err_short.starts_with("__HELP__\n"));
    }

    #[test]
    fn trace_event_complete_populates_perfetto_fields() {
        let base = std::time::Instant::now();
        let started = base + std::time::Duration::from_micros(250);
        let event = TraceEvent::complete("layout", started, base);
        assert_eq!(event.name, "layout");
        assert_eq!(event.cat, "ameui.frame");
        assert_eq!(event.ph, "X");
        assert_eq!(event.ts, 250);
        assert!(event.dur >= 1);
        assert_eq!(event.pid, 1);
        assert_eq!(event.tid, 1);
    }
}
