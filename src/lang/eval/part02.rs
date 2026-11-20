pub use super::*;

pub fn render_template_depth(
    template: &str,
    states: &dyn StateLookup,
    depth: usize,
) -> Result<String, ExpressionError> {
    const MAX_TRANSLATION_EXPANSION_DEPTH: usize = 16;
    let mut output = String::new();
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        append_bounded_template(&mut output, &remainder[..start], MAX_RUNTIME_STRING_BYTES)?;
        remainder = &remainder[start + 1..];
        let end = remainder.find('}').ok_or_else(|| {
            ExpressionError::new(
                ExpressionErrorKind::Template,
                "template has an unclosed `{`",
            )
        })?;
        let placeholder = remainder[..end].trim();
        let (name, format) = split_template_placeholder(placeholder);
        let (name, plural_argument) = split_plural_argument(name)?;
        if let Some(key) = name.strip_prefix("t.") {
            if format.is_some() {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::Template,
                    "format specifiers apply to state values, not translation keys",
                ));
            }
            let value = if let Some(argument) = plural_argument {
                let count = states
                    .get(argument)
                    .ok_or_else(|| {
                        ExpressionError::new(
                            ExpressionErrorKind::UnknownName,
                            format!("unknown state `{argument}` in plural placeholder"),
                        )
                    })
                    .and_then(|value| match value {
                        Value::Int(value) => Ok(*value as f64),
                        Value::Float(value) => Ok(*value),
                        Value::Optional(Some(inner)) => match inner.as_ref() {
                            Value::Int(value) => Ok(*value as f64),
                            Value::Float(value) => Ok(*value),
                            _ => Err(ExpressionError::new(
                                ExpressionErrorKind::TypeMismatch,
                                format!("plural count `{argument}` must be an Int or Float state"),
                            )),
                        },
                        Value::Optional(None) => Ok(f64::NAN),
                        _ => Err(ExpressionError::new(
                            ExpressionErrorKind::TypeMismatch,
                            format!("plural count `{argument}` must be an Int or Float state"),
                        )),
                    })?;
                states.localized_plural(key, count).ok_or_else(|| {
                    ExpressionError::new(
                        ExpressionErrorKind::UnknownName,
                        format!(
                            "translation key `{key}` has no value for the active or fallback locale"
                        ),
                    )
                })?
            } else {
                states.localized(key).ok_or_else(|| {
                    ExpressionError::new(
                        ExpressionErrorKind::UnknownName,
                        format!(
                            "translation key `{key}` has no value for the active or fallback locale"
                        ),
                    )
                })?
            };
            if depth >= MAX_TRANSLATION_EXPANSION_DEPTH {
                return Err(ExpressionError::new(
                    ExpressionErrorKind::Template,
                    "localized string expansion exceeded its nesting limit",
                ));
            }
            let value = render_template_depth(&value, states, depth + 1)?;
            append_bounded_template(&mut output, &value, MAX_RUNTIME_STRING_BYTES)?;
            remainder = &remainder[end + 1..];
            continue;
        }
        if plural_argument.is_some() {
            return Err(ExpressionError::new(
                ExpressionErrorKind::Template,
                "plural selector applies to `{t.key}` placeholders only",
            ));
        }
        let value = states.get(name).ok_or_else(|| {
            ExpressionError::new(
                ExpressionErrorKind::UnknownName,
                format!("unknown state `{name}` in template"),
            )
        })?;
        let formatted = format_template_value(value, format)?;
        append_bounded_template(&mut output, &formatted, MAX_RUNTIME_STRING_BYTES)?;
        remainder = &remainder[end + 1..];
    }
    if remainder.contains('}') {
        return Err(ExpressionError::new(
            ExpressionErrorKind::Template,
            "template has an unmatched `}`",
        ));
    }
    append_bounded_template(&mut output, remainder, MAX_RUNTIME_STRING_BYTES)?;
    Ok(output)
}

pub fn split_template_placeholder(placeholder: &str) -> (&str, Option<&str>) {
    placeholder
        .split_once(':')
        .map_or((placeholder, None), |(name, format)| {
            (name.trim(), Some(format.trim()))
        })
}

/// Splits a `t.key[binding]` plural selector off the placeholder name.
/// Localized entries with `one`/`other` branches read the count from the
/// named state path at render time. Plain state placeholders (no `[`) are
/// returned unchanged with no plural argument.
pub fn split_plural_argument(name: &str) -> Result<(&str, Option<&str>), ExpressionError> {
    match name.split_once('[') {
        Some((root, rest)) => match rest.strip_suffix(']') {
            Some(binding) if valid_state_path(binding.trim()) => {
                Ok((root.trim(), Some(binding.trim())))
            }
            _ => Err(ExpressionError::new(
                ExpressionErrorKind::Template,
                "plural placeholders use `{t.key_name[state_path]}`",
            )),
        },
        None => Ok((name, None)),
    }
}

pub fn format_template_value(
    value: &Value,
    format: Option<&str>,
) -> Result<String, ExpressionError> {
    let Some(format) = format else {
        return Ok(value.display());
    };
    match (value, format) {
        (Value::Float(value), ".0f" | ".1f" | ".2f" | ".3f" | ".4f" | ".5f" | ".6f") => {
            let precision = format[1..format.len() - 1].parse::<usize>().unwrap_or(0);
            Ok(format!("{value:.precision$}"))
        }
        (Value::Int(value), width @ ("02" | "03" | "04" | "05" | "06" | "08" | "09")) => {
            let width = width.parse::<usize>().unwrap_or(2);
            Ok(format!("{value:0width$}"))
        }
        (Value::Int(value), "," | "n") => {
            let digits = value.unsigned_abs().to_string();
            let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
            for (index, digit) in digits.chars().enumerate() {
                if index > 0 && (digits.len() - index).is_multiple_of(3) {
                    grouped.push(',');
                }
                grouped.push(digit);
            }
            if *value < 0 {
                grouped.insert(0, '-');
            }
            Ok(grouped)
        }
        _ => Err(ExpressionError::new(
            ExpressionErrorKind::Template,
            format!("format `:{format}` does not match the interpolated value"),
        )),
    }
}

pub fn append_bounded_template(
    output: &mut String,
    value: &str,
    maximum_bytes: usize,
) -> Result<(), ExpressionError> {
    if output.len().saturating_add(value.len()) > maximum_bytes {
        return Err(ExpressionError::new(
            ExpressionErrorKind::Template,
            "rendered text exceeds the 1 MiB safety limit",
        ));
    }
    output.push_str(value);
    Ok(())
}
