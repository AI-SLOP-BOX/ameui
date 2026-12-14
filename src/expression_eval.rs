//! Sandboxed arithmetic & helper-function expression evaluator (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::HashMap;

/// Evaluates an arithmetic expression with `+`, `-`, `*`, `/`, `%`, parentheses,
/// named variables, and `min`/`max`/`clamp`/`lerp` calls.
pub fn eval_expression(expr: &str, vars: &HashMap<&str, f64>) -> Result<f64, String> {
    let mut p = Parser {
        bytes: expr.as_bytes(),
        pos: 0,
        vars,
    };
    let val = p.parse_expr()?;
    p.skip_ws();
    if p.pos < p.bytes.len() {
        return Err(format!("unexpected trailing input at byte {}", p.pos));
    }
    if !val.is_finite() {
        return Err("expression evaluated to non-finite value".into());
    }
    Ok(val)
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
    vars: &'a HashMap<&'a str, f64>,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_expr(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_term()?;
        while let Some(op @ (b'+' | b'-')) = self.peek() {
            self.pos += 1;
            let rhs = self.parse_term()?;
            lhs = if op == b'+' { lhs + rhs } else { lhs - rhs };
        }
        Ok(lhs)
    }

    fn parse_term(&mut self) -> Result<f64, String> {
        let mut lhs = self.parse_unary()?;
        while let Some(op @ (b'*' | b'/' | b'%')) = self.peek() {
            self.pos += 1;
            let rhs = self.parse_unary()?;
            lhs = match op {
                b'*' => lhs * rhs,
                b'/' => {
                    if rhs == 0.0 {
                        return Err("division by zero".into());
                    }
                    lhs / rhs
                }
                _ => {
                    if rhs == 0.0 {
                        return Err("modulo by zero".into());
                    }
                    lhs % rhs
                }
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'-') => {
                self.pos += 1;
                Ok(-self.parse_unary()?)
            }
            Some(b'+') => {
                self.pos += 1;
                self.parse_unary()
            }
            _ => self.parse_primary(),
        }
    }

    fn parse_primary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(b'(') => {
                self.pos += 1;
                let v = self.parse_expr()?;
                if self.peek() != Some(b')') {
                    return Err("missing closing ')'".into());
                }
                self.pos += 1;
                Ok(v)
            }
            Some(b) if b.is_ascii_digit() || b == b'.' => self.parse_number(),
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => self.parse_ident_or_call(),
            _ => Err(format!("unexpected token at byte {}", self.pos)),
        }
    }

    fn parse_number(&mut self) -> Result<f64, String> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_digit() || self.bytes[self.pos] == b'.')
        {
            self.pos += 1;
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "invalid utf8")?;
        s.parse::<f64>().map_err(|_| format!("invalid number '{s}'"))
    }

    fn parse_ident_or_call(&mut self) -> Result<f64, String> {
        let start = self.pos;
        while self.pos < self.bytes.len()
            && (self.bytes[self.pos].is_ascii_alphanumeric() || self.bytes[self.pos] == b'_')
        {
            self.pos += 1;
        }
        let name = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "invalid utf8")?;
        if self.peek() == Some(b'(') {
            self.pos += 1;
            let mut args = Vec::new();
            if self.peek() != Some(b')') {
                loop {
                    args.push(self.parse_expr()?);
                    if self.peek() == Some(b',') {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
            }
            if self.peek() != Some(b')') {
                return Err(format!("missing ')' in call to {name}"));
            }
            self.pos += 1;
            return match (name, args.as_slice()) {
                ("min", [a, b]) => Ok(a.min(*b)),
                ("max", [a, b]) => Ok(a.max(*b)),
                ("clamp", [v, lo, hi]) => Ok(v.clamp(*lo, *hi)),
                ("lerp", [a, b, t]) => Ok(a + (b - a) * t),
                _ => Err(format!("unknown function or arity: {name}")),
            };
        }
        self.vars
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown variable '{name}'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expression_eval_handles_precedence_vars_and_builtins() {
        let mut vars = HashMap::new();
        vars.insert("width", 120.0);
        let res = eval_expression("clamp(width * 2 + 10, 0, 240)", &vars).unwrap();
        assert!((res - 240.0).abs() < 1e-6);
        assert!(eval_expression("1 / 0", &vars).is_err());
    }
}
