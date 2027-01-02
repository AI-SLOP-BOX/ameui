use super::*;

pub(crate) fn is_boolean_flag(flag: &str) -> bool {
    matches!(
        flag,
        "--assert-no-missing-glyphs"
            | "--dump-a11y"
            | "--assert-a11y-complete"
            | "--assert-scroll-isolated"
            | "--assert-no-jitter"
            | "--gpu"
            | "--assert-touch-targets"
            | "--assert-pixel-snapped"
            | "--bench-interaction"
            | "--sweep-focus"
            | "--probe-ime"
            | "--probe-render-parity"
            | "--probe-production"
            | "--probe-motion"
            | "--probe-microinteractions"
            | "--assert-media-ink"
            | "--assert-no-scroll-dead-space"
            | "--assert-selection-contrast"
            | "--assert-no-ellipsis"
            | "--assert-no-unexpected-multiline"
            | "--audit-modal-occlusion"
    )
}

pub(crate) fn parse_flag(
    flag: &str,
    value: &str,
    opts: &mut QualityAuditOptions,
) -> Result<bool, String> {
    match flag {
        "--assert-no-missing-glyphs" => {
            opts.max_missing_glyphs = Some(0);
            Ok(true)
        }
        "--max-missing-glyphs" => {
            opts.max_missing_glyphs = Some(
                value
                    .parse()
                    .map_err(|_| "maximum missing glyphs must be a non-negative integer")?,
            );
            Ok(true)
        }
        "--max-low-contrast-texts" => {
            opts.max_low_contrast_texts = Some(
                value
                    .parse()
                    .map_err(|_| "maximum low contrast texts must be a non-negative integer")?,
            );
            Ok(true)
        }
        "--min-touch-target" => {
            let dp: f32 = value
                .parse()
                .map_err(|_| "min touch target must be a positive number")?;
            if !dp.is_finite() || dp <= 0.0 {
                return Err("min touch target must be > 0".into());
            }
            opts.touch_target_min_dp = dp;
            Ok(true)
        }
        "--min-contrast-ratio" => {
            let ratio: f64 = value
                .parse()
                .map_err(|_| "minimum contrast ratio must be a positive number")?;
            if !ratio.is_finite() || ratio < 1.0 {
                return Err("minimum contrast ratio must be >= 1.0".into());
            }
            opts.min_contrast_ratio = ratio;
            Ok(true)
        }
        "--dump-a11y" => {
            opts.dump_a11y = true;
            Ok(true)
        }
        "--assert-a11y-complete" => {
            opts.assert_a11y_complete = true;
            Ok(true)
        }
        "--sweep-scroll" => {
            opts.sweep_scroll = true;
            if !value.is_empty() && value != "true" {
                for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                    opts.sweep_scroll_selectors.push(part.to_owned());
                }
            }
            Ok(true)
        }
        "--assert-scroll-isolated" => {
            opts.assert_scroll_isolated = true;
            Ok(true)
        }
        "--assert-no-jitter" => {
            opts.assert_no_jitter = true;
            Ok(true)
        }
        "--assert-touch-targets" => {
            opts.assert_touch_targets = true;
            Ok(true)
        }
        "--gpu" => {
            opts.gpu_probe = true;
            Ok(true)
        }
        "--assert-pixel-snapped" => {
            opts.assert_pixel_snapped = true;
            Ok(true)
        }
        "--bench-interaction" => {
            opts.bench_interaction = true;
            Ok(true)
        }
        "--sweep-focus" => {
            opts.sweep_focus = true;
            Ok(true)
        }
        "--probe-ime" => {
            opts.probe_ime = true;
            Ok(true)
        }
        "--ime-field" => {
            if value.trim().is_empty() {
                return Err("--ime-field requires a non-empty label or placeholder".into());
            }
            opts.ime_field = Some(value.to_owned());
            Ok(true)
        }
        "--probe-render-parity" => {
            opts.probe_render_parity = true;
            Ok(true)
        }
        "--probe-production" => {
            opts.probe_production = true;
            opts.max_missing_glyphs.get_or_insert(0);
            opts.assert_no_jitter = true;
            opts.assert_a11y_complete = true;
            opts.probe_render_parity = true;
            Ok(true)
        }
        "--bench-frames" => {
            let count: usize = value
                .parse()
                .map_err(|_| "bench frames must be a positive integer (1..=1000)")?;
            if count == 0 || count > 1000 {
                return Err("bench frames must be between 1 and 1000".into());
            }
            opts.bench_frames = Some(count);
            Ok(true)
        }
        "--max-p95-ms" => {
            let ms: f64 = value
                .parse()
                .map_err(|_| "max p95 ms must be a positive finite number")?;
            if !ms.is_finite() || ms <= 0.0 {
                return Err("max p95 ms must be a positive finite number".into());
            }
            opts.max_p95_ms = Some(ms);
            Ok(true)
        }
        "--max-gpu-p95-ms" => {
            let ms: f64 = value
                .parse()
                .map_err(|_| "max gpu p95 ms must be a positive finite number")?;
            if !ms.is_finite() || ms <= 0.0 {
                return Err("max gpu p95 ms must be a positive finite number".into());
            }
            opts.max_gpu_p95_ms = Some(ms);
            Ok(true)
        }
        "--probe-motion" => {
            opts.probe_motion = true;
            Ok(true)
        }
        "--probe-motion-frames" => {
            let count: usize = value
                .parse()
                .map_err(|_| "probe motion frames must be a positive integer (2..=120)")?;
            if !(2..=120).contains(&count) {
                return Err("probe motion frames must be between 2 and 120".into());
            }
            opts.probe_motion = true;
            opts.probe_motion_frames = Some(count);
            Ok(true)
        }
        "--probe-motion-out-dir" => {
            if value.trim().is_empty() {
                return Err("probe motion out dir must not be empty".into());
            }
            opts.probe_motion = true;
            opts.probe_motion_out_dir = Some(std::path::PathBuf::from(value));
            Ok(true)
        }
        "--probe-microinteractions" => {
            opts.probe_microinteractions = true;
            Ok(true)
        }
        "--assert-media-ink" => {
            opts.assert_media_ink = true;
            Ok(true)
        }
        "--assert-no-scroll-dead-space" => {
            opts.assert_no_scroll_dead_space = true;
            Ok(true)
        }
        "--assert-selection-contrast" => {
            opts.assert_selection_contrast = true;
            Ok(true)
        }
        "--assert-no-ellipsis" => {
            opts.assert_no_ellipsis = true;
            Ok(true)
        }
        "--assert-no-unexpected-multiline" => {
            opts.max_unexpected_multiline = Some(0);
            Ok(true)
        }
        "--max-unexpected-multiline" => {
            opts.max_unexpected_multiline = Some(value.parse().map_err(
                |_| "maximum unexpected multiline labels must be a non-negative integer",
            )?);
            Ok(true)
        }
        "--audit-modal-occlusion" => {
            opts.audit_modal_occlusion = true;
            Ok(true)
        }
        "--annotate" => {
            if value.trim().is_empty() {
                return Err("--annotate requires a non-empty PNG output path".into());
            }
            opts.annotate_path = Some(std::path::PathBuf::from(value));
            Ok(true)
        }
        "--snapshot-state" => {
            opts.snapshot_state = Some(snapshot_state::parse(value)?);
            Ok(true)
        }
        _ => Ok(false),
    }
}
