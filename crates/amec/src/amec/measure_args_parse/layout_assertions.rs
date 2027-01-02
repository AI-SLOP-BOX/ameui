use super::super::*;
use super::ParsedArgs;

pub(super) fn try_parse_layout_assertion(
    flag: &str,
    value: &str,
    parsed: &mut ParsedArgs,
) -> Result<bool, String> {
    match flag {
        "--assert-centered" => parsed.centering_requests.push(CenteringRequest {
            label: value.to_owned(),
            axis: CenteringAxis::Both,
        }),
        "--assert-centered-x" => parsed.centering_requests.push(CenteringRequest {
            label: value.to_owned(),
            axis: CenteringAxis::Horizontal,
        }),
        "--assert-centered-y" => parsed.centering_requests.push(CenteringRequest {
            label: value.to_owned(),
            axis: CenteringAxis::Vertical,
        }),
        "--assert-bounds" => {
            let (label, bounds) = value
                .split_once('=')
                .ok_or("bounds assertion must be written `LABEL=X,Y,WIDTH,HEIGHT`")?;
            if label.is_empty() {
                return Err("bounds assertion label cannot be empty".into());
            }
            let raw = bounds
                .split(',')
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "bounds must contain four finite logical-pixel numbers")?;
            let [x, y, width, height] = raw.as_slice() else {
                return Err("bounds must be written `LABEL=X,Y,WIDTH,HEIGHT`".into());
            };
            if [*x, *y, *width, *height]
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 32768.0)
                || *width < 0.0
                || *height < 0.0
            {
                return Err(
                    "bounds must be finite, within +/-32768, with non-negative size".into(),
                );
            }
            parsed.bounds_requests.push(BoundsRequest {
                label: label.to_owned(),
                expected: [*x, *y, *width, *height],
            });
        }
        "--assert-region-diff" | "--assert-region-diff-during" => {
            let (rect_raw, ratio_raw) = value
                .split_once('=')
                .ok_or("region diff assertion must be written `X,Y,W,H=MIN_RATIO`")?;
            let rect_vals = rect_raw
                .split(',')
                .map(|v| v.trim().parse::<f32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "region diff rect must contain four finite logical-pixel numbers")?;
            let [x, y, width, height] = rect_vals.as_slice() else {
                return Err("region diff rect must be written `X,Y,W,H`".into());
            };
            if [*x, *y, *width, *height]
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 32768.0)
                || *width <= 0.0
                || *height <= 0.0
            {
                return Err(
                    "region diff rect must be finite, within +/-32768, with positive width and height"
                        .into(),
                );
            }
            let min_ratio = ratio_raw
                .trim()
                .parse::<f64>()
                .map_err(|_| "region diff min_ratio must be a number in 0.0..=1.0")?;
            if !min_ratio.is_finite() || !(0.0..=1.0).contains(&min_ratio) {
                return Err("region diff min_ratio must be between 0.0 and 1.0".into());
            }
            let request = RegionDiffRequest {
                rect: [*x, *y, *width, *height],
                min_ratio,
            };
            if flag == "--assert-region-diff-during" {
                parsed.region_diff_during_requests.push(request);
            } else {
                parsed.region_diff_requests.push(request);
            }
        }
        "--assert-region-color" => {
            let (rect_raw, spec_raw) = value.split_once('=').ok_or(
                "region color assertion must be written `X,Y,W,H=#RRGGBB[,TOLERANCE[,MIN_RATIO]]`",
            )?;
            let rect_vals = rect_raw
                .split(',')
                .map(|v| v.trim().parse::<f32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "region rect must contain four finite logical-pixel numbers")?;
            let [x, y, width, height] = rect_vals.as_slice() else {
                return Err("region rect must be written `X,Y,W,H`".into());
            };
            if [*x, *y, *width, *height]
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 32768.0)
                || *width <= 0.0
                || *height <= 0.0
            {
                return Err(
                    "region rect must be finite, within +/-32768, with positive width and height"
                        .into(),
                );
            }
            let spec_parts = spec_raw.split(',').map(str::trim).collect::<Vec<_>>();
            if spec_parts.is_empty() || spec_parts.len() > 3 {
                return Err("region color spec must be `#RRGGBB[,TOLERANCE[,MIN_RATIO]]`".into());
            }
            let hex = spec_parts[0];
            let hex_digits = hex.strip_prefix('#').unwrap_or(hex);
            if !hex_digits.is_ascii() {
                return Err(
                    "expected color must be #RRGGBB or #RRGGBBAA in --assert-region-color".into(),
                );
            }
            let expected_rgba = match hex_digits.len() {
                6 => {
                    let r = u8::from_str_radix(&hex_digits[0..2], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    let g = u8::from_str_radix(&hex_digits[2..4], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    let b = u8::from_str_radix(&hex_digits[4..6], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    [r, g, b, 255]
                }
                8 => {
                    let r = u8::from_str_radix(&hex_digits[0..2], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    let g = u8::from_str_radix(&hex_digits[2..4], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    let b = u8::from_str_radix(&hex_digits[4..6], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    let a = u8::from_str_radix(&hex_digits[6..8], 16)
                        .map_err(|_| "invalid hex color in --assert-region-color")?;
                    [r, g, b, a]
                }
                _ => {
                    return Err(
                        "expected color must be #RRGGBB or #RRGGBBAA in --assert-region-color"
                            .into(),
                    );
                }
            };
            let tolerance = if let Some(raw_tol) = spec_parts.get(1) {
                raw_tol
                    .parse::<u8>()
                    .map_err(|_| "region color tolerance must be an integer 0..=255")?
            } else {
                8
            };
            let min_ratio = if let Some(raw_ratio) = spec_parts.get(2) {
                let ratio = raw_ratio
                    .parse::<f64>()
                    .map_err(|_| "region color min_ratio must be a number in 0.0..=1.0")?;
                if !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
                    return Err("region color min_ratio must be between 0.0 and 1.0".into());
                }
                ratio
            } else {
                0.95
            };
            parsed.region_color_requests.push(RegionColorRequest {
                rect: [*x, *y, *width, *height],
                expected_rgba,
                expected_hex: format!("#{hex_digits}"),
                tolerance,
                min_ratio,
            });
        }
        "--assert-width-range" | "--assert-height-range" => {
            let (label, range) = value
                .split_once('=')
                .ok_or("size range must be written `LABEL=MIN,MAX`")?;
            if label.is_empty() {
                return Err("size range label cannot be empty".into());
            }
            let parsed_range = range
                .split(',')
                .map(str::parse::<f32>)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| "size range must contain two finite numbers")?;
            let [minimum, maximum] = parsed_range.as_slice() else {
                return Err("size range must be written `LABEL=MIN,MAX`".into());
            };
            if !minimum.is_finite()
                || !maximum.is_finite()
                || *minimum < 0.0
                || minimum > maximum
                || *maximum > 32768.0
            {
                return Err("size range must satisfy 0 <= MIN <= MAX <= 32768".into());
            }
            parsed.size_range_requests.push(SizeRangeRequest {
                label: label.to_owned(),
                axis: if flag == "--assert-width-range" {
                    CenteringAxis::Horizontal
                } else {
                    CenteringAxis::Vertical
                },
                minimum: *minimum,
                maximum: *maximum,
            });
        }
        "--assert-aligned-x" | "--assert-aligned-y" => {
            let (first_label, second_label) = value
                .split_once("::")
                .ok_or("alignment labels must be written `FIRST::SECOND`")?;
            if first_label.is_empty() || second_label.is_empty() {
                return Err("alignment labels cannot be empty".into());
            }
            parsed.alignment_requests.push(AlignmentRequest {
                first_label: first_label.to_owned(),
                second_label: second_label.to_owned(),
                axis: if flag == "--assert-aligned-x" {
                    CenteringAxis::Horizontal
                } else {
                    CenteringAxis::Vertical
                },
            });
        }
        "--assert-no-overlap" => {
            let (first_label, second_label) = value
                .split_once("::")
                .ok_or("overlap labels must be written `FIRST::SECOND`")?;
            if first_label.is_empty() || second_label.is_empty() {
                return Err("overlap labels cannot be empty".into());
            }
            parsed.overlap_requests.push(OverlapRequest {
                first_label: first_label.to_owned(),
                second_label: second_label.to_owned(),
            });
        }
        "--assert-gap-x" | "--assert-gap-y" => {
            let (labels, expected) = value
                .split_once('=')
                .ok_or("gap assertion must be written `FIRST::SECOND=PIXELS`")?;
            let (first_label, second_label) = labels
                .split_once("::")
                .ok_or("gap labels must be written `FIRST::SECOND=PIXELS`")?;
            if first_label.is_empty() || second_label.is_empty() {
                return Err("gap labels cannot be empty".into());
            }
            let expected: f32 = expected
                .parse()
                .map_err(|_| "expected gap must be a finite number of logical pixels")?;
            if !expected.is_finite() || expected.abs() > 16_384.0 {
                return Err(
                    "expected gap must be finite and within +/-16384 logical pixels".into(),
                );
            }
            parsed.gap_requests.push(GapRequest {
                first_label: first_label.to_owned(),
                second_label: second_label.to_owned(),
                axis: if flag == "--assert-gap-x" {
                    CenteringAxis::Horizontal
                } else {
                    CenteringAxis::Vertical
                },
                expected,
            });
        }
        "--assert-visual-aligned-x" | "--assert-visual-aligned-y" => {
            let (first_label, second_label) = value
                .split_once("::")
                .ok_or("visual alignment labels must be written `FIRST::SECOND`")?;
            if first_label.is_empty() || second_label.is_empty() {
                return Err("visual alignment labels cannot be empty".into());
            }
            parsed.visual_alignment_requests.push(AlignmentRequest {
                first_label: first_label.to_owned(),
                second_label: second_label.to_owned(),
                axis: if flag == "--assert-visual-aligned-x" {
                    CenteringAxis::Horizontal
                } else {
                    CenteringAxis::Vertical
                },
            });
        }
        "--assert-ink-centered" => parsed.ink_centered_labels.push(value.to_owned()),
        "--assert-visual-center" => parsed.visual_center_labels.push(value.to_owned()),
        "--assert-visual-center-in-layout" => {
            parsed.visual_center_layout_labels.push(value.to_owned())
        }
        "--assert-ink-centered-in-layout" => {
            parsed.ink_layout_centered_labels.push(value.to_owned())
        }
        "--track" => parsed.tracked_labels.push(value.to_owned()),
        "--assert-stationary" => parsed.stationary_labels.push(value.to_owned()),
        "--assert-motion" => parsed.motion_labels.push(value.to_owned()),
        "--assert-settled" => parsed.settled_labels.push(value.to_owned()),
        "--center-tolerance" => parsed.center_tolerance = parse_tol(value, "center")?,
        "--bounds-tolerance" => parsed.bounds_tolerance = parse_tol(value, "bounds")?,
        "--alignment-tolerance" => parsed.alignment_tolerance = parse_tol(value, "alignment")?,
        "--overlap-tolerance" => parsed.overlap_tolerance = parse_tol(value, "overlap")?,
        "--gap-tolerance" => parsed.gap_tolerance = parse_tol(value, "gap")?,
        "--ink-center-tolerance" => parsed.ink_center_tolerance = parse_tol(value, "ink center")?,
        "--visual-center-tolerance" => {
            parsed.visual_center_tolerance = parse_tol(value, "visual center")?
        }
        "--stationary-tolerance" => parsed.stationary_tolerance = parse_tol(value, "stationary")?,
        "--motion-tolerance" => parsed.motion_tolerance = parse_tol(value, "motion")?,
        "--settled-tolerance" => parsed.settled_tolerance = parse_tol(value, "settled")?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn parse_tol(value: &str, name: &str) -> Result<f32, String> {
    let v: f32 = value
        .parse()
        .map_err(|_| format!("{name} tolerance must be a finite non-negative number"))?;
    if !v.is_finite() || v < 0.0 {
        return Err(format!(
            "{name} tolerance must be a finite non-negative number"
        ));
    }
    Ok(v)
}
