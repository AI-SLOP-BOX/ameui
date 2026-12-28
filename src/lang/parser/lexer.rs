use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum TokenKind {
    Ident(String),
    Int(i64),
    Float(f64),
    String(String),
    Symbol(char),
    PlusEqual,
    Coalesce,
    Logical(LogicalOp),
    Compare(CompareOp),
    Not,
    Eof,
}

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub(super) kind: TokenKind,
    pub(super) line: usize,
    pub(super) column: usize,
    pub(super) utf16_column: usize,
}

pub(super) struct Lexer<'a> {
    source_name: &'a str,
    source: &'a str,
    bytes: &'a [u8],
    offset: usize,
    line: usize,
    column: usize,
    utf16_column: usize,
}

impl<'a> Lexer<'a> {
    pub(super) fn new(source_name: &'a str, source: &'a str) -> Self {
        let offset = if source.starts_with('\u{FEFF}') { 3 } else { 0 };
        Self {
            source_name,
            source,
            bytes: source.as_bytes(),
            offset,
            line: 1,
            column: 1,
            utf16_column: 1,
        }
    }

    pub(super) fn lex(mut self) -> Result<Vec<Token>, Diagnostic> {
        let mut tokens = Vec::new();
        while self.offset < self.bytes.len() {
            let byte = self.bytes[self.offset];
            if byte.is_ascii_whitespace() {
                self.advance_byte();
                continue;
            }
            if byte == b'/' && self.peek_byte(1) == Some(b'/') {
                while self.offset < self.bytes.len() && self.bytes[self.offset] != b'\n' {
                    self.advance_byte();
                }
                continue;
            }
            let (line, column, utf16_column) = (self.line, self.column, self.utf16_column);
            let kind = if byte == b'"' {
                TokenKind::String(self.string_literal(line, column)?)
            } else if byte == b'-'
                && self.peek_byte(1).is_some_and(|b| b.is_ascii_digit())
                && !matches!(
                    tokens.last().map(|t: &Token| &t.kind),
                    Some(
                        TokenKind::Int(_)
                            | TokenKind::Float(_)
                            | TokenKind::Ident(_)
                            | TokenKind::String(_)
                            | TokenKind::Symbol(')' | ']')
                    )
                )
            {
                let start = self.offset;
                self.advance_byte();
                self.consume_digits();
                if self.bytes.get(self.offset) == Some(&b'.')
                    && self
                        .bytes
                        .get(self.offset + 1)
                        .is_some_and(u8::is_ascii_digit)
                {
                    self.advance_byte();
                    self.consume_digits();
                    let value = self.source[start..self.offset]
                        .parse::<f64>()
                        .map_err(|_| {
                            self.error(line, column, "invalid floating-point literal".to_owned())
                        })?;
                    if !value.is_finite() {
                        return Err(self.error(
                            line,
                            column,
                            "floating-point literal must be finite".to_owned(),
                        ));
                    }
                    TokenKind::Float(value)
                } else {
                    let integer = self.source[start..self.offset]
                        .parse::<i64>()
                        .map_err(|_| {
                            self.error(line, column, "integer literal is out of range".to_owned())
                        })?;
                    TokenKind::Int(integer)
                }
            } else if byte.is_ascii_digit() {
                let start = self.offset;
                self.consume_digits();
                if self.bytes.get(self.offset) == Some(&b'.')
                    && self
                        .bytes
                        .get(self.offset + 1)
                        .is_some_and(u8::is_ascii_digit)
                {
                    self.advance_byte();
                    self.consume_digits();
                    let value = self.source[start..self.offset]
                        .parse::<f64>()
                        .map_err(|_| {
                            self.error(line, column, "invalid floating-point literal".to_owned())
                        })?;
                    if !value.is_finite() {
                        return Err(self.error(
                            line,
                            column,
                            "floating-point literal must be finite".to_owned(),
                        ));
                    }
                    TokenKind::Float(value)
                } else {
                    let integer = self.source[start..self.offset]
                        .parse::<i64>()
                        .map_err(|_| {
                            self.error(line, column, "integer literal is out of range".to_owned())
                        })?;
                    TokenKind::Int(integer)
                }
            } else if byte == b'_' || byte.is_ascii_alphabetic() {
                TokenKind::Ident(self.identifier())
            } else if byte == b'+' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::PlusEqual
            } else if byte == b'?' && self.peek_byte(1) == Some(b'?') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Coalesce
            } else if byte == b'=' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::Equal)
            } else if byte == b'!' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::NotEqual)
            } else if byte == b'<' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::LessEqual)
            } else if byte == b'>' && self.peek_byte(1) == Some(b'=') {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Compare(CompareOp::GreaterEqual)
            } else if byte == b'<' || byte == b'>' {
                self.advance_byte();
                TokenKind::Compare(if byte == b'<' {
                    CompareOp::Less
                } else {
                    CompareOp::Greater
                })
            } else if (byte == b'&' || byte == b'|') && self.peek_byte(1) == Some(byte) {
                self.advance_byte();
                self.advance_byte();
                TokenKind::Logical(if byte == b'&' {
                    LogicalOp::And
                } else {
                    LogicalOp::Or
                })
            } else if byte == b'!' {
                self.advance_byte();
                TokenKind::Not
            } else if b"{}[]():,=+;.-<>*/%?".contains(&byte) {
                self.advance_byte();
                TokenKind::Symbol(byte as char)
            } else {
                let unexpected = self.source[self.offset..]
                    .chars()
                    .next()
                    .unwrap_or(char::REPLACEMENT_CHARACTER);
                return Err(self.error(
                    line,
                    column,
                    format!("unexpected character `{unexpected}`"),
                ));
            };
            tokens.push(Token {
                kind,
                line,
                column,
                utf16_column,
            });
        }
        tokens.push(Token {
            kind: TokenKind::Eof,
            line: self.line,
            column: self.column,
            utf16_column: self.utf16_column,
        });
        let _ = self.source;
        Ok(tokens)
    }

    fn consume_digits(&mut self) {
        while self.offset < self.bytes.len() && self.bytes[self.offset].is_ascii_digit() {
            self.advance_byte();
        }
    }

    fn identifier(&mut self) -> String {
        let start = self.offset;
        while self.offset < self.bytes.len()
            && (self.bytes[self.offset] == b'_' || self.bytes[self.offset].is_ascii_alphanumeric())
        {
            self.advance_byte();
        }
        self.source[start..self.offset].to_owned()
    }

    fn string_literal(&mut self, line: usize, column: usize) -> Result<String, Diagnostic> {
        self.advance_byte();
        let mut output = String::new();
        while self.offset < self.bytes.len() {
            let Some(ch) = self.source[self.offset..].chars().next() else {
                return Err(self.error(
                    line,
                    column,
                    "invalid source position while reading a string literal".to_owned(),
                ));
            };
            match ch {
                '"' => {
                    self.advance_char(ch);
                    return Ok(output);
                }
                '\\' => {
                    self.advance_char(ch);
                    let Some(escaped) = self.source[self.offset..].chars().next() else {
                        return Err(self.error(
                            line,
                            column,
                            "unterminated string escape".to_owned(),
                        ));
                    };
                    self.advance_char(escaped);
                    output.push(match escaped {
                        'n' => '\n',
                        'r' => '\r',
                        't' => '\t',
                        '"' => '"',
                        '\\' => '\\',
                        _ => {
                            return Err(self.error(
                                line,
                                column,
                                format!("unsupported escape `\\{escaped}`"),
                            ));
                        }
                    });
                }
                '\n' => {
                    return Err(self.error(line, column, "newline in string literal".to_owned()));
                }
                _ => {
                    output.push(ch);
                    self.advance_char(ch);
                }
            }
        }
        Err(self.error(line, column, "unterminated string literal".to_owned()))
    }

    fn peek_byte(&self, distance: usize) -> Option<u8> {
        self.bytes.get(self.offset + distance).copied()
    }

    fn advance_byte(&mut self) {
        let byte = self.bytes[self.offset];
        self.offset += 1;
        if byte == b'\n' {
            self.line += 1;
            self.column = 1;
            self.utf16_column = 1;
        } else {
            self.column += 1;
            self.utf16_column += 1;
        }
    }

    fn advance_char(&mut self, ch: char) {
        self.offset += ch.len_utf8();
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
            self.utf16_column = 1;
        } else {
            self.column += 1;
            self.utf16_column += if (ch as u32) > 0xFFFF { 2 } else { 1 };
        }
    }

    fn error(&self, line: usize, column: usize, message: String) -> Diagnostic {
        Diagnostic {
            source: self.source_name.to_owned(),
            line,
            column,
            message,
            related: Vec::new(),
        }
    }
}
