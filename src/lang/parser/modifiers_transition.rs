//! REQ-560 parser slice: `transition: spring(...) / ease_out(...)ms`.
//! Kept separate so the main modifier table stays inside the 800-line budget.

use super::*;

pub(super) fn parse_transition(
    parser: &mut Parser,
    widget: Widget,
) -> Result<Widget, Diagnostic> {
    parser.expect_symbol('(')?;
    let kind = parser.take_ident("transition curve")?;
    parser.expect_symbol('(')?;
    let (easing, duration_ms) = match kind.as_str() {
        "spring" => {
            parser.expect_keyword("stiffness")?;
            parser.expect_symbol(':')?;
            let stiffness = parser.take_u32("spring stiffness")?;
            parser.expect_symbol(',')?;
            parser.expect_keyword("damping")?;
            parser.expect_symbol(':')?;
            let damping = parser.take_u32("spring damping")?;
            (
                Easing::SpringPhysics {
                    stiffness,
                    damping,
                    mass_milli: 1000,
                },
                240,
            )
        }
        "ease_out" => {
            let duration = parser.take_u32("ease_out duration in milliseconds")?;
            parser.expect_keyword("ms")?;
            (Easing::EaseOut, duration)
        }
        other => {
            return Err(parser.error_here(format!(
                "unknown transition curve `{other}`; expected spring or ease_out"
            )));
        }
    };
    parser.expect_symbol(')')?;
    parser.expect_symbol(')')?;
    if !(1..=10_000).contains(&duration_ms) {
        return Err(parser.error_here("transition duration must be 1–10000 ms"));
    }
    Ok(Widget::Frame {
        width: None,
        height: None,
        animation: Some(AnimationSpec::new(duration_ms, easing)),
        child: Box::new(widget),
    })
}
