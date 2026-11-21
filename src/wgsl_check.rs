//! Check-time WGSL source validation for `.ame` declarations (REQ-427).
//!
//! This is deliberately a **lightweight structural heuristic**, not a WGSL
//! parser or a shader compiler. It answers only "does this source string look
//! like a shader that `amec check` should accept?" and never claims to prove
//! the shader compiles. In particular it does NOT:
//!
//! - parse the full WGSL grammar (types, expressions, statement syntax, ...),
//! - resolve bindings, uniforms, or `@group`/`@binding` layouts,
//! - compile with `naga`/`wgpu`, or execute anything on a GPU,
//! - understand the `.ame` `shader { ... }` DSL or `.shader(...)` modifier.
//!
//! Those pieces (declaration wiring, uniform binding, GPU execution) are still
//! pending. This slice is only the pure, headless-checkable validation helper
//! that a future `amec check` diagnostic path can call.
//!
//! The checks performed, in order, are:
//!
//! 1. the source is not empty / whitespace-only;
//! 2. it contains a `fn` token at all (rejects obvious garbage);
//! 3. curly braces, parentheses, and block comments are balanced;
//! 4. an `@fragment` / `@compute` / `@vertex` attribute is attached to a `fn`;
//! 5. there is an entry function — `fn main` or some zero-arg `fn <name>()`.
//!
//! Every failure returns a human-readable `String` suitable for a diagnostic.
#![allow(dead_code)] // .ame shader-declaration / amec check wiring pending; tests consume this today

/// Whether `token` occurs at byte offset `i` as a whole word (identifier
/// boundary on the right, so `fn` does not match `fnonce`).
fn is_token_at(source: &str, i: usize, token: &str) -> bool {
    if !source[i..].starts_with(token) {
        return false;
    }
    match source[i + token.len()..].chars().next() {
        Some(c) if c.is_ascii_alphanumeric() || c == '_' => false,
        _ => true,
    }
}

/// Advance `i` past one UTF-8 code point, keeping it on a char boundary.
fn step(source: &str, i: &mut usize) {
    if let Some(c) = source[*i..].chars().next() {
        *i += c.len_utf8();
    }
}

/// Whether `token` appears anywhere in `source` as a whole word.
fn contains_token(source: &str, token: &str) -> bool {
    let mut i = 0;
    while i < source.len() {
        if is_token_at(source, i, token) {
            return true;
        }
        step(source, &mut i);
    }
    false
}

/// Advance past whitespace only.
fn skip_ws(source: &str, i: &mut usize) {
    while *i < source.len() {
        let Some(c) = source[*i..].chars().next() else {
            break;
        };
        if c.is_whitespace() {
            *i += c.len_utf8();
        } else {
            break;
        }
    }
}

/// Read an identifier (`[A-Za-z_][A-Za-z0-9_]*`) starting at `i`.
fn ident_at(source: &str, i: usize) -> Option<(&str, usize)> {
    let first = source[i..].chars().next()?;
    if !(first.is_ascii_alphabetic() || first == '_') {
        return None;
    }
    let mut end = i + first.len_utf8();
    while let Some(c) = source[end..].chars().next() {
        if c.is_ascii_alphanumeric() || c == '_' {
            end += c.len_utf8();
        } else {
            break;
        }
    }
    Some((&source[i..end], end))
}

/// From just after an entry-point attribute, skip whitespace and any further
/// attributes (e.g. `@workgroup_size(64)`) to decide whether a `fn` follows.
fn entry_attr_leads_to_fn(source: &str, mut i: usize) -> bool {
    loop {
        skip_ws(source, &mut i);
        if i >= source.len() {
            return false;
        }
        if source[i..].starts_with('@') {
            // Skip this attribute's name and, optionally, its (...) arguments.
            i += 1;
            while let Some(c) = source[i..].chars().next() {
                if c.is_ascii_alphanumeric() || c == '_' {
                    i += 1;
                } else {
                    break;
                }
            }
            if i < source.len() && source[i..].starts_with('(') {
                let mut depth = 0usize;
                while i < source.len() {
                    match source[i..].chars().next() {
                        Some('(') => depth += 1,
                        Some(')') => {
                            depth -= 1;
                            if depth == 0 {
                                i += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    step(source, &mut i);
                }
            }
            continue;
        }
        return is_token_at(source, i, "fn");
    }
}

/// Whether any `@fragment` / `@compute` / `@vertex` attribute is attached to a
/// function declaration. Attribute names must match as whole words so that
/// e.g. `@fragmented` does not count.
fn has_entry_point(source: &str) -> bool {
    for attr in ["@fragment", "@compute", "@vertex"] {
        let mut search = 0;
        while let Some(rel) = source[search..].find(attr) {
            let start = search + rel;
            let after = start + attr.len();
            let name_ok = match source[after..].chars().next() {
                Some(c) if c.is_ascii_alphanumeric() || c == '_' => false,
                _ => true,
            };
            if name_ok && entry_attr_leads_to_fn(source, after) {
                return true;
            }
            search = after;
        }
    }
    false
}

/// Whether a function named `main` or a zero-argument `fn <name>()` exists.
fn has_entry_function(source: &str) -> bool {
    let mut i = 0;
    while i < source.len() {
        if is_token_at(source, i, "fn") {
            let mut j = i + 2;
            skip_ws(source, &mut j);
            if let Some((name, end)) = ident_at(source, j) {
                if name == "main" {
                    return true;
                }
                let mut k = end;
                skip_ws(source, &mut k);
                if source[k..].starts_with("()") {
                    return true;
                }
            }
        }
        step(source, &mut i);
    }
    false
}

/// Check that braces, parentheses, and block comments are balanced.
///
/// Line (`//`) and block (`/* ... */`) comments are skipped so a brace inside
/// a comment cannot produce a false imbalance. Nested block comments are
/// tolerated. A negative depth (a closer with no opener) is an immediate
/// error; unclosed openers are reported at the end.
fn check_balanced(source: &str) -> Result<(), String> {
    let mut braces: i32 = 0;
    let mut parens: i32 = 0;
    let mut block_depth: usize = 0;
    let mut in_line_comment = false;
    let mut i = 0;

    while i < source.len() {
        let rest = &source[i..];
        if in_line_comment {
            if rest.starts_with('\n') {
                in_line_comment = false;
            }
            step(source, &mut i);
            continue;
        }
        if block_depth > 0 {
            if rest.starts_with("/*") {
                block_depth += 1;
                i += 2;
            } else if rest.starts_with("*/") {
                block_depth -= 1;
                i += 2;
            } else {
                step(source, &mut i);
            }
            continue;
        }
        if rest.starts_with("//") {
            in_line_comment = true;
            i += 2;
            continue;
        }
        if rest.starts_with("/*") {
            block_depth = 1;
            i += 2;
            continue;
        }

        match rest.chars().next() {
            Some('{') => braces += 1,
            Some('}') => braces -= 1,
            Some('(') => parens += 1,
            Some(')') => parens -= 1,
            _ => {}
        }
        if braces < 0 {
            return Err("unbalanced braces: a `}` has no matching `{`".to_owned());
        }
        if parens < 0 {
            return Err("unbalanced parentheses: a `)` has no matching `(`".to_owned());
        }
        step(source, &mut i);
    }

    if block_depth > 0 {
        return Err("unbalanced block comment: missing `*/`".to_owned());
    }
    if braces > 0 {
        return Err(format!(
            "unbalanced braces: {braces} opening brace(s) were never closed"
        ));
    }
    if parens > 0 {
        return Err(format!(
            "unbalanced parentheses: {parens} opening parenthesis/parentheses were never closed"
        ));
    }
    Ok(())
}

/// Validate a WGSL source string that would appear inside a `.ame` shader
/// declaration.
///
/// Returns `Ok(())` when the source passes the lightweight structural checks
/// documented at the top of this module, or an `Err` with a human-readable
/// diagnostic message on the first failure. This is a heuristic only: passing
/// here does **not** guarantee the shader compiles or runs on a GPU.
pub fn validate_wgsl(source: &str) -> Result<(), String> {
    // 1. Empty / whitespace-only.
    if source.trim().is_empty() {
        return Err(
            "WGSL source is empty: expected at least one entry point such as `@fragment fn main()`."
                .to_owned(),
        );
    }

    // 2. Obvious garbage: not a single function declaration.
    if !contains_token(source, "fn") {
        return Err(
            "WGSL source has no function declaration (`fn`); it does not look like a shader."
                .to_owned(),
        );
    }

    // 3. Delimiters must balance (before looking for semantic shape).
    check_balanced(source)?;

    // 4. A stage attribute must be attached to a function.
    if !has_entry_point(source) {
        return Err(
            "WGSL source has no `@fragment`, `@compute`, or `@vertex` entry point attached to a `fn`."
                .to_owned(),
        );
    }

    // 5. There must be an entry function.
    if !has_entry_function(source) {
        return Err(
            "WGSL source needs an entry function named `main` or a zero-argument `fn <name>()`."
                .to_owned(),
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN (REQ-427): a minimal, well-formed fragment shader is accepted.
    #[test]
    fn valid_minimal_wgsl_accepted() {
        let source = r#"
@fragment
fn main() -> @location(0) vec4f {
    return vec4f(1.0, 0.0, 0.0, 1.0);
}
"#;
        assert!(
            validate_wgsl(source).is_ok(),
            "a minimal @fragment shader must pass: {:?}",
            validate_wgsl(source)
        );
    }

    /// PIN (REQ-427): a compute entry with an extra attribute before `fn` is
    /// accepted, exercising attribute skipping.
    #[test]
    fn entry_point_with_extra_attribute_accepted() {
        let source = "@compute @workgroup_size(64) fn main() { }";
        assert!(
            validate_wgsl(source).is_ok(),
            "attribute between stage and fn must be skipped: {:?}",
            validate_wgsl(source)
        );
    }

    /// PIN (REQ-427): a function with no stage attribute is rejected with a
    /// diagnostic naming the missing entry point.
    #[test]
    fn missing_entry_point_rejected() {
        let err = validate_wgsl("fn main() { return; }").unwrap_err();
        assert!(
            err.contains("entry point"),
            "diagnostic should name the entry point, got: {err}"
        );
    }

    /// PIN (REQ-427): unbalanced braces are rejected even when the source
    /// otherwise has a valid entry point and function.
    #[test]
    fn unbalanced_braces_rejected() {
        let err = validate_wgsl("@fragment fn main() { return; ").unwrap_err();
        assert!(
            err.contains("brace"),
            "diagnostic should name the brace imbalance, got: {err}"
        );
    }

    /// PIN (REQ-427): empty / whitespace-only input is rejected with a clear
    /// message.
    #[test]
    fn empty_source_rejected() {
        let err = validate_wgsl("   \n\t  ").unwrap_err();
        assert!(
            err.contains("empty"),
            "diagnostic should report emptiness, got: {err}"
        );
    }

    /// PIN (REQ-427): garbage without any `fn` is rejected as non-shader text.
    #[test]
    fn garbage_without_fn_rejected() {
        let err = validate_wgsl("this is not a shader at all").unwrap_err();
        assert!(
            err.contains("fn"),
            "diagnostic should point at the missing `fn`, got: {err}"
        );
    }
}
