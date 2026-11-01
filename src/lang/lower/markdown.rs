use super::super::*;

const MAX_MARKDOWN_CHARACTERS: usize = 32_768;
const MAX_MARKDOWN_SPANS: usize = 2_048;

pub(super) fn adaptive_grid_view(
    min_item_width: u32,
    max_item_width: Option<u32>,
    max_columns: u32,
    spacing: u32,
    children: Vec<View>,
) -> View {
    if let Some(max_item_width) = max_item_width {
        View::adaptive_grid_bounded(
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
            children,
        )
    } else {
        View::adaptive_grid(min_item_width, max_columns, spacing, children)
    }
}

pub(super) fn evaluate_layout_gap(
    expression: &Expr,
    states: &dyn StateLookup,
    maximum: i64,
    label: &str,
) -> Result<u32, String> {
    match evaluate(expression, states).map_err(|error| error.to_string())? {
        Value::Int(value) if (0..=maximum).contains(&value) => Ok(value as u32),
        Value::Int(_) => Err(format!(
            "{label} must be between 0 and {maximum} logical pixels"
        )),
        _ => Err(format!("{label} must evaluate to Int")),
    }
}

pub(super) fn evaluate_stack_spacing(
    expression: &Expr,
    states: &dyn StateLookup,
) -> Result<u32, String> {
    evaluate_layout_gap(expression, states, 16_384, "stack spacing")
}

pub(super) fn evaluate_visibility_slide(
    expression: Option<&Expr>,
    states: &dyn StateLookup,
    axis: &str,
) -> Result<i32, String> {
    let Some(expression) = expression else {
        return Ok(0);
    };
    match evaluate(expression, states)? {
        Value::Int(value) if (-32_768..=32_768).contains(&value) => Ok(value as i32),
        Value::Int(_) => Err(format!("visibility {axis} must be within +/-32768")),
        _ => Err(format!("visibility {axis} must evaluate to Int")),
    }
}

fn push_markdown_span(
    spans: &mut Vec<TextSpan>,
    text: String,
    style: TextSpanStyle,
    target: Option<String>,
) -> Result<(), String> {
    if text.is_empty() {
        return Ok(());
    }
    if let Some(previous) = spans.last_mut()
        && previous.style == style
        && previous.target == target
    {
        previous.text.push_str(&text);
        return Ok(());
    }
    if spans.len() >= MAX_MARKDOWN_SPANS {
        return Err(format!(
            "Markdown text exceeds the {MAX_MARKDOWN_SPANS}-span limit"
        ));
    }
    spans.push(TextSpan {
        text,
        style,
        target,
    });
    Ok(())
}

pub(super) fn parse_markdown_spans(source: &str) -> Result<Vec<TextSpan>, String> {
    if source.chars().count() > MAX_MARKDOWN_CHARACTERS {
        return Err(format!(
            "Markdown text exceeds the {MAX_MARKDOWN_CHARACTERS}-character limit"
        ));
    }
    let mut spans: Vec<TextSpan> = Vec::new();
    let mut plain = String::new();
    let mut offset = 0;
    while offset < source.len() {
        let rest = &source[offset..];
        let marked = [
            ("**", "**", TextSpanStyle::Strong),
            ("*", "*", TextSpanStyle::Emphasis),
            ("`", "`", TextSpanStyle::Code),
        ]
        .into_iter()
        .find_map(|(open, close, style)| {
            if !rest.starts_with(open) {
                return None;
            }
            rest[open.len()..]
                .find(close)
                .filter(|end| *end > 0)
                .map(|end| (open.len(), end, close.len(), style))
        });
        if let Some((open, end, close, style)) = marked {
            if !plain.is_empty() {
                push_markdown_span(
                    &mut spans,
                    std::mem::take(&mut plain),
                    TextSpanStyle::Plain,
                    None,
                )?;
            }
            push_markdown_span(&mut spans, rest[open..open + end].to_owned(), style, None)?;
            offset += open + end + close;
        } else if let Some(after_open) = rest.strip_prefix('[') {
            if let Some(label_end) = after_open.find("](") {
                let target_start = label_end + 2;
                if let Some(target_end) = after_open[target_start..].find(')') {
                    let label = &after_open[..label_end];
                    let target = &after_open[target_start..target_start + target_end];
                    if !label.is_empty() && !target.is_empty() {
                        if !plain.is_empty() {
                            push_markdown_span(
                                &mut spans,
                                std::mem::take(&mut plain),
                                TextSpanStyle::Plain,
                                None,
                            )?;
                        }
                        push_markdown_span(
                            &mut spans,
                            label.to_owned(),
                            TextSpanStyle::Link,
                            Some(target.to_owned()),
                        )?;
                        offset += 1 + target_start + target_end + 1;
                        continue;
                    }
                }
            }
            plain.push('[');
            offset += 1;
        } else {
            let Some(character) = rest.chars().next() else {
                return Err("invalid Markdown text boundary".to_owned());
            };
            plain.push(character);
            offset += character.len_utf8();
        }
    }
    if !plain.is_empty() {
        push_markdown_span(&mut spans, plain, TextSpanStyle::Plain, None)?;
    }
    Ok(spans)
}
