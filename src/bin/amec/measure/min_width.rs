use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MinWidthSearchSpec {
    pub(crate) min: u32,
    pub(crate) max: u32,
    pub(crate) coarse_step: u32,
    pub(crate) refine_step: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct WidthSample {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: f32,
    pub(crate) passed: bool,
    pub(crate) overflows: usize,
    pub(crate) clipped_text_pixels: u64,
    pub(crate) failures: Vec<String>,
}

pub(crate) fn parse_min_width_spec(raw: &str) -> Result<MinWidthSearchSpec, String> {
    let parts: Vec<&str> = raw.split(':').map(str::trim).collect();
    if !(2..=4).contains(&parts.len()) {
        return Err("--find-min-width must be MIN:MAX[:COARSE_STEP[:REFINE_STEP]]".into());
    }
    let min = parts[0]
        .parse::<u32>()
        .map_err(|_| "invalid --find-min-width minimum")?;
    let max = parts[1]
        .parse::<u32>()
        .map_err(|_| "invalid --find-min-width maximum")?;
    if min == 0 || max > 32768 || min > max {
        return Err("--find-min-width must satisfy 1 <= MIN <= MAX <= 32768".into());
    }
    let default_coarse = ((max - min) / 10).clamp(16, 64).max(1);
    let coarse_step = if let Some(s) = parts.get(2) {
        let v = s
            .parse::<u32>()
            .map_err(|_| "invalid --find-min-width coarse step")?;
        if v == 0 {
            return Err("--find-min-width coarse step must be > 0".into());
        }
        v
    } else {
        default_coarse
    };
    let refine_step = if let Some(s) = parts.get(3) {
        let v = s
            .parse::<u32>()
            .map_err(|_| "invalid --find-min-width refine step")?;
        if v == 0 {
            return Err("--find-min-width refine step must be > 0".into());
        }
        v
    } else {
        1
    };
    Ok(MinWidthSearchSpec {
        min,
        max,
        coarse_step,
        refine_step,
    })
}

pub(crate) fn search_min_width<F>(
    spec: &MinWidthSearchSpec,
    mut evaluate: F,
) -> Result<(serde_json::Value, bool), String>
where
    F: FnMut(u32) -> Result<WidthSample, String>,
{
    let mut cache: BTreeMap<u32, WidthSample> = BTreeMap::new();
    let mut eval_cached = |w: u32| -> Result<WidthSample, String> {
        if let Some(existing) = cache.get(&w) {
            return Ok(existing.clone());
        }
        let sample = evaluate(w)?;
        cache.insert(w, sample.clone());
        Ok(sample)
    };

    // 1. Coarse scan across [min, max] so non-monotonic pass/fail islands are visible.
    let mut coarse_widths = Vec::new();
    let mut cur = spec.min;
    loop {
        coarse_widths.push(cur);
        if cur >= spec.max {
            break;
        }
        cur = cur.saturating_add(spec.coarse_step).min(spec.max);
    }

    let mut coarse_samples = Vec::with_capacity(coarse_widths.len());
    for w in coarse_widths {
        coarse_samples.push(eval_cached(w)?);
    }

    // 2. Refine every fail -> pass transition interval (handling non-monotonic layouts).
    let mut transition_intervals = Vec::new();
    for pair in coarse_samples.windows(2) {
        if !pair[0].passed && pair[1].passed {
            transition_intervals.push((pair[0].width, pair[1].width));
        }
    }

    for (fail_lo, pass_hi) in transition_intervals {
        let mut lo = fail_lo;
        let mut hi = pass_hi;
        while hi.saturating_sub(lo) > spec.refine_step {
            let mid = lo + (hi - lo) / 2;
            let aligned_mid = if spec.refine_step > 1 {
                let offset = (mid - lo) / spec.refine_step * spec.refine_step;
                (lo + offset).max(lo + spec.refine_step).min(hi - 1)
            } else {
                mid
            };
            if aligned_mid == lo || aligned_mid == hi {
                break;
            }
            if eval_cached(aligned_mid)?.passed {
                hi = aligned_mid;
            } else {
                lo = aligned_mid;
            }
        }
        // Probe the exact step below `hi` when refine_step == 1 to pin the adjacent fail width.
        if spec.refine_step == 1 && hi > spec.min {
            let _ = eval_cached(hi - 1)?;
        }
    }

    let all_samples: Vec<&WidthSample> = cache.values().collect();
    let min_passing = all_samples.iter().find(|s| s.passed).copied();
    let adjacent_failing = min_passing.and_then(|pass_sample| {
        all_samples
            .iter()
            .rev()
            .find(|s| s.width < pass_sample.width && !s.passed)
            .copied()
    });

    let mut transitions = Vec::new();
    for pair in all_samples.windows(2) {
        if pair[0].passed != pair[1].passed {
            transitions.push(serde_json::json!({
                "from_width": pair[0].width,
                "to_width": pair[1].width,
                "from_passed": pair[0].passed,
                "to_passed": pair[1].passed,
            }));
        }
    }

    let samples_json: Vec<serde_json::Value> = all_samples
        .iter()
        .map(|s| {
            serde_json::json!({
                "width": s.width,
                "height": s.height,
                "scale_factor": s.scale,
                "passed": s.passed,
                "overflows": s.overflows,
                "clipped_text_pixels": s.clipped_text_pixels,
                "failures": s.failures,
            })
        })
        .collect();

    let found = min_passing.is_some();
    let report = serde_json::json!({
        "command": "measure",
        "mode": "find_min_width",
        "range": [spec.min, spec.max],
        "coarse_step": spec.coarse_step,
        "refine_step": spec.refine_step,
        "found": found,
        "min_passing_width": min_passing.map(|s| s.width),
        "adjacent_failing_width": adjacent_failing.map(|s| s.width),
        "transitions": transitions,
        "sample_count": samples_json.len(),
        "samples": samples_json,
    });

    Ok((report, found))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_exact_1px_min_passing_and_adjacent_failing_width() {
        let spec = parse_min_width_spec("640:1600:64:1").unwrap();
        let (report, found) = search_min_width(&spec, |w| {
            let passed = w >= 823;
            Ok(WidthSample {
                width: w,
                height: 480,
                scale: 1.0,
                passed,
                overflows: usize::from(!passed),
                clipped_text_pixels: 0,
                failures: if passed {
                    Vec::new()
                } else {
                    vec!["overflows".into()]
                },
            })
        })
        .unwrap();
        assert!(found);
        assert_eq!(report["min_passing_width"], 823);
        assert_eq!(report["adjacent_failing_width"], 822);
    }

    #[test]
    fn search_handles_non_monotonic_layout_and_records_all_samples() {
        let spec = parse_min_width_spec("300:900:50:1").unwrap();
        // Passes in a narrow pocket 400..=450, fails 451..=699, passes >= 700.
        let (report, found) = search_min_width(&spec, |w| {
            let passed = (400..=450).contains(&w) || w >= 700;
            Ok(WidthSample {
                width: w,
                height: 480,
                scale: 1.0,
                passed,
                overflows: usize::from(!passed),
                clipped_text_pixels: 0,
                failures: Vec::new(),
            })
        })
        .unwrap();
        assert!(found);
        assert_eq!(report["min_passing_width"], 400);
        assert_eq!(report["adjacent_failing_width"], 399);
        assert!(report["transitions"].as_array().unwrap().len() >= 2);
        assert!(report["sample_count"].as_u64().unwrap() > 12);
    }

    #[test]
    fn cli_find_min_width_finds_threshold_on_real_ame_app() {
        let dir = std::env::temp_dir().join(format!("amec-min-width-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ame_path = dir.join("min_width.ame");
        let source = r#"
app MinWidthProbe {
  window { title: "Minimum width probe" size: 640, 480 min_size: 100, 100 }
  theme dark;
  view {
    VStack(spacing: 8) {
      HStack(spacing: 8) {
        Text("Primary editor pane")
        Text("Properties pane")
      }
      Button("Apply", action: apply)
    }
  }
  action apply;
}
"#;
        std::fs::write(&ame_path, source).unwrap();
        let rt = ame_ui::lang::compile("min_width.ame", source).unwrap();
        let ok = crate::measure::run(
            ame_path.display().to_string(),
            source.to_owned(),
            rt,
            1.0,
            vec![
                "--find-min-width".into(),
                "80:640:64:1".into(),
                "--max-overflows".into(),
                "0".into(),
                "--max-clipped-text-pixels".into(),
                "0".into(),
                "--output".into(),
                "quiet".into(),
            ],
        );
        assert!(ok.is_ok(), "expected min_width search to succeed: {ok:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
