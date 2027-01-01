//! REQ-514: declarative input validation for `.ame` forms.
//!
//! This module is the platform-agnostic, pure core of the feature. A field
//! declares an ordered list of [`ValidationRule`]s, each carrying the error
//! text that should be displayed when it fails. [`validate`] returns the error
//! text of the *first* failing rule, or `None` when every rule passes.
//!
//! Rules are intentionally simple and allocation-light on the success path so
//! a host can re-validate on every keystroke without a runtime. The supported
//! rule set is [`ValidationRule::Required`], [`ValidationRule::MinLength`],
//! [`ValidationRule::MaxLength`], [`ValidationRule::Range`] (numeric) and
//! [`ValidationRule::Regex`] (a small, self-contained regex subset — see
//! [`Regex`]). No new crate dependencies are introduced.
//!
//! # DSL residual (honest scope note)
//!
//! The `.ame` parser does **not** yet accept a `validate:` declaration on a
//! `TextField`/`FormField`, so rules cannot currently be written directly in
//! source. The integration point provided here is the runtime guard API in
//! `crate::lang::ame_runtime::form_guard`: a host registers rules for a binding
//! and routes its submit button through `AmeRuntime::submit_validated`. The
//! pure validator, the error-message linkage (via an error binding) and the
//! submit-action suppression are fully pinned by tests; only source-level
//! syntax/lowering remains future work.

/// A single declarative constraint together with the message shown on failure.
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationRule {
    /// Field must contain a non-whitespace character.
    Required { message: String },
    /// Minimum number of Unicode scalar values.
    MinLength { min: usize, message: String },
    /// Maximum number of Unicode scalar values.
    MaxLength { max: usize, message: String },
    /// Inclusive numeric bounds; the value must parse as a finite `f64`.
    Range { min: f64, max: f64, message: String },
    /// Must match the compiled [`Regex`] pattern.
    Regex { pattern: String, message: String },
}

impl ValidationRule {
    pub fn required() -> Self {
        Self::required_with("This field is required")
    }

    pub fn required_with(message: impl Into<String>) -> Self {
        Self::Required {
            message: message.into(),
        }
    }

    pub fn min_length(min: usize) -> Self {
        Self::min_length_with(min, format!("Must be at least {min} characters"))
    }

    pub fn min_length_with(min: usize, message: impl Into<String>) -> Self {
        Self::MinLength {
            min,
            message: message.into(),
        }
    }

    pub fn max_length(max: usize) -> Self {
        Self::max_length_with(max, format!("Must be at most {max} characters"))
    }

    pub fn max_length_with(max: usize, message: impl Into<String>) -> Self {
        Self::MaxLength {
            max,
            message: message.into(),
        }
    }

    pub fn range(min: f64, max: f64) -> Self {
        Self::range_with(min, max, format!("Must be between {min} and {max}"))
    }

    pub fn range_with(min: f64, max: f64, message: impl Into<String>) -> Self {
        let min = if min.is_finite() { min } else { 0.0 };
        let max = if max.is_finite() { max } else { 0.0 };
        let (min, max) = if min > max { (max, min) } else { (min, max) };
        Self::Range {
            min,
            max,
            message: message.into(),
        }
    }

    pub fn regex(pattern: impl Into<String>) -> Self {
        let pattern = pattern.into();
        Self::Regex {
            message: format!("Must match {pattern}"),
            pattern,
        }
    }

    pub fn regex_with(pattern: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Regex {
            pattern: pattern.into(),
            message: message.into(),
        }
    }

    /// The message linked to this rule, returned verbatim on failure.
    pub fn message(&self) -> &str {
        match self {
            Self::Required { message }
            | Self::MinLength { message, .. }
            | Self::MaxLength { message, .. }
            | Self::Range { message, .. }
            | Self::Regex { message, .. } => message,
        }
    }
}

/// A field's declared validation spec: rules plus the binding that receives
/// the linked error message (empty string when the field is valid).
#[derive(Debug, Clone, PartialEq)]
pub struct FieldValidationSpec {
    pub rules: Vec<ValidationRule>,
    pub error_binding: String,
}

impl FieldValidationSpec {
    pub fn new(error_binding: impl Into<String>, rules: Vec<ValidationRule>) -> Self {
        Self {
            rules,
            error_binding: error_binding.into(),
        }
    }
}

/// Validate `value` against `rules` in declaration order.
///
/// Returns the linked error text of the first failing rule, or `None` when
/// every rule passes. Each rule inspects the raw value independently: an empty
/// string fails `Required`, fails `MinLength` when `min > 0`, cannot parse as a
/// number for `Range`, and is tested literally by `Regex`. A malformed regex
/// pattern is treated conservatively as a failed rule.
pub fn validate(value: &str, rules: &[ValidationRule]) -> Option<String> {
    for rule in rules {
        let passed = match rule {
            ValidationRule::Required { .. } => !value.trim().is_empty(),
            ValidationRule::MinLength { min, .. } => value.chars().count() >= *min,
            ValidationRule::MaxLength { max, .. } => value.chars().count() <= *max,
            ValidationRule::Range { min, max, .. } => match value.trim().parse::<f64>() {
                Ok(number) => number.is_finite() && number >= *min && number <= *max,
                Err(_) => false,
            },
            ValidationRule::Regex { pattern, .. } => Regex::new(pattern)
                .map(|regex| regex.is_match(value))
                .unwrap_or(false),
        };
        if !passed {
            return Some(rule.message().to_owned());
        }
    }
    None
}

/// A deliberately small regular-expression engine covering the subset used by
/// form checks: anchors `^`/`$`, dot `.`, character classes `[a-z]`, `[^0-9]`,
/// shorthands `\d \w \s` (and their uppercase negations), escapes `\n \t \r`,
/// quantifiers `* + ? {n} {n,} {n,m}` and top-level alternation `|`.
///
/// Grouping and lazy quantifiers are not part of this subset; parentheses and
/// braces that do not form a valid quantifier are matched as literals. Keeping
/// the engine self-contained avoids pulling a new regex crate into the offline
/// build while still making [`ValidationRule::Regex`] genuinely useful.
#[derive(Debug, Clone)]
struct Regex {
    branches: Vec<Vec<Piece>>,
}

#[derive(Debug, Clone)]
struct Piece {
    atom: Atom,
    quant: Quantifier,
}

#[derive(Debug, Clone)]
enum Atom {
    Literal(char),
    Any,
    Class {
        negated: bool,
        items: Vec<ClassItem>,
    },
    Start,
    End,
}

#[derive(Debug, Clone)]
enum ClassItem {
    Range(char, char),
    Single(char),
    Digit,
    NotDigit,
    Word,
    NotWord,
    Space,
    NotSpace,
}

#[derive(Debug, Clone, Copy)]
enum Quantifier {
    One,
    ZeroOrOne,
    ZeroOrMore,
    OneOrMore,
    Repeat { min: usize, max: Option<usize> },
}

impl Regex {
    fn new(pattern: &str) -> Result<Self, ()> {
        let chars: Vec<char> = pattern.chars().collect();
        let mut branches = Vec::new();
        let mut current = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '|' => {
                    branches.push(std::mem::take(&mut current));
                    i += 1;
                }
                '^' => {
                    current.push(Piece {
                        atom: Atom::Start,
                        quant: Quantifier::One,
                    });
                    i += 1;
                }
                '$' => {
                    current.push(Piece {
                        atom: Atom::End,
                        quant: Quantifier::One,
                    });
                    i += 1;
                }
                '.' => {
                    i += 1;
                    push_atom(&mut current, &chars, &mut i, Atom::Any)?;
                }
                '[' => {
                    let atom = parse_class(&chars, &mut i)?;
                    push_atom(&mut current, &chars, &mut i, atom)?;
                }
                '\\' => {
                    let atom = parse_escape(&chars, &mut i)?;
                    push_atom(&mut current, &chars, &mut i, atom)?;
                }
                c => {
                    i += 1;
                    push_atom(&mut current, &chars, &mut i, Atom::Literal(c))?;
                }
            }
        }
        branches.push(current);
        Ok(Self { branches })
    }

    fn is_match(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        self.branches.iter().any(|branch| {
            let anchored_start = matches!(branch.first().map(|p| &p.atom), Some(Atom::Start));
            let mut failed = vec![false; (branch.len() + 1) * (chars.len() + 1)];
            if anchored_start {
                match_pieces(branch, &chars, 0, 0, &mut failed)
            } else {
                (0..=chars.len()).any(|start| match_pieces(branch, &chars, 0, start, &mut failed))
            }
        })
    }
}

fn push_atom(pieces: &mut Vec<Piece>, chars: &[char], i: &mut usize, atom: Atom) -> Result<(), ()> {
    let quant = parse_quantifier(chars, i)?;
    pieces.push(Piece { atom, quant });
    Ok(())
}

fn parse_escape(chars: &[char], i: &mut usize) -> Result<Atom, ()> {
    *i += 1; // consume the backslash
    let Some(&c) = chars.get(*i) else {
        return Err(());
    };
    *i += 1;
    Ok(match c {
        'd' => Atom::Class {
            negated: false,
            items: vec![ClassItem::Digit],
        },
        'D' => Atom::Class {
            negated: true,
            items: vec![ClassItem::Digit],
        },
        'w' => Atom::Class {
            negated: false,
            items: vec![ClassItem::Word],
        },
        'W' => Atom::Class {
            negated: true,
            items: vec![ClassItem::Word],
        },
        's' => Atom::Class {
            negated: false,
            items: vec![ClassItem::Space],
        },
        'S' => Atom::Class {
            negated: true,
            items: vec![ClassItem::Space],
        },
        'n' => Atom::Literal('\n'),
        't' => Atom::Literal('\t'),
        'r' => Atom::Literal('\r'),
        other => Atom::Literal(other),
    })
}

fn parse_class(chars: &[char], i: &mut usize) -> Result<Atom, ()> {
    *i += 1; // consume '['
    let mut negated = false;
    if chars.get(*i) == Some(&'^') {
        negated = true;
        *i += 1;
    }
    let mut items = Vec::new();
    let mut first = true;
    while let Some(&c) = chars.get(*i) {
        if c == ']' && !first {
            *i += 1;
            return Ok(Atom::Class { negated, items });
        }
        first = false;
        let item = if c == '\\' {
            *i += 1;
            let Some(&escaped) = chars.get(*i) else {
                return Err(());
            };
            *i += 1;
            match escaped {
                'd' => ClassItem::Digit,
                'D' => ClassItem::NotDigit,
                'w' => ClassItem::Word,
                'W' => ClassItem::NotWord,
                's' => ClassItem::Space,
                'S' => ClassItem::NotSpace,
                'n' => ClassItem::Single('\n'),
                't' => ClassItem::Single('\t'),
                'r' => ClassItem::Single('\r'),
                other => ClassItem::Single(other),
            }
        } else {
            *i += 1;
            ClassItem::Single(c)
        };
        if chars.get(*i) == Some(&'-') && chars.get(*i + 1).is_some_and(|next| *next != ']') {
            *i += 1;
            let Some(&raw_end) = chars.get(*i) else {
                return Err(());
            };
            *i += 1;
            let end = if raw_end == '\\' {
                let Some(&escaped) = chars.get(*i) else {
                    return Err(());
                };
                *i += 1;
                match escaped {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    other => other,
                }
            } else {
                raw_end
            };
            if let ClassItem::Single(start) = item {
                if start > end {
                    return Err(());
                }
                items.push(ClassItem::Range(start, end));
            } else {
                items.push(item);
                items.push(ClassItem::Single('-'));
                items.push(ClassItem::Single(end));
            }
        } else {
            items.push(item);
        }
    }
    Err(()) // unterminated class
}

fn read_number(chars: &[char], i: &mut usize) -> Option<usize> {
    let start = *i;
    let mut value = 0usize;
    while let Some(c) = chars.get(*i) {
        if !c.is_ascii_digit() {
            break;
        }
        value = value
            .saturating_mul(10)
            .saturating_add((*c as u8 - b'0') as usize);
        *i += 1;
    }
    (*i > start).then_some(value)
}

fn parse_quantifier(chars: &[char], i: &mut usize) -> Result<Quantifier, ()> {
    let Some(&c) = chars.get(*i) else {
        return Ok(Quantifier::One);
    };
    match c {
        '*' => {
            *i += 1;
            Ok(Quantifier::ZeroOrMore)
        }
        '+' => {
            *i += 1;
            Ok(Quantifier::OneOrMore)
        }
        '?' => {
            *i += 1;
            Ok(Quantifier::ZeroOrOne)
        }
        '{' => {
            let start = *i;
            *i += 1;
            let Some(min) = read_number(chars, i) else {
                *i = start;
                return Ok(Quantifier::One);
            };
            let max = match chars.get(*i) {
                Some('}') => {
                    *i += 1;
                    Some(min)
                }
                Some(',') => {
                    *i += 1;
                    if chars.get(*i) == Some(&'}') {
                        *i += 1;
                        None
                    } else {
                        let parsed = read_number(chars, i);
                        if chars.get(*i) == Some(&'}') {
                            *i += 1;
                            parsed
                        } else {
                            *i = start;
                            return Ok(Quantifier::One);
                        }
                    }
                }
                _ => {
                    *i = start;
                    return Ok(Quantifier::One);
                }
            };
            Ok(Quantifier::Repeat { min, max })
        }
        _ => Ok(Quantifier::One),
    }
}

fn atom_matches(atom: &Atom, c: char) -> bool {
    match atom {
        Atom::Literal(expected) => *expected == c,
        Atom::Any => c != '\n',
        Atom::Class { negated, items } => {
            let inside = items.iter().any(|item| match item {
                ClassItem::Range(start, end) => *start <= c && c <= *end,
                ClassItem::Single(expected) => *expected == c,
                ClassItem::Digit => c.is_ascii_digit(),
                ClassItem::NotDigit => !c.is_ascii_digit(),
                ClassItem::Word => c.is_ascii_alphanumeric() || c == '_',
                ClassItem::NotWord => !(c.is_ascii_alphanumeric() || c == '_'),
                ClassItem::Space => c.is_whitespace(),
                ClassItem::NotSpace => !c.is_whitespace(),
            });
            inside != *negated
        }
        Atom::Start | Atom::End => false,
    }
}

fn match_pieces(
    pieces: &[Piece],
    chars: &[char],
    pi: usize,
    ci: usize,
    failed: &mut [bool],
) -> bool {
    let Some(piece) = pieces.get(pi) else {
        return true;
    };
    let stride = chars.len() + 1;
    let state = pi * stride + ci;
    if failed[state] {
        return false;
    }
    let matched = match &piece.atom {
        Atom::Start => ci == 0 && match_pieces(pieces, chars, pi + 1, ci, failed),
        Atom::End => ci == chars.len() && match_pieces(pieces, chars, pi + 1, ci, failed),
        atom => {
            let (min, max) = match piece.quant {
                Quantifier::One => (1, Some(1)),
                Quantifier::ZeroOrOne => (0, Some(1)),
                Quantifier::ZeroOrMore => (0, None),
                Quantifier::OneOrMore => (1, None),
                Quantifier::Repeat { min, max } => (min, max),
            };
            let mut available = 0usize;
            while chars
                .get(ci + available)
                .is_some_and(|c| atom_matches(atom, *c))
            {
                available += 1;
                if max == Some(available) {
                    break;
                }
            }
            let upper = max.map_or(available, |limit| limit.min(available));
            if upper < min {
                return false;
            }
            (min..=upper)
                .rev()
                .any(|count| match_pieces(pieces, chars, pi + 1, ci + count, failed))
        }
    };
    if !matched {
        failed[state] = true;
    }
    matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first_error(value: &str, rules: &[ValidationRule]) -> Option<String> {
        validate(value, rules)
    }

    #[test]
    fn required_rejects_blank_and_accepts_text() {
        let rules = [ValidationRule::required_with("name is mandatory")];
        assert_eq!(
            first_error("", &rules).as_deref(),
            Some("name is mandatory")
        );
        assert_eq!(
            first_error("   ", &rules).as_deref(),
            Some("name is mandatory")
        );
        assert_eq!(first_error("Ada", &rules), None);
    }

    #[test]
    fn length_rules_count_unicode_scalars() {
        let rules = [
            ValidationRule::min_length_with(2, "too short"),
            ValidationRule::max_length_with(3, "too long"),
        ];
        assert_eq!(first_error("あ", &rules).as_deref(), Some("too short"));
        assert_eq!(first_error("abcd", &rules).as_deref(), Some("too long"));
        assert_eq!(first_error("あい", &rules), None);
    }

    #[test]
    fn range_checks_numeric_parse_and_bounds() {
        let rules = [ValidationRule::range_with(1.0, 10.0, "out of range")];
        assert_eq!(first_error("0", &rules).as_deref(), Some("out of range"));
        assert_eq!(first_error("11", &rules).as_deref(), Some("out of range"));
        assert_eq!(first_error("abc", &rules).as_deref(), Some("out of range"));
        assert_eq!(first_error("7.5", &rules), None);
        assert_eq!(first_error("10", &rules), None);
    }

    #[test]
    fn rules_are_checked_in_order_and_first_message_wins() {
        let rules = [
            ValidationRule::required_with("required"),
            ValidationRule::min_length_with(5, "short"),
        ];
        assert_eq!(first_error("", &rules).as_deref(), Some("required"));
        assert_eq!(first_error("abc", &rules).as_deref(), Some("short"));
        assert_eq!(first_error("abcde", &rules), None);
    }

    #[test]
    fn regex_covers_classes_shorthands_quantifiers_and_anchors() {
        let rules = [ValidationRule::regex_with(
            r"^[A-Za-z0-9_]+$",
            "letters digits underscore only",
        )];
        assert_eq!(first_error("ok_9", &rules), None);
        assert_eq!(
            first_error("bad-name", &rules).as_deref(),
            Some("letters digits underscore only")
        );

        let phone = [ValidationRule::regex_with(r"^\d{3}-\d{4}$", "bad phone")];
        assert_eq!(first_error("123-4567", &phone), None);
        assert_eq!(first_error("12-4567", &phone).as_deref(), Some("bad phone"));

        let email = [ValidationRule::regex_with(
            r"^[^@]+@[^@]+\.[^@]+$",
            "bad email",
        )];
        assert_eq!(first_error("a@b.com", &email), None);
        assert_eq!(first_error("a@b", &email).as_deref(), Some("bad email"));
    }

    #[test]
    fn malformed_regex_is_conservatively_failed() {
        let rules = [ValidationRule::regex_with("[unterminated", "bad pattern")];
        assert_eq!(
            first_error("anything", &rules).as_deref(),
            Some("bad pattern")
        );
    }
}

#[cfg(test)]
mod unanchored_tests {
    use super::{Regex, ValidationRule, validate};

    #[test]
    fn unanchored_regex_matches_substrings() {
        let digits = Regex::new(r"\d+").unwrap();
        assert!(digits.is_match("abc123def"));
        assert!(!digits.is_match("abcdef"));
        let suffix = Regex::new("bar$").unwrap();
        assert!(suffix.is_match("foobar"));
        assert!(!suffix.is_match("barfoo"));
    }

    #[test]
    fn class_escape_recognizes_carriage_return() {
        let cr = Regex::new(r"^[\r]+$").unwrap();
        assert!(cr.is_match("\r\r"));
        assert!(!cr.is_match("r"));
    }

    #[test]
    fn wildcard_dot_advances_and_supports_quantifiers_and_escape() {
        assert_eq!(validate("ab", &[ValidationRule::regex("^a.$")]), None);
        assert!(validate("a", &[ValidationRule::regex("^a.$")]).is_some());
        assert!(validate("a\n", &[ValidationRule::regex("^a.$")]).is_some());
        assert_eq!(validate("aXYZb", &[ValidationRule::regex("^a.*b$")]), None);
        assert_eq!(validate("a.b", &[ValidationRule::regex(r"^a\.b$")]), None);
        assert!(validate("axb", &[ValidationRule::regex(r"^a\.b$")]).is_some());
    }

    #[test]
    fn negated_shorthands_work_inside_character_classes() {
        assert_eq!(validate("x", &[ValidationRule::regex(r"^[\D]$")]), None);
        assert!(validate("5", &[ValidationRule::regex(r"^[\D]$")]).is_some());
        assert_eq!(validate("-", &[ValidationRule::regex(r"^[\W]$")]), None);
        assert!(validate("a", &[ValidationRule::regex(r"^[\W]$")]).is_some());
        assert_eq!(validate("z", &[ValidationRule::regex(r"^[\S]$")]), None);
        assert!(validate(" ", &[ValidationRule::regex(r"^[\S]$")]).is_some());
        assert_eq!(validate("5", &[ValidationRule::regex(r"^[^\D]$")]), None);
    }
}

#[cfg(test)]
mod escaped_range_tests {
    use super::*;

    #[test]
    fn escaped_range_endpoint_matches_decoded_char() {
        let rules = [ValidationRule::regex(r"^[\t-\n]$")];
        assert!(validate("\t", &rules).is_none());
        assert!(validate("\n", &rules).is_none());
        assert!(validate("A", &rules).is_some());
        assert!(validate("n", &rules).is_some());
    }
}

#[cfg(test)]
mod reversed_range_tests {
    use super::*;

    #[test]
    fn reversed_regex_class_range_is_rejected() {
        let rules = [ValidationRule::regex(r"^[^z-a]+$")];
        assert!(validate("abc", &rules).is_some());
        let pos = [ValidationRule::regex(r"^[z-a]+$")];
        assert!(validate("a", &pos).is_some());
    }
}
