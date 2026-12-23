//! REQ-559 — `amec record`: deterministic headless PNG frame sequences.
//!
//! Reuses the same `UiTestHarness` + Vello offscreen path as `amec measure`
//! frames, with a pure timed input scenario driving the app between captures.

use std::{path::Path, time::Duration};

use ame_ui::{
    app::Viewport,
    event::KeyModifiers,
    record_scenario::{RecordScenario, RecordStep},
    testing::{UiTestHarness, save_snapshot_png},
};

pub(crate) fn usage() -> &'static str {
    "amec record <app.ame> --out-dir <dir> [--scenario <script.json>] \
     [--fps <n>] [--frames <n>] [--width <n>] [--height <n>]"
}

#[derive(Debug, PartialEq, Eq)]
struct RecordArgs {
    out_dir: String,
    scenario_path: Option<String>,
    fps: u32,
    frames: Option<usize>,
    width: u32,
    height: u32,
    transparent: bool,
}

fn parse_record_args(arguments: &[String]) -> Result<Option<RecordArgs>, String> {
    let mut out_dir: Option<String> = None;
    let mut scenario_path: Option<String> = None;
    let mut fps = 60u32;
    let mut frames: Option<usize> = None;
    let mut width = 1280u32;
    let mut height = 720u32;
    let mut transparent = false;
    let mut index = 0;
    while index < arguments.len() {
        let flag = arguments[index].as_str();
        let value = || -> Result<&str, String> {
            arguments
                .get(index + 1)
                .map(String::as_str)
                .ok_or_else(|| format!("{flag} needs a value"))
        };
        match flag {
            "--help" | "-h" => return Ok(None),
            "--out-dir" => out_dir = Some(value()?.to_owned()),
            "--scenario" => scenario_path = Some(value()?.to_owned()),
            "--fps" => fps = value()?.parse().map_err(|_| "--fps must be a number")?,
            "--frames" => frames = Some(value()?.parse().map_err(|_| "--frames must be a number")?),
            "--transparent" => {
                transparent = true;
                index += 1;
                continue;
            }
            "--width" => width = value()?.parse().map_err(|_| "--width must be a number")?,
            "--height" => height = value()?.parse().map_err(|_| "--height must be a number")?,
            other => return Err(format!("unknown record option `{other}`\n{}", usage())),
        }
        index += 2;
    }
    if fps == 0 || fps > 240 {
        return Err("--fps must be between 1 and 240".to_owned());
    }
    if width == 0 || height == 0 {
        return Err("--width and --height must be greater than zero".to_owned());
    }
    let out_dir = out_dir.ok_or_else(|| format!("--out-dir is required\n{}", usage()))?;
    Ok(Some(RecordArgs {
        out_dir,
        scenario_path,
        fps,
        frames,
        width,
        height,
        transparent,
    }))
}

pub(crate) fn run(path: &str, arguments: &[String]) -> Result<(), String> {
    let Some(args) = parse_record_args(arguments)? else {
        println!("{}", usage());
        return Ok(());
    };
    let RecordArgs {
        out_dir,
        scenario_path,
        fps,
        frames,
        width,
        height,
        transparent,
    } = args;
    let scenario = match scenario_path {
        Some(path) => {
            let text =
                std::fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path))?;
            RecordScenario::parse(&text)?
        }
        None => RecordScenario { steps: Vec::new() },
    };
    let last_ms = scenario.steps.last().map_or(0, RecordStep::at_ms);
    let frame_count = frames.unwrap_or_else(|| {
        (last_ms * u64::from(fps) / 1000)
            .saturating_add(1)
            .min(10_000) as usize
    });
    if frame_count == 0 || frame_count > 10_000 {
        return Err("--frames must be between 1 and 10000".to_owned());
    }
    let runtime = crate::compile_headless(path)?;
    let mut harness = UiTestHarness::new(runtime, Viewport { width, height })
        .map_err(|error| error.to_string())?;
    harness.set_transparent_background(transparent);
    std::fs::create_dir_all(&out_dir).map_err(|error| format!("{out_dir}: {error}"))?;
    let step_duration = Duration::from_micros(1_000_000 / u64::from(fps));
    let mut next_step = 0usize;
    let mut files = Vec::with_capacity(frame_count);
    for frame in 0..frame_count {
        let elapsed_ms = (u64::try_from(frame).unwrap_or(0) * 1000) / u64::from(fps);
        while next_step < scenario.steps.len() && scenario.steps[next_step].at_ms() <= elapsed_ms {
            apply_step(
                &mut harness,
                &scenario.steps[next_step],
                Viewport { width, height },
            )?;
            next_step += 1;
        }
        if frame > 0 {
            harness
                .advance_animation_time(step_duration)
                .map_err(|error| error.to_string())?;
        }
        harness.refresh().map_err(|error| error.to_string())?;
        let image = harness
            .capture_snapshot()
            .map_err(|error| error.to_string())?;
        let file = Path::new(&out_dir).join(format!("frame_{frame:05}.png"));
        save_snapshot_png(&image, &file)?;
        files.push(file.display().to_string());
    }
    println!(
        "{}",
        serde_json::json!({
            "count": frame_count,
            "fps": fps,
            "viewport": [width, height],
            "scenario_steps": scenario.steps.len(),
            "transparent": transparent,
            "out_dir": out_dir,
            "pattern": "frame_%05d.png",
            "files": files,
        })
    );
    Ok(())
}

fn apply_step(
    harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>,
    step: &RecordStep,
    viewport: Viewport,
) -> Result<(), String> {
    let width_half = f64::from(viewport.width) * 0.5;
    let height_half = f64::from(viewport.height) * 0.5;
    match *step {
        RecordStep::Move { x, y, .. } | RecordStep::Click { x, y, .. } => {
            harness.click_at(x, y).map_err(|error| error.to_string())?;
        }
        RecordStep::Key { ref key, .. } => {
            harness
                .press_key(key, KeyModifiers::default())
                .map_err(|error| error.to_string())?;
        }
        RecordStep::Scroll { delta_y, .. } => {
            harness
                .scroll_at(width_half, height_half, 0.0, delta_y, true)
                .map_err(|error| error.to_string())?;
        }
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
    fn parse_record_args_uses_defaults_and_accepts_all_flags() {
        let defaults = parse_record_args(&s(&["--out-dir", "out"]))
            .expect("defaults should parse")
            .expect("should not be help");
        assert_eq!(
            defaults,
            RecordArgs {
                out_dir: "out".to_owned(),
                scenario_path: None,
                fps: 60,
                frames: None,
                width: 1280,
                height: 720,
                transparent: false,
            }
        );

        let full = parse_record_args(&s(&[
            "--out-dir",
            "frames",
            "--scenario",
            "flow.json",
            "--fps",
            "30",
            "--frames",
            "120",
            "--width",
            "800",
            "--height",
            "600",
            "--transparent",
        ]))
        .expect("all flags should parse")
        .expect("should not be help");
        assert_eq!(full.scenario_path.as_deref(), Some("flow.json"));
        assert_eq!(full.fps, 30);
        assert_eq!(full.frames, Some(120));
        assert_eq!(full.width, 800);
        assert_eq!(full.height, 600);
        assert!(full.transparent);
    }

    #[test]
    fn parse_record_args_handles_help_and_rejects_invalid_inputs() {
        assert_eq!(parse_record_args(&s(&["--help"])), Ok(None));
        assert_eq!(parse_record_args(&s(&["-h"])), Ok(None));
        assert!(parse_record_args(&[]).is_err());
        assert!(parse_record_args(&s(&["--out-dir"])).is_err());
        assert!(parse_record_args(&s(&["--out-dir", "out", "--fps", "0"])).is_err());
        assert!(parse_record_args(&s(&["--out-dir", "out", "--fps", "241"])).is_err());
        assert!(parse_record_args(&s(&["--out-dir", "out", "--width", "0"])).is_err());
        assert!(parse_record_args(&s(&["--out-dir", "out", "--height", "0"])).is_err());
        assert!(parse_record_args(&s(&["--out-dir", "out", "--unknown"])).is_err());
    }
}
