use super::super::*;

/// Returns true when `css` uses CSS's `#RRGGBB <pos>%` stop order instead of
/// the DSL's canonical `<pos>% #RRGGBB` order.
fn is_ambiguous_gradient_css(css: &str) -> bool {
    // A string the canonical parser accepts needs no diagnosis.
    if crate::view::parse_gradient_css(css).is_some() {
        return false;
    }
    let Some(inner) = css
        .trim()
        .strip_prefix("linear-gradient(")
        .and_then(|text| text.strip_suffix(')'))
    else {
        return false;
    };
    let Some((angle, stops_text)) = inner.split_once(',') else {
        return false;
    };
    if !angle.trim().ends_with("deg") {
        return false;
    }
    stops_text.split(',').any(|stop| {
        let mut fields = stop.trim().split_whitespace();
        let (Some(color), Some(position), None) = (fields.next(), fields.next(), fields.next())
        else {
            return false;
        };
        let color_is_hex = color.starts_with('#')
            && (color.len() == 7 || color.len() == 9)
            && color.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit());
        let position_is_percent = position
            .strip_suffix('%')
            .is_some_and(|value| value.trim().parse::<f32>().is_ok());
        color_is_hex && position_is_percent
    })
}

/// REQ-471: a static `state`/`bind` initializer handed to a `GradientPicker`
/// must be diagnosed at check time when it uses the ambiguous CSS-like
/// `#RRGGBB <pos>%` stop order, instead of failing later during headless
/// layout. Canonical `linear-gradient(<angle>deg, <pos>% #RRGGBB, ...)` values
/// (and non-gradient strings) are left untouched.
pub(crate) fn validate_gradient_picker_literals(
    widget: &Widget,
    states: &HashMap<String, Value>,
) -> Result<(), String> {
    if let Widget::GradientPicker { binding, .. } = widget
        && let Some(Value::String(css)) = states.get(binding)
        && is_ambiguous_gradient_css(css)
    {
        return Err(format!(
            "GradientPicker binding `{binding}` uses ambiguous CSS-style stop order in `{css}`; expected `linear-gradient(<angle>deg, <pos>% #RRGGBB, ...)`, e.g. `linear-gradient(90deg, 0% #ff0000, 100% #0000ff)`"
        ));
    }
    for child in crate::lang::parser::validation_children(widget) {
        validate_gradient_picker_literals(child, states)?;
    }
    Ok(())
}

/// REQ-491: recognize the tempting but wrong semicolon-separated shorthand
/// `x,y;x,y;...` for curve points. The canonical binding is a JSON array of
/// pairs; semicolon pairs parse as neither JSON nor a number and would
/// otherwise only be rejected when the view tree is first lowered.
fn is_semicolon_curve_literal(text: &str) -> bool {
    let mut segments = text.trim().split(';');
    let Some(first) = segments.next() else {
        return false;
    };
    let mut count = 0usize;
    let mut all_pairs = true;
    for segment in std::iter::once(first).chain(segments) {
        count += 1;
        let Some((x, y)) = segment.trim().split_once(',') else {
            all_pairs = false;
            break;
        };
        if x.trim().parse::<f64>().is_err() || y.trim().parse::<f64>().is_err() {
            all_pairs = false;
            break;
        }
    }
    count >= 2 && all_pairs
}

/// REQ-491: a static `state`/`bind` initializer handed to a `CurveEditor` must
/// be diagnosed at check time when it uses the semicolon-separated
/// `x,y;x,y;...` shorthand, instead of failing later when the view tree is
/// lowered. Canonical `[[x, y], ...]` JSON (and non-curve strings) are left
/// untouched.
pub(crate) fn validate_curve_editor_literals(
    widget: &Widget,
    states: &HashMap<String, Value>,
) -> Result<(), String> {
    if let Widget::CurveEditor { binding, .. } = widget
        && let Some(Value::String(points)) = states.get(binding)
        && crate::view::parse_curve_json(points).is_none()
        && is_semicolon_curve_literal(points)
    {
        return Err(format!(
            "CurveEditor binding `{binding}` uses semicolon-separated `x,y;x,y;...` points in `{points}`; expected canonical [[x, y], ...] JSON, e.g. [[0,0],[0.3,0.9],[0.7,0.1],[1,1]]"
        ));
    }
    for child in crate::lang::parser::validation_children(widget) {
        validate_curve_editor_literals(child, states)?;
    }
    Ok(())
}
