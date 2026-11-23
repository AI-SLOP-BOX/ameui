//! Pure, dependency-free inline calculation and unit conversion for Ame Command.
//!
//! Compiled by both `examples/palette.rs` and `tests/measurement/req_palette.rs`.
//! No `eval`, no external crates, no I/O: a small recursive-descent parser plus a
//! pinned conversion table. Every input is bounded and rejected unless it is
//! unambiguous arithmetic or a recognised `<amount> <unit> to <unit>` phrase.

/// One inline answer: the exact query plus the human-readable result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalcResult {
    pub expression: String,
    pub value: String,
}

/// Guard rails: a palette query must stay tiny and never recurse without bound.
const MAX_EXPR_LEN: usize = 64;
const MAX_DEPTH: u32 = 16;

/// Honest, static approximations (NOT live FX): 1 USD ~= 148 JPY,
/// 1 EUR ~= 1.08 USD, 1 GBP ~= 1.27 USD. Length/time/data use exact definitions.
const JPY_PER_USD: f64 = 148.0;
const EUR_PER_USD: f64 = 1.08;
const GBP_PER_USD: f64 = 1.27;

/// Evaluate a query as arithmetic or a unit conversion. `None` means "not a
/// calculation" — an ordinary search is left untouched. Divide-by-zero,
/// unbalanced parentheses, unknown units and unsafe characters all return None.
pub fn evaluate(query: &str) -> Option<CalcResult> {
    let expression = query.trim();
    if expression.is_empty()
        || expression.len() > MAX_EXPR_LEN
        || expression.chars().any(char::is_control)
    {
        return None;
    }
    let value = convert_expression(expression).or_else(|| arithmetic(expression))?;
    Some(CalcResult { expression: expression.to_owned(), value })
}

/// Thin wrapper for callers that only need the answer text.
#[allow(dead_code)] // convenient pure-pin API; evaluate() is the workhorse
pub fn display_value(expression: &str) -> Option<String> {
    evaluate(expression).map(|result| result.value)
}

/// Round to at most six decimals, trim trailing zeroes, and never emit
/// scientific notation for otherwise ordinary magnitudes ("1e3" avoided).
fn format_number(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
    if !rounded.is_finite() || rounded == 0.0 {
        return Some("0".to_owned());
    }
    let text = format!("{rounded:.6}");
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "-0" {
        Some("0".to_owned())
    } else {
        Some(trimmed.to_owned())
    }
}

// ---------------------------------------------------------------------------
// Arithmetic: recursive descent, no eval. `+ - * / ( ) . %` and spaces only.
// ---------------------------------------------------------------------------

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: u32,
}

impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self {
        Self { bytes: input.as_bytes(), pos: 0, depth: 0 }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn eat(&mut self, byte: u8) -> bool {
        if self.peek() == Some(byte) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn skip_spaces(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }

    fn enter(&mut self) -> Option<()> {
        self.depth = self.depth.checked_add(1)?;
        (self.depth <= MAX_DEPTH).then_some(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    fn expr(&mut self) -> Option<f64> {
        self.enter()?;
        let result = (|| {
            self.skip_spaces();
            let mut value = self.term()?;
            loop {
                self.skip_spaces();
                match self.peek() {
                    Some(b'+') => {
                        self.pos += 1;
                        value += self.term()?;
                    }
                    Some(b'-') => {
                        self.pos += 1;
                        value -= self.term()?;
                    }
                    _ => break,
                }
            }
            value.is_finite().then_some(value)
        })();
        self.leave();
        result
    }

    fn term(&mut self) -> Option<f64> {
        self.skip_spaces();
        let mut value = self.factor()?;
        loop {
            self.skip_spaces();
            match self.peek() {
                Some(b'*') => {
                    self.pos += 1;
                    value *= self.factor()?;
                }
                Some(b'/') => {
                    self.pos += 1;
                    let divisor = self.factor()?;
                    if divisor == 0.0 {
                        return None; // honest refusal, never "∞" or NaN
                    }
                    value /= divisor;
                }
                _ => break,
            }
        }
        value.is_finite().then_some(value)
    }

    fn factor(&mut self) -> Option<f64> {
        self.enter()?;
        let result = (|| {
            self.skip_spaces();
            match self.peek()? {
                b'+' => {
                    self.pos += 1;
                    self.factor()
                }
                b'-' => {
                    self.pos += 1;
                    self.factor().map(|value| -value)
                }
                _ => self.primary(),
            }
        })();
        self.leave();
        result
    }

    fn primary(&mut self) -> Option<f64> {
        self.skip_spaces();
        let mut value = if self.eat(b'(') {
            let inner = self.expr()?;
            self.skip_spaces();
            if !self.eat(b')') {
                return None;
            }
            inner
        } else {
            self.number()?
        };
        self.skip_spaces();
        if self.eat(b'%') {
            value /= 100.0;
        }
        value.is_finite().then_some(value)
    }

    fn number(&mut self) -> Option<f64> {
        let start = self.pos;
        let mut dots = 0;
        while let Some(byte) = self.peek() {
            if byte.is_ascii_digit() {
                self.pos += 1;
            } else if byte == b'.' {
                dots += 1;
                if dots > 1 {
                    return None;
                }
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        let value: f64 = text.parse().ok()?;
        value.is_finite().then_some(value)
    }
}

fn arithmetic(input: &str) -> Option<String> {
    if !input.bytes().all(|byte| {
        byte.is_ascii_digit()
            || matches!(byte, b'+' | b'-' | b'*' | b'/' | b'(' | b')' | b'.' | b'%' | b' ' | b'\t')
    }) {
        return None;
    }
    // A bare number ("42") or a plain word is a search, not a calculation.
    if !input.bytes().any(|byte| matches!(byte, b'+' | b'-' | b'*' | b'/' | b'%')) {
        return None;
    }
    let mut parser = Parser::new(input);
    let value = parser.expr()?;
    parser.skip_spaces();
    if parser.pos != parser.bytes.len() {
        return None; // leftover junk: ambiguous, not a calc
    }
    format_number(value)
}

// ---------------------------------------------------------------------------
// Unit conversion: `<amount> <unit> to <unit>`. Conversions go through a base
// unit; temperature is handled explicitly because it has an affine offset.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Currency,
    Length,
    Temperature,
    Time,
    Data,
}

fn unit(name: &str) -> Option<(Kind, &'static str)> {
    let key = name.to_ascii_lowercase();
    Some(match key.as_str() {
        "usd" | "dollar" | "dollars" => (Kind::Currency, "USD"),
        "jpy" | "yen" => (Kind::Currency, "JPY"),
        "eur" | "euro" | "euros" => (Kind::Currency, "EUR"),
        "gbp" | "pound" | "pounds" => (Kind::Currency, "GBP"),
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => (Kind::Length, "km"),
        "m" | "meter" | "meters" | "metre" | "metres" => (Kind::Length, "m"),
        "cm" | "centimeter" | "centimeters" => (Kind::Length, "cm"),
        "mi" | "mile" | "miles" => (Kind::Length, "mi"),
        "ft" | "foot" | "feet" => (Kind::Length, "ft"),
        "in" | "inch" | "inches" => (Kind::Length, "in"),
        "c" | "celsius" | "centigrade" => (Kind::Temperature, "C"),
        "f" | "fahrenheit" => (Kind::Temperature, "F"),
        "k" | "kelvin" => (Kind::Temperature, "K"),
        "s" | "sec" | "second" | "seconds" => (Kind::Time, "s"),
        "min" | "minute" | "minutes" => (Kind::Time, "min"),
        "h" | "hr" | "hour" | "hours" => (Kind::Time, "h"),
        "d" | "day" | "days" => (Kind::Time, "d"),
        "b" | "byte" | "bytes" => (Kind::Data, "B"),
        "kb" | "kilobyte" | "kilobytes" => (Kind::Data, "KB"),
        "mb" | "megabyte" | "megabytes" => (Kind::Data, "MB"),
        "gb" | "gigabyte" | "gigabytes" => (Kind::Data, "GB"),
        "tb" | "terabyte" | "terabytes" => (Kind::Data, "TB"),
        _ => return None,
    })
}

/// Value of one unit expressed in the kind's base (USD / metre / second / byte).
fn base_rate(kind: Kind, code: &str) -> f64 {
    match (kind, code) {
        (Kind::Currency, "USD") => 1.0,
        (Kind::Currency, "JPY") => 1.0 / JPY_PER_USD,
        (Kind::Currency, "EUR") => EUR_PER_USD,
        (Kind::Currency, "GBP") => GBP_PER_USD,
        (Kind::Length, "m") => 1.0,
        (Kind::Length, "km") => 1000.0,
        (Kind::Length, "cm") => 0.01,
        (Kind::Length, "mi") => 1609.344,
        (Kind::Length, "ft") => 0.3048,
        (Kind::Length, "in") => 0.0254,
        (Kind::Time, "s") => 1.0,
        (Kind::Time, "min") => 60.0,
        (Kind::Time, "h") => 3600.0,
        (Kind::Time, "d") => 86400.0,
        (Kind::Data, "B") => 1.0,
        (Kind::Data, "KB") => 1024.0,
        (Kind::Data, "MB") => 1024.0 * 1024.0,
        (Kind::Data, "GB") => 1024.0 * 1024.0 * 1024.0,
        (Kind::Data, "TB") => 1024.0_f64.powi(4),
        _ => 1.0, // temperature is handled by convert_value
    }
}

fn convert_value(amount: f64, from: (Kind, &'static str), to: (Kind, &'static str)) -> Option<f64> {
    if from.0 != to.0 {
        return None; // never mix length with data, etc.
    }
    let value = if from.0 == Kind::Temperature {
        let celsius = match from.1 {
            "C" => amount,
            "F" => (amount - 32.0) * 5.0 / 9.0,
            "K" => amount - 273.15,
            _ => return None,
        };
        match to.1 {
            "C" => celsius,
            "F" => celsius * 9.0 / 5.0 + 32.0,
            "K" => celsius + 273.15,
            _ => return None,
        }
    } else {
        amount * base_rate(from.0, from.1) / base_rate(to.0, to.1)
    };
    value.is_finite().then_some(value)
}

fn convert_expression(input: &str) -> Option<String> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    if tokens.len() != 4 || !tokens[2].eq_ignore_ascii_case("to") {
        return None;
    }
    let amount: f64 = tokens[0].parse().ok()?;
    if !amount.is_finite() {
        return None;
    }
    let from = unit(tokens[1])?;
    let to = unit(tokens[3])?;
    format_number(convert_value(amount, from, to)?)
}
