//! Clipboard-history model for the daily-usable launcher: a bounded,
//! most-recent-first list of clipboard snapshots with redaction, pinning,
//! repaste promotion, ranking, dependency-free JSON and merging. It never
//! touches the OS clipboard: [`ClipboardBackend`] is the host seam,
//! [`MockClipboardBackend`] the test double, [`capture_into`] the write path,
//! and [`as_commands`] maps entries onto [`Command`] records.
//! # HONEST SCOPE / RESIDUAL
//! * No OS clipboard wiring: a host implements [`ClipboardBackend`] and calls
//!   [`capture_into`] itself; no hotkey/watcher. `ame-paste` in [`as_commands`]
//!   is a *placeholder* in the command's subtitle/keywords; the host maps
//!   `ActionKind::Custom` to a real action. Nothing here executes a program.
//! * The cap is soft for pins: eviction drops the oldest unpinned entry only.
//! * JSON is a minimal reader/emitter for this schema; unknown fields ignored,
//!   malformed input errors.
//! * No clocks, filesystem, threads or async. `now_ms` is caller-supplied;
//!   saturating arithmetic throughout; search is ASCII-case-folding only.
//!   Redacted text is never retained, so distinct secrets look identical.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use crate::launcher_model::{ActionKind, Command};

pub const DEFAULT_CAP: usize = 50;
pub const REDACTED_PLACEHOLDER: &str = "[redacted]";
pub const PASTE_PROGRAM: &str = "ame-paste";
pub const SCORE_PINNED: i32 = 100_000;
pub const SCORE_EXACT: i32 = 5_000;
pub const SCORE_PREFIX: i32 = 4_000;
pub const SCORE_SUBSTRING: i32 = 3_000;
pub const SCORE_FUZZY: i32 = 2_000;
pub const SCORE_PREVIEW: i32 = 1_000;
pub const RECENT_BOOST: i32 = 64;
const MAX_PREVIEW_CHARS: usize = 80;
const MAX_JSON_ENTRIES: usize = 10_000;

/// A decode or restore failure for [`ClipboardHistory::from_json`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardError(String);
impl ClipboardError {
    fn new(message: impl Into<String>) -> Self { Self(message.into()) }
}
impl std::fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.0) }
}
impl std::error::Error for ClipboardError {}
fn err(message: impl Into<String>) -> ClipboardError { ClipboardError::new(message) }

/// True when `text` looks like a credential and must not be retained.
///
/// Matches credential keywords (word-boundary aware for `key`) and long
/// unbroken hex/base64 runs. Deliberately over-approximates: a false positive
/// only loses an entry, a false negative leaks a secret.
pub fn is_redacted(text: &str) -> bool {
    if has_long_secret_run(text) { return true; }
    let lower = text.to_ascii_lowercase();
    for word in ["password", "passwd", "passphrase", "token", "secret", "credential",
                 "api_key", "apikey", "private_key", "privatekey", "authorization", "bearer"] {
        if lower.contains(word) { return true; }
    }
    contains_word(&lower, "key")
}

fn contains_word(lower: &str, word: &str) -> bool {
    let bytes = lower.as_bytes();
    let needle = word.as_bytes();
    if needle.is_empty() || bytes.len() < needle.len() { return false; }
    for start in 0..=bytes.len() - needle.len() {
        if &bytes[start..start + needle.len()] != needle { continue; }
        let before = start.checked_sub(1).and_then(|i| bytes.get(i)).copied();
        let after = bytes.get(start + needle.len()).copied();
        if !before.is_some_and(|b| b.is_ascii_alphanumeric())
            && !after.is_some_and(|b| b.is_ascii_alphanumeric()) { return true; }
    }
    false
}

fn has_long_secret_run(text: &str) -> bool {
    for token in text.split(|ch: char| {
        !(ch.is_ascii_alphanumeric() || ch == '+' || ch == '/' || ch == '=' || ch == '_' || ch == '-')
    }) {
        let token = token.trim_matches(|ch| ch == '=' || ch == '-' || ch == '_');
        let bytes = token.as_bytes();
        if bytes.len() >= 32 && bytes.iter().all(u8::is_ascii_hexdigit) { return true; }
        if bytes.len() >= 40
            && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/' || *b == b'=')
            && bytes.iter().any(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) { return true; }
    }
    false
}

fn make_preview(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    let mut out = String::new();
    for (index, ch) in line.chars().enumerate() {
        if index >= MAX_PREVIEW_CHARS { out.push('…'); break; }
        out.push(ch);
    }
    if out.is_empty() { "(empty)".to_owned() } else { out }
}

fn is_subsequence(haystack: &str, needle: &str) -> bool {
    let mut chars = haystack.chars();
    needle.chars().all(|wanted| chars.any(|c| c == wanted))
}

/// One retained snapshot. Redacted entries have empty `text` and a `preview`
/// equal to [`REDACTED_PLACEHOLDER`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub id: u64,
    pub text: String,
    pub copied_at_ms: u64,
    pub pinned: bool,
    pub preview: String,
}
impl ClipboardEntry {
    pub fn is_redacted(&self) -> bool { self.preview == REDACTED_PLACEHOLDER }
    pub fn display_text(&self) -> &str {
        if self.is_redacted() { REDACTED_PLACEHOLDER } else { &self.text }
    }
}

/// A [`ClipboardEntry`] with the score it earned in a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedClipboardEntry {
    pub entry: ClipboardEntry,
    pub score: i32,
}
impl RankedClipboardEntry {
    pub fn id(&self) -> u64 { self.entry.id }
}

/// Bounded clipboard history, most-recent-first. Pinning promotes an entry and
/// protects it from cap eviction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardHistory {
    entries: Vec<ClipboardEntry>,
    cap: usize,
    next_id: u64,
}
impl Default for ClipboardHistory {
    fn default() -> Self { Self::with_cap(DEFAULT_CAP) }
}
impl ClipboardHistory {
    pub fn new() -> Self { Self::default() }
    /// Empty history with an explicit cap. A cap of `0` retains only pins.
    pub fn with_cap(cap: usize) -> Self { Self { entries: Vec::new(), cap, next_id: 1 } }
    pub fn cap(&self) -> usize { self.cap }
    pub fn set_cap(&mut self, cap: usize) { self.cap = cap; self.evict(); }
    pub fn recents(&self) -> &[ClipboardEntry] { &self.entries }
    pub fn entries(&self) -> &[ClipboardEntry] { &self.entries }
    pub fn len(&self) -> usize { self.entries.len() }
    pub fn is_empty(&self) -> bool { self.entries.is_empty() }
    pub fn get(&self, id: u64) -> Option<&ClipboardEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }
    pub fn clear(&mut self) { self.entries.clear(); }

    /// Record `text` and return its entry id. Identical non-redacted text is
    /// promoted to the front with a refreshed timestamp (repaste de-dupe).
    /// Redacted text is never stored verbatim and is never de-duplicated.
    pub fn push(&mut self, text: &str, now_ms: u64) -> u64 {
        let redacted = is_redacted(text);
        if !redacted {
            if let Some(position) = self.entries.iter().position(|entry| entry.text == text) {
                let mut entry = self.entries.remove(position);
                entry.copied_at_ms = now_ms;
                entry.preview = make_preview(text);
                let id = entry.id;
                self.entries.insert(0, entry);
                self.evict();
                return id;
            }
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.entries.insert(0, ClipboardEntry {
            id,
            text: if redacted { String::new() } else { text.to_owned() },
            copied_at_ms: now_ms,
            pinned: false,
            preview: if redacted { REDACTED_PLACEHOLDER.to_owned() } else { make_preview(text) },
        });
        self.evict();
        id
    }

    /// Pin and promote to the front; `false` only when no id matches.
    pub fn pin(&mut self, id: u64) -> bool {
        let Some(position) = self.entries.iter().position(|entry| entry.id == id) else { return false; };
        let mut entry = self.entries.remove(position);
        entry.pinned = true;
        self.entries.insert(0, entry);
        true
    }

    /// Unpin in place; returns whether the id existed.
    pub fn unpin(&mut self, id: u64) -> bool {
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else { return false; };
        entry.pinned = false;
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let Some(position) = self.entries.iter().position(|entry| entry.id == id) else { return false; };
        self.entries.remove(position);
        true
    }

    /// Remove all unpinned entries, returning how many were removed.
    pub fn clear_unpinned(&mut self) -> usize {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.pinned);
        before - self.entries.len()
    }

    fn evict(&mut self) {
        while self.entries.len() > self.cap {
            match self.entries.iter().rposition(|entry| !entry.pinned) {
                Some(victim) => { self.entries.remove(victim); }
                None => break,
            }
        }
    }

    /// Rank entries for `query`, best first. Pinned outranks unpinned; within a
    /// group, match strength then recency decide. An empty query returns all
    /// entries in pinned-first recency order.
    pub fn search(&self, query: &str) -> Vec<RankedClipboardEntry> {
        let needle = query.trim().to_ascii_lowercase();
        let mut scored: Vec<(usize, i32)> = Vec::with_capacity(self.entries.len());
        for (index, entry) in self.entries.iter().enumerate() {
            let score = if needle.is_empty() {
                let pin = if entry.pinned { SCORE_PINNED } else { 0 };
                pin.saturating_add((self.entries.len() - index) as i32)
            } else {
                let text = entry.text.to_ascii_lowercase();
                let preview = entry.preview.to_ascii_lowercase();
                let mut base = if text == needle {
                    SCORE_EXACT
                } else if text.starts_with(&needle) {
                    SCORE_PREFIX
                } else if text.contains(&needle) {
                    SCORE_SUBSTRING
                } else if is_subsequence(&text, &needle) {
                    SCORE_FUZZY
                } else if preview.contains(&needle) {
                    SCORE_PREVIEW
                } else {
                    continue;
                };
                if entry.pinned { base = base.saturating_add(SCORE_PINNED); }
                base.saturating_add(RECENT_BOOST.saturating_sub(index as i32).max(0))
            };
            scored.push((index, score));
        }
        scored.sort_by(|l, r| r.1.cmp(&l.1).then(l.0.cmp(&r.0)));
        scored.into_iter().map(|(index, score)| RankedClipboardEntry {
            entry: self.entries[index].clone(), score,
        }).collect()
    }

    /// Import entries from `other`, de-duplicating by text and preserving pins
    /// and timestamps. Ids are reassigned to stay unique in `self`. Returns the
    /// number imported (before cap eviction).
    pub fn merge(&mut self, other: &ClipboardHistory) -> usize {
        if other.entries.is_empty() { return 0; }
        let mut seen: HashSet<String> = self.entries.iter()
            .filter(|entry| !entry.is_redacted())
            .map(|entry| entry.text.clone()).collect();
        let mut additions: Vec<(Option<String>, u64, bool)> = Vec::new();
        for entry in other.entries.iter().rev() {
            if entry.is_redacted() {
                additions.push((None, entry.copied_at_ms, entry.pinned));
            } else if seen.insert(entry.text.clone()) {
                additions.push((Some(entry.text.clone()), entry.copied_at_ms, entry.pinned));
            }
        }
        let mut added = 0usize;
        for (text, copied_at_ms, pinned) in additions {
            let id = match text {
                Some(text) => self.push(&text, copied_at_ms),
                None => {
                    let id = self.next_id;
                    self.next_id = self.next_id.saturating_add(1);
                    self.entries.insert(0, ClipboardEntry {
                        id, text: String::new(), copied_at_ms,
                        pinned: false, preview: REDACTED_PLACEHOLDER.to_owned(),
                    });
                    self.evict();
                    id
                }
            };
            if pinned { self.pin(id); }
            added = added.saturating_add(1);
        }
        added
    }

    /// Map pinned entries first, then recents, onto paste commands capped at
    /// `max`. Each carries `ActionKind::Custom` and advertises [`PASTE_PROGRAM`]
    /// as a placeholder in its subtitle and keywords.
    pub fn as_commands(&self, max: usize) -> Vec<Command> {
        if max == 0 { return Vec::new(); }
        let mut ordered: Vec<&ClipboardEntry> = self.entries.iter().collect();
        ordered.sort_by(|l, r| r.pinned.cmp(&l.pinned));
        ordered.into_iter().take(max).map(|entry| {
            let subtitle = if entry.pinned { format!("{PASTE_PROGRAM} · pinned") }
                           else { PASTE_PROGRAM.to_owned() };
            Command::new(format!("clipboard-{}", entry.id), entry.preview.clone())
                .subtitle(subtitle)
                .category("Clipboard")
                .keywords(["clipboard", "paste", "history", PASTE_PROGRAM])
                .icon('📋')
                .action(ActionKind::Custom)
                .weight(if entry.pinned { 8 } else { 0 })
        }).collect()
    }

    /// Serialize to compact JSON. Redacted entries omit the `text` key.
    pub fn to_json(&self) -> String {
        let mut out = String::from("{\"version\":1,\"cap\":");
        out.push_str(&self.cap.to_string());
        out.push_str(",\"next_id\":");
        out.push_str(&self.next_id.to_string());
        out.push_str(",\"entries\":[");
        for (index, entry) in self.entries.iter().enumerate() {
            if index > 0 { out.push(','); }
            out.push_str("{\"id\":");
            out.push_str(&entry.id.to_string());
            if !entry.is_redacted() { out.push_str(",\"text\":"); push_json_string(&mut out, &entry.text); }
            out.push_str(",\"copied_at_ms\":");
            out.push_str(&entry.copied_at_ms.to_string());
            out.push_str(",\"pinned\":");
            out.push_str(if entry.pinned { "true" } else { "false" });
            out.push_str(",\"preview\":");
            push_json_string(&mut out, &entry.preview);
            out.push('}');
        }
        out.push_str("]}");
        out
    }
    pub fn from_json(text: &str) -> Result<Self, ClipboardError> {
        Self::from_json_with_cap(text, DEFAULT_CAP)
    }
    /// Parse with an explicit cap. Accepts the object form from [`Self::to_json`]
    /// or a bare array of entries.
    pub fn from_json_with_cap(text: &str, cap: usize) -> Result<Self, ClipboardError> {
        let root = Parser::new(text).parse()?;
        let items: &[Json] = match &root {
            Json::Array(items) => items,
            Json::Object(_) => match root.get("entries") {
                Some(Json::Array(items)) => items,
                _ => return Err(err("clipboard JSON object has no `entries` array")),
            },
            _ => return Err(err("clipboard JSON must be an object or array")),
        };
        if items.len() > MAX_JSON_ENTRIES { return Err(err("clipboard JSON has too many entries")); }
        let mut history = Self::with_cap(cap);
        let mut used: HashSet<u64> = HashSet::new();
        for item in items {
            if !matches!(item, Json::Object(_)) { return Err(err("clipboard entry must be an object")); }
            let id = item.get("id").and_then(Json::as_u64)
                .ok_or_else(|| err("clipboard entry needs an integer `id`"))?;
            let copied_at_ms = item.get("copied_at_ms").and_then(Json::as_u64)
                .ok_or_else(|| err("clipboard entry needs an integer `copied_at_ms`"))?;
            let pinned = item.get("pinned").and_then(Json::as_bool).unwrap_or(false);
            let (text_value, redacted) = match item.get("text") {
                Some(Json::String(value)) => (value.clone(), false),
                Some(Json::Null) | None => (String::new(), true),
                _ => return Err(err("clipboard entry `text` must be a string")),
            };
            let preview = if redacted { REDACTED_PLACEHOLDER.to_owned() }
                else { match item.get("preview") {
                    Some(Json::String(value)) => value.clone(),
                    _ => make_preview(&text_value),
                } };
            let id = if used.insert(id) { id } else {
                let fresh = history.next_id;
                history.next_id = history.next_id.saturating_add(1);
                let _ = used.insert(fresh);
                fresh
            };
            history.next_id = history.next_id.max(id.saturating_add(1));
            history.entries.push(ClipboardEntry { id, text: text_value, copied_at_ms, pinned, preview });
        }
        history.evict();
        Ok(history)
    }
}
/// Minimal view of a system clipboard. A real host implements this with native
/// APIs; this module never does.
pub trait ClipboardBackend {
    fn current(&self) -> Option<String>;
    fn set(&self, text: &str) -> Result<(), String>;
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureResult {
    Empty,
    Stored { id: u64, redacted: bool },
}
/// Read `backend` once and record a snapshot. `now_ms` is supplied by the caller.
pub fn capture_into(
    history: &mut ClipboardHistory, backend: &dyn ClipboardBackend, now_ms: u64,
) -> CaptureResult {
    let Some(text) = backend.current() else { return CaptureResult::Empty; };
    if text.is_empty() { return CaptureResult::Empty; }
    let redacted = is_redacted(&text);
    let id = history.push(&text, now_ms);
    CaptureResult::Stored { id, redacted }
}

/// In-memory [`ClipboardBackend`]. Interior mutability because trait methods
/// take `&self`; not `Sync`.
#[derive(Debug, Default)]
pub struct MockClipboardBackend {
    current: RefCell<Option<String>>,
    writes: RefCell<Vec<String>>,
    fail_next: Cell<bool>,
}
impl MockClipboardBackend {
    pub fn new() -> Self { Self::default() }
    pub fn with_current(text: impl Into<String>) -> Self {
        Self { current: RefCell::new(Some(text.into())), ..Self::default() }
    }
    pub fn set_current(&self, text: Option<String>) { *self.current.borrow_mut() = text; }
    pub fn current_value(&self) -> Option<String> { self.current.borrow().clone() }
    pub fn writes(&self) -> Vec<String> { self.writes.borrow().clone() }
    pub fn fail_next_set(&self) { self.fail_next.set(true); }
}
impl ClipboardBackend for MockClipboardBackend {
    fn current(&self) -> Option<String> { self.current.borrow().clone() }
    fn set(&self, text: &str) -> Result<(), String> {
        self.writes.borrow_mut().push(text.to_owned());
        if self.fail_next.replace(false) { return Err("mock clipboard write failed".to_owned()); }
        *self.current.borrow_mut() = Some(text.to_owned());
        Ok(())
    }
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"), '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[derive(Debug, Clone)]
enum Json {
    Null, Bool(bool), Number(String), String(String),
    Array(Vec<Json>), Object(Vec<(String, Json)>),
}
impl Json {
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(fields) => fields.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            _ => None,
        }
    }
    fn as_u64(&self) -> Option<u64> {
        match self { Json::Number(raw) => raw.parse().ok(), _ => None }
    }
    fn as_bool(&self) -> Option<bool> {
        match self { Json::Bool(value) => Some(*value), _ => None }
    }
}

struct Parser<'a> { src: &'a [u8], pos: usize }
impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self { Self { src: text.as_bytes(), pos: 0 } }
    fn parse(mut self) -> Result<Json, ClipboardError> {
        self.whitespace();
        let value = self.value()?;
        self.whitespace();
        if self.pos != self.src.len() { return Err(err("trailing characters after clipboard JSON")); }
        Ok(value)
    }
    fn whitespace(&mut self) {
        while self.pos < self.src.len() && matches!(self.src[self.pos], b' ' | b'\n' | b'\r' | b'\t') {
            self.pos += 1;
        }
    }
    fn peek(&self) -> Option<u8> { self.src.get(self.pos).copied() }
    fn expect(&mut self, byte: u8) -> Result<(), ClipboardError> {
        if self.peek() == Some(byte) { self.pos += 1; Ok(()) }
        else { Err(err(format!("expected `{}`", byte as char))) }
    }
    fn literal(&mut self, word: &str) -> Result<(), ClipboardError> {
        if self.src[self.pos..].starts_with(word.as_bytes()) { self.pos += word.len(); Ok(()) }
        else { Err(err(format!("expected `{word}`"))) }
    }
    fn value(&mut self) -> Result<Json, ClipboardError> {
        self.whitespace();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b't') => { self.literal("true")?; Ok(Json::Bool(true)) }
            Some(b'f') => { self.literal("false")?; Ok(Json::Bool(false)) }
            Some(b'n') => { self.literal("null")?; Ok(Json::Null) }
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => Err(err("unexpected token in clipboard JSON")),
        }
    }
    fn object(&mut self) -> Result<Json, ClipboardError> {
        self.expect(b'{')?;
        let mut fields = Vec::new();
        self.whitespace();
        if self.peek() == Some(b'}') { self.pos += 1; return Ok(Json::Object(fields)); }
        loop {
            self.whitespace();
            let key = self.string()?;
            self.whitespace();
            self.expect(b':')?;
            fields.push((key, self.value()?));
            self.whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => { self.pos += 1; return Ok(Json::Object(fields)); }
                _ => return Err(err("expected `,` or `}` in JSON object")),
            }
        }
    }
    fn array(&mut self) -> Result<Json, ClipboardError> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.whitespace();
        if self.peek() == Some(b']') { self.pos += 1; return Ok(Json::Array(items)); }
        loop {
            items.push(self.value()?);
            self.whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => { self.pos += 1; return Ok(Json::Array(items)); }
                _ => return Err(err("expected `,` or `]` in JSON array")),
            }
        }
    }
    fn string(&mut self) -> Result<String, ClipboardError> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let byte = self.peek().ok_or_else(|| err("unterminated JSON string"))?;
            self.pos += 1;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let escape = self.peek().ok_or_else(|| err("bad JSON escape"))?;
                    self.pos += 1;
                    match escape {
                        b'"' => out.push('"'), b'\\' => out.push('\\'), b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'), b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'), b'r' => out.push('\r'), b't' => out.push('\t'),
                        b'u' => {
                            let point = self.hex4()?;
                            let ch = char::from_u32(point as u32).ok_or_else(|| err("bad code point"))?;
                            out.push(ch);
                        }
                        _ => return Err(err("unknown JSON escape")),
                    }
                }
                0..=0x1f => return Err(err("control character in JSON string")),
                _ => {
                    let start = self.pos - 1;
                    let width = match byte {
                        0x00..=0x7f => 1, 0xc0..=0xdf => 2, 0xe0..=0xef => 3, 0xf0..=0xf7 => 4,
                        _ => return Err(err("invalid UTF-8 in JSON string")),
                    };
                    let end = start + width;
                    if end > self.src.len() { return Err(err("truncated UTF-8 in JSON string")); }
                    let piece = std::str::from_utf8(&self.src[start..end])
                        .map_err(|_| err("invalid UTF-8 in JSON string"))?;
                    out.push_str(piece);
                    self.pos = end;
                }
            }
        }
    }
    fn hex4(&mut self) -> Result<u16, ClipboardError> {
        if self.pos + 4 > self.src.len() { return Err(err("short unicode escape")); }
        let mut value = 0u16;
        for _ in 0..4 {
            let digit = (self.src[self.pos] as char).to_digit(16)
                .ok_or_else(|| err("bad hex digit in unicode escape"))?;
            self.pos += 1;
            value = value.saturating_mul(16).saturating_add(digit as u16);
        }
        Ok(value)
    }
    fn number(&mut self) -> Result<Json, ClipboardError> {
        let start = self.pos;
        if self.peek() == Some(b'-') { self.pos += 1; }
        while matches!(self.peek(), Some(b'0'..=b'9')) { self.pos += 1; }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(b'0'..=b'9')) { self.pos += 1; }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) { self.pos += 1; }
            while matches!(self.peek(), Some(b'0'..=b'9')) { self.pos += 1; }
        }
        if self.pos == start { return Err(err("bad JSON number")); }
        let raw = std::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| err("bad JSON number"))?;
        Ok(Json::Number(raw.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn texts(history: &ClipboardHistory) -> Vec<&str> {
        history.recents().iter().map(|entry| entry.text.as_str()).collect()
    }

    #[test]
    fn redaction_flags_keywords_and_long_runs_but_not_plain_words() {
        assert!(is_redacted("password=abc"));
        assert!(is_redacted("API_TOKEN=123"));
        assert!(is_redacted("my private key goes here"));
        assert!(is_redacted(&"a".repeat(40)));
        assert!(is_redacted(&"0123456789abcdef".repeat(3)));
        assert!(!is_redacted("monkey keyboard"));
        assert!(!is_redacted("a short note"));
    }

    #[test]
    fn push_dedupes_and_promotes_on_repaste() {
        let mut history = ClipboardHistory::new();
        let first = history.push("alpha", 10);
        history.push("beta", 20);
        assert_eq!(history.push("alpha", 30), first);
        assert_eq!(texts(&history), ["alpha", "beta"]);
        assert_eq!(history.get(first).unwrap().copied_at_ms, 30);
        assert_eq!(history.push("beta", 40), history.recents()[0].id);
        assert_eq!(history.len(), 2);
    }

    #[test]
    fn redacted_text_is_never_stored_and_preview_is_safe() {
        let mut history = ClipboardHistory::new();
        let secret = format!("token={}", "AbCxyz0123456789".repeat(4));
        let id = history.push(&secret, 7);
        let entry = history.get(id).unwrap().clone();
        assert!(entry.text.is_empty() && entry.is_redacted());
        assert_eq!(entry.preview, REDACTED_PLACEHOLDER);
        assert_eq!(entry.display_text(), REDACTED_PLACEHOLDER);
    }

    #[test]
    fn cap_evicts_oldest_unpinned_and_keeps_pins() {
        let mut history = ClipboardHistory::with_cap(3);
        for index in 0..5 { history.push(&format!("v{index}"), index as u64); }
        assert_eq!(texts(&history), ["v4", "v3", "v2"]);
        let pinned = history.recents()[1].id;
        assert!(history.pin(pinned));
        history.push("v5", 50);
        assert_eq!(history.len(), 3);
        assert!(history.get(pinned).is_some());
        assert!(!texts(&history).contains(&"v2"));
    }

    #[test]
    fn pin_survives_clear_unpinned_and_unpin_remove_work() {
        let mut history = ClipboardHistory::new();
        let keep = history.push("keep", 1);
        history.push("drop", 2);
        assert!(history.pin(keep));
        assert_eq!(history.clear_unpinned(), 1);
        assert_eq!(texts(&history), ["keep"]);
        assert!(history.get(keep).unwrap().pinned);
        assert!(history.unpin(keep));
        assert!(!history.get(keep).unwrap().pinned);
        assert!(history.remove(keep));
        assert!(history.is_empty());
    }

    #[test]
    fn search_ranks_pins_exact_and_recency() {
        let mut history = ClipboardHistory::new();
        history.push("alpha beta", 1);
        let pin = history.push("alpha pinned", 2);
        history.pin(pin);
        let results = history.search("alpha");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].id(), pin);
        assert!(results[0].score > results[1].score);
        let empty = history.search("");
        assert_eq!(empty.len(), 2);
        assert_eq!(empty[0].id(), pin);
        assert!(history.search("zzz-not-here").is_empty());
    }

    #[test]
    fn json_roundtrip_is_deterministic_and_preserves_fields() {
        let mut history = ClipboardHistory::new();
        let id = history.push("hello\nworld", 123);
        history.pin(id);
        let json = history.to_json();
        assert_eq!(json, history.to_json());
        assert_eq!(ClipboardHistory::from_json(&json).unwrap(), history);
        let restored = ClipboardHistory::from_json(&json).unwrap();
        assert_eq!(restored.recents()[0].copied_at_ms, 123);
        assert!(restored.recents()[0].pinned);
    }

    #[test]
    fn json_redacted_entries_omit_text_on_deserialize() {
        let mut history = ClipboardHistory::new();
        history.push(&format!("secret={}", "feedface".repeat(6)), 9);
        let json = history.to_json();
        assert!(!json.contains("\"text\""));
        assert!(json.contains(REDACTED_PLACEHOLDER));
        let restored = ClipboardHistory::from_json(&json).unwrap();
        assert_eq!(restored.recents()[0].text, "");
        assert!(restored.recents()[0].is_redacted());
    }

    #[test]
    fn backend_capture_handles_empty_redacted_and_set() {
        let backend = MockClipboardBackend::with_current("captured text");
        let mut history = ClipboardHistory::new();
        assert_eq!(capture_into(&mut history, &backend, 42),
                   CaptureResult::Stored { id: 1, redacted: false });
        assert_eq!(texts(&history), ["captured text"]);
        backend.set("restored").unwrap();
        assert_eq!(backend.writes(), ["restored"]);
        backend.fail_next_set();
        assert!(backend.set("nope").is_err());
        backend.set_current(None);
        assert_eq!(capture_into(&mut history, &backend, 43), CaptureResult::Empty);
        backend.set_current(Some("password=hunter2".to_owned()));
        assert_eq!(capture_into(&mut history, &backend, 44),
                   CaptureResult::Stored { id: 2, redacted: true });
        assert!(history.recents()[0].is_redacted());
    }

    #[test]
    fn merge_dedupes_preserves_pins_and_reassigns_ids() {
        let mut left = ClipboardHistory::new();
        left.push("shared", 1);
        let mut right = ClipboardHistory::with_cap(10);
        let pinned = right.push("fresh", 2);
        right.pin(pinned);
        right.push("shared", 3);
        assert_eq!(left.merge(&right), 1);
        assert_eq!(texts(&left), ["fresh", "shared"]);
        assert!(left.get(left.recents()[0].id).unwrap().pinned);
        assert_ne!(left.recents()[0].id, pinned);
    }

    #[test]
    fn as_commands_orders_pins_first_and_carries_paste_placeholder() {
        let mut history = ClipboardHistory::new();
        history.push("first", 1);
        let pin = history.push("pinned", 2);
        history.pin(pin);
        history.push("third", 3);
        let commands = history.as_commands(2);
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].id, format!("clipboard-{pin}"));
        assert_eq!(commands[0].action, ActionKind::Custom);
        assert_eq!(commands[0].category, "Clipboard");
        assert!(commands[0].subtitle.contains(PASTE_PROGRAM));
        assert!(commands[0].keywords.iter().any(|word| word == PASTE_PROGRAM));
        assert!(commands[0].weight > commands[1].weight);
        assert!(history.as_commands(0).is_empty());
    }

    #[test]
    fn finite_safe_on_zero_cap_max_u64_and_hostile_json() {
        let mut history = ClipboardHistory::with_cap(1);
        let pin = history.push("kept", u64::MAX);
        history.pin(pin);
        history.set_cap(0);
        history.push("gone", 1);
        assert_eq!(history.len(), 1);
        assert_eq!(history.get(pin).unwrap().copied_at_ms, u64::MAX);
        let huge = format!(r#"{{"cap":18446744073709551615,"entries":[{{"id":18446744073709551615,"text":"x","copied_at_ms":18446744073709551615,"pinned":true}}]}}"#);
        let restored = ClipboardHistory::from_json(&huge).unwrap();
        assert_eq!(restored.recents()[0].id, u64::MAX);
        assert_eq!(restored.search("").len(), 1);
        assert!(history.as_commands(usize::MAX).len() <= 1);
        for bad in ["", "{", "null", r#"{"entries":"x"}"#, r#"[{"id":"x"}]"#] {
            assert!(ClipboardHistory::from_json(bad).is_err(), "expected `{bad}` to fail");
        }
        let dupes = r#"[{"id":1,"text":"a","copied_at_ms":1,"pinned":false},{"id":1,"text":"b","copied_at_ms":2,"pinned":false}]"#;
        let merged = ClipboardHistory::from_json(dupes).unwrap();
        assert_ne!(merged.recents()[0].id, merged.recents()[1].id);
    }
}
