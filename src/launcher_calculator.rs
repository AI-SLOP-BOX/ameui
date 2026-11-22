//! Launcher inline calculator + unit conversion — pure, dependency-free core.
//!
//! Spotlight and Raycast both answer "2+3*4" and "100 cm to m" directly in the
//! search field. This module is the protocol-free slice of that affordance: it
//! turns a query string into a clean answer without evaluating arbitrary code,
//! without an expression crate, and without touching any UI type.
//!
//! Public API: [`eval`] (arithmetic → [`CalcResult`] / [`CalcError`]),
//! [`convert`] (`<number> <unit> to <unit>` → [`Conversion`]) and
//! [`quick_answer`] (conversion first, then arithmetic; `None` for non-math).
//!
//! Design rules: no `eval`, no crates, checked `i128` math that falls back to
//! `f64` only when an integer result is impossible; every syntax error, zero
//! divisor, non-finite value, over-long input or over-deep nest fails closed;
//! input length and recursion depth are hard-capped against stack exhaustion.
//!
//! Honest residual: **no locale formatting** (no group separators or decimal
//! comma), **no currency**, **no real `eval`** (no variables, functions,
//! implicit multiplication or custom operators). `%` is remainder, `^` is
//! right-associative exponentiation binding tighter than a leading sign
//! (`-2^2 == -4`, Python-style rather than Excel-style).

use std::fmt;

/// Max accepted expression length in UTF-8 bytes; longer inputs are rejected
/// before parsing, which bounds both work and token count.
pub const MAX_EXPR_LEN: usize = 256;

/// Max parser recursion depth. Parentheses, unary signs and exponents each
/// count as one level; exceeding it yields [`CalcError::NestingTooDeep`].
pub const MAX_DEPTH: usize = 64;

/// Why [`eval`] could not produce a result. Typed so a launcher can decide
/// which failures deserve a distinct hint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    /// No non-whitespace characters.
    EmptyExpression,
    /// A character cannot start or continue any token. `position` is a
    /// character (not byte) offset into the trimmed expression.
    InvalidToken { token: String, position: usize },
    /// An operator or open parenthesis was left without a right operand.
    UnexpectedEnd,
    /// A `/` or `%` right-hand side evaluated to zero.
    DivisionByZero,
    /// A literal, intermediate or final value was NaN or infinite.
    NonFinite,
    /// Input exceeded [`MAX_EXPR_LEN`] bytes.
    ExpressionTooLong { length: usize, max: usize },
    /// Input exceeded [`MAX_DEPTH`] nested recursive steps.
    NestingTooDeep { depth: usize, max: usize },
}

impl fmt::Display for CalcError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyExpression => write!(formatter, "empty expression"),
            Self::InvalidToken { token, position } => {
                write!(formatter, "invalid token {token:?} at position {position}")
            }
            Self::UnexpectedEnd => write!(formatter, "unexpected end of expression"),
            Self::DivisionByZero => write!(formatter, "division by zero"),
            Self::NonFinite => write!(formatter, "result is not a finite number"),
            Self::ExpressionTooLong { length, max } => {
                write!(formatter, "expression too long: {length} > {max} bytes")
            }
            Self::NestingTooDeep { depth, max } => {
                write!(formatter, "expression nesting too deep: {depth} > {max}")
            }
        }
    }
}

impl std::error::Error for CalcError {}

/// A successful calculation: numeric `value` plus a locale-independent
/// `display` with no trailing `.0`.
#[derive(Clone, Debug, PartialEq)]
pub struct CalcResult {
    pub value: f64,
    pub display: String,
}

/// A successful conversion. `from` / `to` are canonical short symbols (e.g.
/// `"cm"`, `"KiB"`), not the spellings the user typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Conversion {
    pub value: f64,
    pub from: String,
    pub to: String,
    pub display: String,
}

/// Internal value: `Int` keeps integer arithmetic exact; `Float` covers
/// decimals, scientific notation and lossy operations.
#[derive(Clone, Copy, Debug)]
enum Num {
    Int(i128),
    Float(f64),
}

impl Num {
    fn as_f64(self) -> f64 {
        match self {
            Self::Int(integer) => integer as f64,
            Self::Float(float) => float,
        }
    }

    fn is_zero(self) -> bool {
        match self {
            Self::Int(integer) => integer == 0,
            Self::Float(float) => float == 0.0,
        }
    }
}

/// Wrap a float, rejecting NaN/infinity at every step so no non-finite value
/// can leak into a [`CalcResult`].
fn finite(value: f64) -> Result<Num, CalcError> {
    if value.is_finite() {
        Ok(Num::Float(value))
    } else {
        Err(CalcError::NonFinite)
    }
}

/// Clean rendering: round at twelve decimals to hide binary-float artefacts
/// (`0.1 + 0.2 == 0.30000000000000004`) while keeping scientific results.
fn format_f64(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let scaled = value * 1e12;
    let result = if scaled.is_finite() {
        scaled.round() / 1e12
    } else {
        value
    };
    if result.is_finite() {
        format!("{result}")
    } else {
        format!("{value}")
    }
}

fn format_num(value: Num) -> String {
    match value {
        Num::Int(integer) => integer.to_string(),
        Num::Float(float) => format_f64(float),
    }
}

/// Integer fast path with checked op; on overflow (or mixed operands) fall
/// back to `f64` and re-check finiteness.
macro_rules! checked_int_op {
    ($left:expr, $right:expr, $method:ident, $op:tt) => {
        match ($left, $right) {
            (Num::Int(a), Num::Int(b)) => match a.$method(b) {
                Some(result) => Ok(Num::Int(result)),
                None => finite((a as f64) $op (b as f64)),
            },
            (a, b) => finite(a.as_f64() $op b.as_f64()),
        }
    };
}

fn add(left: Num, right: Num) -> Result<Num, CalcError> {
    checked_int_op!(left, right, checked_add, +)
}
fn sub(left: Num, right: Num) -> Result<Num, CalcError> {
    checked_int_op!(left, right, checked_sub, -)
}
fn mul(left: Num, right: Num) -> Result<Num, CalcError> {
    checked_int_op!(left, right, checked_mul, *)
}

fn div(left: Num, right: Num) -> Result<Num, CalcError> {
    if right.is_zero() {
        return Err(CalcError::DivisionByZero);
    }
    match (left, right) {
        (Num::Int(a), Num::Int(b)) if a % b == 0 => match a.checked_div(b) {
            Some(quotient) => Ok(Num::Int(quotient)),
            None => finite((a as f64) / (b as f64)),
        },
        (a, b) => finite(a.as_f64() / b.as_f64()),
    }
}

fn rem(left: Num, right: Num) -> Result<Num, CalcError> {
    if right.is_zero() {
        return Err(CalcError::DivisionByZero);
    }
    checked_int_op!(left, right, checked_rem, %)
}

fn pow(base: Num, exponent: Num) -> Result<Num, CalcError> {
    if base.is_zero() && exponent.as_f64() < 0.0 {
        return Err(CalcError::DivisionByZero);
    }
    match (base, exponent) {
        (Num::Int(a), Num::Int(b)) if (0..=u32::MAX as i128).contains(&b) => {
            match a.checked_pow(b as u32) {
                Some(result) => Ok(Num::Int(result)),
                None => finite((a as f64).powf(b as f64)),
            }
        }
        (a, b) => finite(a.as_f64().powf(b.as_f64())),
    }
}

fn neg(value: Num) -> Result<Num, CalcError> {
    match value {
        Num::Int(integer) => match integer.checked_neg() {
            Some(result) => Ok(Num::Int(result)),
            None => finite(-(integer as f64)),
        },
        Num::Float(float) => finite(-float),
    }
}

/// Recursive-descent parser, lowest to highest precedence:
///
/// ```text
/// expr    := term (('+' | '-') term)*
/// term    := unary (('*' | '/' | '%') unary)*
/// unary   := ('+' | '-') unary | power
/// power   := primary ('^' unary)?      // right-assoc, allows 2^-1
/// primary := number | '(' expr ')'
/// ```
///
/// `unary` delegates to `power`, so a leading sign applies after `^`:
/// `-2^2 == -4`.
struct Parser {
    chars: Vec<char>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
            depth: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let current = self.peek()?;
        self.pos += 1;
        Some(current)
    }

    fn skip_ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn enter(&mut self) -> Result<(), CalcError> {
        if self.depth >= MAX_DEPTH {
            return Err(CalcError::NestingTooDeep {
                depth: self.depth + 1,
                max: MAX_DEPTH,
            });
        }
        self.depth += 1;
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn parse(mut self) -> Result<Num, CalcError> {
        self.skip_ws();
        if self.peek().is_none() {
            return Err(CalcError::EmptyExpression);
        }
        let value = self.expr()?;
        self.skip_ws();
        if self.pos != self.chars.len() {
            let token = self.chars[self.pos..].iter().collect::<String>();
            return Err(CalcError::InvalidToken {
                token,
                position: self.pos,
            });
        }
        Ok(value)
    }

    fn expr(&mut self) -> Result<Num, CalcError> {
        let mut accumulator = self.term()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(operator @ ('+' | '-')) => {
                    self.bump();
                    let right = self.term()?;
                    accumulator = if operator == '+' {
                        add(accumulator, right)?
                    } else {
                        sub(accumulator, right)?
                    };
                }
                _ => return Ok(accumulator),
            }
        }
    }

    fn term(&mut self) -> Result<Num, CalcError> {
        let mut accumulator = self.unary()?;
        loop {
            self.skip_ws();
            match self.peek() {
                Some(operator @ ('*' | '/' | '%')) => {
                    self.bump();
                    let right = self.unary()?;
                    accumulator = match operator {
                        '*' => mul(accumulator, right)?,
                        '/' => div(accumulator, right)?,
                        _ => rem(accumulator, right)?,
                    };
                }
                _ => return Ok(accumulator),
            }
        }
    }

    fn unary(&mut self) -> Result<Num, CalcError> {
        self.skip_ws();
        if let Some(sign @ ('+' | '-')) = self.peek() {
            self.enter()?;
            self.bump();
            let value = self.unary()?;
            self.leave();
            if sign == '-' {
                neg(value)
            } else {
                Ok(value)
            }
        } else {
            self.power()
        }
    }

    fn power(&mut self) -> Result<Num, CalcError> {
        let base = self.primary()?;
        self.skip_ws();
        if self.peek() == Some('^') {
            self.enter()?;
            self.bump();
            let exponent = self.unary()?;
            self.leave();
            pow(base, exponent)
        } else {
            Ok(base)
        }
    }

    fn primary(&mut self) -> Result<Num, CalcError> {
        self.skip_ws();
        match self.peek() {
            Some('(') => {
                self.enter()?;
                self.bump();
                let value = self.expr()?;
                self.skip_ws();
                if self.bump() != Some(')') {
                    return Err(CalcError::InvalidToken {
                        token: ")".to_owned(),
                        position: self.pos,
                    });
                }
                self.leave();
                Ok(value)
            }
            Some(character) if character.is_ascii_digit() || character == '.' => {
                self.scan_number()
            }
            Some(character) => Err(CalcError::InvalidToken {
                token: character.to_string(),
                position: self.pos,
            }),
            None => Err(CalcError::UnexpectedEnd),
        }
    }

    fn scan_number(&mut self) -> Result<Num, CalcError> {
        let start = self.pos;
        let mut seen_digit = false;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.bump();
            seen_digit = true;
        }
        if self.peek() == Some('.') {
            self.bump();
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
                seen_digit = true;
            }
        }
        let mut float_syntax = false;
        if matches!(self.peek(), Some('e' | 'E')) {
            float_syntax = true;
            self.bump();
            if matches!(self.peek(), Some('+' | '-')) {
                self.bump();
            }
            let exponent_start = self.pos;
            while self.peek().is_some_and(|c| c.is_ascii_digit()) {
                self.bump();
            }
            if self.pos == exponent_start {
                let token: String = self.chars[start..self.pos].iter().collect();
                return Err(CalcError::InvalidToken {
                    token,
                    position: start,
                });
            }
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        if !seen_digit {
            return Err(CalcError::InvalidToken {
                token: text,
                position: start,
            });
        }
        if !float_syntax && !text.contains('.') {
            if let Ok(integer) = text.parse::<i128>() {
                return Ok(Num::Int(integer));
            }
        }
        match text.parse::<f64>() {
            Ok(value) if value.is_finite() => Ok(Num::Float(value)),
            Ok(_) => Err(CalcError::NonFinite),
            Err(_) => Err(CalcError::InvalidToken {
                token: text,
                position: start,
            }),
        }
    }
}

/// Evaluate an arithmetic expression with typed failures for syntax errors,
/// division by zero, non-finite values, over-long input and over-deep nesting.
pub fn eval(expression: &str) -> Result<CalcResult, CalcError> {
    if expression.trim().is_empty() {
        return Err(CalcError::EmptyExpression);
    }
    if expression.len() > MAX_EXPR_LEN {
        return Err(CalcError::ExpressionTooLong {
            length: expression.len(),
            max: MAX_EXPR_LEN,
        });
    }
    let value = Parser::new(expression.trim()).parse()?;
    Ok(CalcResult {
        value: value.as_f64(),
        display: format_num(value),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Family {
    Length,
    Mass,
    Temperature,
    Data,
}

/// Every unit is affine to its family base (metre / gram / byte / Celsius):
/// `base = value * factor + offset`. Temperature uses a non-zero offset, so
/// conversions need no special case. Factor is never zero for a valid unit.
#[derive(Clone, Copy, Debug)]
struct UnitInfo {
    symbol: &'static str,
    family: Family,
    factor: f64,
    offset: f64,
}

use Family::{Data, Length, Mass, Temperature};

const UNITS: &[(&[&str], UnitInfo)] = &[
    (&["m", "meter", "meters", "metre", "metres"], UnitInfo { symbol: "m", family: Length, factor: 1.0, offset: 0.0 }),
    (&["cm", "centimeter", "centimeters", "centimetre", "centimetres"], UnitInfo { symbol: "cm", family: Length, factor: 1e-2, offset: 0.0 }),
    (&["mm", "millimeter", "millimeters", "millimetre", "millimetres"], UnitInfo { symbol: "mm", family: Length, factor: 1e-3, offset: 0.0 }),
    (&["km", "kilometer", "kilometers", "kilometre", "kilometres"], UnitInfo { symbol: "km", family: Length, factor: 1e3, offset: 0.0 }),
    (&["in", "inch", "inches"], UnitInfo { symbol: "in", family: Length, factor: 0.0254, offset: 0.0 }),
    (&["ft", "foot", "feet"], UnitInfo { symbol: "ft", family: Length, factor: 0.3048, offset: 0.0 }),
    (&["mi", "mile", "miles"], UnitInfo { symbol: "mi", family: Length, factor: 1609.344, offset: 0.0 }),
    (&["g", "gram", "grams"], UnitInfo { symbol: "g", family: Mass, factor: 1.0, offset: 0.0 }),
    (&["kg", "kilogram", "kilograms"], UnitInfo { symbol: "kg", family: Mass, factor: 1e3, offset: 0.0 }),
    (&["lb", "lbs", "pound", "pounds"], UnitInfo { symbol: "lb", family: Mass, factor: 453.59237, offset: 0.0 }),
    (&["oz", "ounce", "ounces"], UnitInfo { symbol: "oz", family: Mass, factor: 28.349523125, offset: 0.0 }),
    (&["c", "degc", "celsius", "centigrade"], UnitInfo { symbol: "°C", family: Temperature, factor: 1.0, offset: 0.0 }),
    (&["f", "degf", "fahrenheit"], UnitInfo { symbol: "°F", family: Temperature, factor: 5.0 / 9.0, offset: -160.0 / 9.0 }),
    (&["k", "kelvin", "kelvins"], UnitInfo { symbol: "K", family: Temperature, factor: 1.0, offset: -273.15 }),
    (&["b", "byte", "bytes"], UnitInfo { symbol: "B", family: Data, factor: 1.0, offset: 0.0 }),
    (&["kb", "kilobyte", "kilobytes"], UnitInfo { symbol: "KB", family: Data, factor: 1e3, offset: 0.0 }),
    (&["mb", "megabyte", "megabytes"], UnitInfo { symbol: "MB", family: Data, factor: 1e6, offset: 0.0 }),
    (&["gb", "gigabyte", "gigabytes"], UnitInfo { symbol: "GB", family: Data, factor: 1e9, offset: 0.0 }),
    (&["tb", "terabyte", "terabytes"], UnitInfo { symbol: "TB", family: Data, factor: 1e12, offset: 0.0 }),
    (&["kib", "kibibyte", "kibibytes"], UnitInfo { symbol: "KiB", family: Data, factor: 1024.0, offset: 0.0 }),
    (&["mib", "mebibyte", "mebibytes"], UnitInfo { symbol: "MiB", family: Data, factor: 1_048_576.0, offset: 0.0 }),
    (&["gib", "gibibyte", "gibibytes"], UnitInfo { symbol: "GiB", family: Data, factor: 1_073_741_824.0, offset: 0.0 }),
    (&["tib", "tebibyte", "tebibytes"], UnitInfo { symbol: "TiB", family: Data, factor: 1_099_511_627_776.0, offset: 0.0 }),
];

/// Case-insensitive unit lookup; accepts common aliases, plurals, a trailing
/// period and a leading degree sign (`°C`, `°F`).
fn parse_unit(raw: &str) -> Option<&'static UnitInfo> {
    let trimmed = raw.trim().trim_end_matches('.');
    let trimmed = trimmed.strip_prefix('°').unwrap_or(trimmed);
    let name = trimmed.to_ascii_lowercase();
    UNITS
        .iter()
        .find(|(aliases, _)| aliases.iter().any(|alias| *alias == name))
        .map(|(_, info)| info)
}

/// Parse a standalone literal, rejecting `NaN`, `inf` and malformed input.
fn parse_number_f64(raw: &str) -> Option<f64> {
    let value = raw.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

/// Convert via the shared family base; cross-family requests return `None`.
fn convert_value(value: f64, from: &UnitInfo, to: &UnitInfo) -> Option<f64> {
    if from.family != to.family {
        return None;
    }
    let base = value * from.factor + from.offset;
    let result = (base - to.offset) / to.factor;
    result.is_finite().then_some(result)
}

/// Recognise `<number> <unit> to <unit>` (four whitespace-separated tokens).
/// Binary data units (`KiB`, `MiB`, ...) use powers of 1024; decimal units
/// (`KB`, `MB`, ...) use powers of 1000. Malformed or cross-family input is
/// `None`.
pub fn convert(expr: &str) -> Option<Conversion> {
    let trimmed = expr.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_EXPR_LEN {
        return None;
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() != 4 || !tokens[2].eq_ignore_ascii_case("to") {
        return None;
    }
    let number = parse_number_f64(tokens[0])?;
    let from = parse_unit(tokens[1])?;
    let to = parse_unit(tokens[3])?;
    let value = convert_value(number, from, to)?;
    Some(Conversion {
        value,
        from: from.symbol.to_owned(),
        to: to.symbol.to_owned(),
        display: format!("{} {}", format_f64(value), to.symbol),
    })
}

/// The launcher's inline "calculate" affordance: conversion first (so unit
/// phrases are not misread as arithmetic), then arithmetic. Returns a
/// user-facing answer for math-like queries and `None` otherwise, letting the
/// launcher fall back to ordinary search.
pub fn quick_answer(query: &str) -> Option<String> {
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    if let Some(conversion) = convert(query) {
        return Some(conversion.display);
    }
    eval(query).ok().map(|result| result.display)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(expression: &str) -> f64 {
        eval(expression).unwrap_or_else(|error| panic!("eval({expression:?}): {error}")).value
    }

    fn converted(expression: &str) -> f64 {
        convert(expression)
            .unwrap_or_else(|| panic!("convert({expression:?}) returned None"))
            .value
    }

    fn close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn pin_operator_precedence_and_associativity() {
        assert_eq!(value("2 + 3 * 4"), 14.0);
        assert_eq!(value("10 - 3 - 2"), 5.0);
        assert_eq!(value("2 ^ 3 ^ 2"), 512.0, "exponentiation is right-assoc");
        assert_eq!(value("8 / 4 / 2"), 1.0, "division is left-assoc");
        assert_eq!(value("7 % 4"), 3.0);
    }

    #[test]
    fn pin_parentheses_override_precedence() {
        assert_eq!(value("(2 + 3) * 4"), 20.0);
        assert_eq!(value("(((((1)))))"), 1.0);
        assert_eq!(value("2 * (3 + 4 * (5 - 1))"), 38.0);
        assert!(matches!(eval("(1 + 2"), Err(CalcError::InvalidToken { .. })));
    }

    #[test]
    fn pin_unary_minus_and_exponent_binding() {
        assert_eq!(value("-2 ^ 2"), -4.0, "sign applies after ^");
        assert_eq!(value("(-2) ^ 2"), 4.0);
        assert_eq!(value("2 ^ -2"), 0.25);
        assert_eq!(value("---3"), -3.0);
        assert_eq!(value("- (5 - 8)"), 3.0);
    }

    #[test]
    fn pin_division_and_modulo_by_zero_are_typed_errors() {
        assert_eq!(eval("1 / 0"), Err(CalcError::DivisionByZero));
        assert_eq!(eval("5 % 0"), Err(CalcError::DivisionByZero));
        assert_eq!(eval("1 / (2 - 2)"), Err(CalcError::DivisionByZero));
        assert_eq!(eval("0 ^ -1"), Err(CalcError::DivisionByZero));
    }

    #[test]
    fn pin_deep_nesting_is_rejected() {
        let deep = format!("{}1{}", "(".repeat(100), ")".repeat(100));
        assert!(matches!(eval(&deep), Err(CalcError::NestingTooDeep { .. })));
        assert_eq!(eval("((((1))))").unwrap().value, 1.0);
    }

    #[test]
    fn pin_long_expression_is_rejected() {
        let long = "1+".repeat(1_000);
        assert!(matches!(eval(&long), Err(CalcError::ExpressionTooLong { .. })));
        let moderate = format!("{}1", "1+".repeat(49));
        assert_eq!(eval(&moderate).unwrap().value, 50.0);
    }

    #[test]
    fn pin_length_family_roundtrip() {
        close(converted("1 km to m"), 1000.0);
        close(converted("100 cm to m"), 1.0);
        close(converted("1 in to cm"), 2.54);
        close(converted("1 mi to km"), 1.609344);
        close(converted("3 ft to in"), 36.0);
        let result = convert("1 km to m").unwrap();
        assert_eq!((result.from.as_str(), result.to.as_str()), ("km", "m"));
        assert_eq!(result.display, "1000 m");
    }

    #[test]
    fn pin_mass_family_roundtrip() {
        close(converted("1 kg to g"), 1000.0);
        close(converted("16 oz to lb"), 1.0);
        close(converted("1 lb to kg"), 0.45359237);
        close(converted("1000 g to kg"), 1.0);
    }

    #[test]
    fn pin_temperature_offsets_are_correct() {
        close(converted("100 °C to °F"), 212.0);
        close(converted("32 F to C"), 0.0);
        close(converted("0 C to K"), 273.15);
        close(converted("273.15 K to C"), 0.0);
        close(converted("98.6 F to C"), 37.0);
        assert_ne!(converted("100 C to F"), converted("100 C to K"));
    }

    #[test]
    fn pin_binary_vs_decimal_data_size() {
        close(converted("1 KB to B"), 1_000.0);
        close(converted("1 KiB to B"), 1_024.0);
        close(converted("1 TB to B"), 1e12);
        close(converted("1 TiB to B"), 1_099_511_627_776.0);
        close(converted("1 MiB to KiB"), 1_024.0);
        close(converted("1 MB to KB"), 1_000.0);
        assert!(converted("1 TiB to B") > converted("1 TB to B"));
    }

    #[test]
    fn pin_scientific_notation() {
        close(value("1e3"), 1000.0);
        close(value("2.5e-2"), 0.025);
        close(value("1.2e2 + 3"), 123.0);
        close(converted("1e2 cm to m"), 1.0);
        assert_eq!(eval("1e3").unwrap().display, "1000");
    }

    #[test]
    fn pin_integer_exactness_and_clean_display() {
        let exact = eval("8 / 4").unwrap();
        assert_eq!(exact.value, 2.0);
        assert_eq!(exact.display, "2", "no trailing .0");
        assert_eq!(eval("4.0").unwrap().display, "4");
        assert_eq!(eval("0.1 + 0.2").unwrap().display, "0.3");
    }

    #[test]
    fn pin_greedy_non_math_text_returns_none() {
        assert_eq!(quick_answer("what is the weather"), None);
        assert_eq!(quick_answer("hello world to there"), None);
        assert_eq!(quick_answer("2 + 2 apples"), None);
        assert_eq!(quick_answer(""), None);
        assert_eq!(quick_answer("2 + 2"), Some("4".to_owned()));
        assert_eq!(quick_answer("100 cm to m"), Some("1 m".to_owned()));
    }

    #[test]
    fn pin_nan_and_infinity_are_rejected() {
        for bad in ["NaN", "inf", "infinity", "1e400", "0 / 0", "(-1) ^ 0.5", "1e308 * 10"] {
            assert!(eval(bad).is_err(), "eval({bad:?}) should be an error");
            assert!(convert(&format!("{bad} m to cm")).is_none());
        }
        assert_eq!(eval("   "), Err(CalcError::EmptyExpression));
    }

    #[test]
    fn pin_cross_family_and_malformed_conversions_return_none() {
        assert!(convert("1 m to kg").is_none());
        assert!(convert("1 m to").is_none());
        assert!(convert("1 to m").is_none());
        assert!(convert("about 1 m to cm").is_none());
        assert!(convert("1 furlong to m").is_none());
    }
}
