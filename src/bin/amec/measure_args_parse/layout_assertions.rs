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
        "--center-tolerance" => {
            parsed.center_tolerance = value
                .parse()
                .map_err(|_| "center tolerance must be a finite non-negative number")?
        }
        "--bounds-tolerance" => {
            parsed.bounds_tolerance = value
                .parse()
                .map_err(|_| "bounds tolerance must be a finite non-negative number")?;
            if !parsed.bounds_tolerance.is_finite() || parsed.bounds_tolerance < 0.0 {
                return Err("bounds tolerance must be a finite non-negative number".into());
            }
        }
        "--alignment-tolerance" => parsed.alignment_tolerance = parse_tol(value, "alignment")?,
        "--overlap-tolerance" => parsed.overlap_tolerance = parse_tol(value, "overlap")?,
        "--gap-tolerance" => parsed.gap_tolerance = parse_tol(value, "gap")?,
        "--ink-center-tolerance" => parsed.ink_center_tolerance = parse_tol(value, "ink center")?,
        "--visual-center-tolerance" => {
            parsed.visual_center_tolerance = parse_tol(value, "visual center")?
        }
        "--stationary-tolerance" => {
            parsed.stationary_tolerance = parse_tol(value, "stationary")?
        }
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
