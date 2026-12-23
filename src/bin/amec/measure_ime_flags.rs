//! REQ-547: parse the headless IME/focus assertion flags for `amec measure`.

use crate::measure::measure_helpers::MeasureInteraction;

/// Returns `Some(interaction)` for a recognised flag, `None` for all others.
pub(super) fn parse(flag: &str, value: &str) -> Result<Option<MeasureInteraction>, String> {
    match flag {
        "--app-message" => Ok(Some(MeasureInteraction::AppMessage(value.to_owned()))),
        "--assert-ime-in-canvas" => {
            if value.is_empty() {
                return Err("--assert-ime-in-canvas requires a canvas id or `*`".into());
            }
            Ok(Some(MeasureInteraction::AssertImeWithinCanvas(
                value.to_owned(),
            )))
        }
        "--assert-escape-delivery" => match value {
            "true" => Ok(Some(MeasureInteraction::AssertEscapeDelivery)),
            "false" => Ok(None),
            _ => Err("--assert-escape-delivery must be `true` or `false`".into()),
        },
        "--ime-preedit" => {
            let (field, text) = crate::target_selector::split_target_and_value(value).ok_or(
                "--ime-preedit must be written `FIELD_PLACEHOLDER=TEXT` or `SELECTOR=TEXT`",
            )?;
            if field.is_empty() {
                return Err("--ime-preedit field placeholder cannot be empty".into());
            }
            Ok(Some(MeasureInteraction::ImePreedit {
                field: field.to_owned(),
                text: text.to_owned(),
            }))
        }
        _ => Ok(None),
    }
}
