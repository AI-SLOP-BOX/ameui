//! Real frecency (frequency + recency) ranking for the daily-usable launcher.
//!
//! `launcher_model` only remembers a recency *order* (up to
//! [`launcher_model::DEFAULT_MAX_RECENTS`] ids, each contributing a flat
//! `RECENT_BOOST - position`). This slice keeps actual per-command use counts
//! and timestamps and converts them into a monotone score:
//!
//! `score = round( ln(1 + uses) * FREQUENCY_SCALE * 0.5^(age / half_life) )`
//!
//! with a 7-day half-life by default. Log frequency gives diminishing returns
//! (20 uses are not 20x better than 1); the exponential decay makes the score
//! fade smoothly instead of dropping off a cliff when an id falls out of a
//! bounded recency list.
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! Time is always caller-supplied (`now_ms`); no clock reads. No file/OS
//! persistence, threads, timers or UI wiring: JSON helpers only move bytes.
//! Scores are a fixed heuristic. `ranking()`/`prune()` use the cached
//! `boosted_score` snapshot; `score()`/`ranking_at(now_ms)` recompute live.
//! Not yet declared in `lib.rs` (out of scope), so `cargo test` skips it.

use crate::launcher_model::LauncherModel;
use std::collections::{HashMap, HashSet, hash_map::Entry};

/// Default decay half-life: seven days, in milliseconds.
pub const DEFAULT_HALF_LIFE_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// Integer scale applied to `ln(1 + uses)` before decay.
pub const FREQUENCY_SCALE: i64 = 1_000;
/// Hard nesting cap for the JSON reader (defensive; our schema is shallow).
const MAX_JSON_DEPTH: usize = 32;
/// Written into persisted JSON for forward compatibility (currently ignored).
const FORMAT_VERSION: u32 = 1;

/// Validation / parse failures for entries and persisted data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FrecencyError {
    EmptyId,
    ZeroUses,
    NegativeTimestamp,
    NegativeScore,
    MalformedJson(String),
}

impl std::fmt::Display for FrecencyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyId => f.write_str("frecency id must not be empty"),
            Self::ZeroUses => f.write_str("frecency entry needs at least one use"),
            Self::NegativeTimestamp => f.write_str("last_used_ms must be non-negative"),
            Self::NegativeScore => f.write_str("boosted_score must be non-negative"),
            Self::MalformedJson(reason) => write!(f, "malformed frecency JSON: {reason}"),
        }
    }
}

impl std::error::Error for FrecencyError {}

/// One command's frecency record. `boosted_score` is a cached score snapshot
/// taken at the last `record`/`merge`; it is persisted and used by `ranking()`
/// and `prune()`, while `score(id, now_ms)` always recomputes live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrecencyEntry {
    pub id: String,
    pub uses: u64,
    pub last_used_ms: i64,
    pub boosted_score: i64,
}

impl FrecencyEntry {
    pub fn new(
        id: impl Into<String>,
        uses: u64,
        last_used_ms: i64,
        boosted_score: i64,
    ) -> Result<Self, FrecencyError> {
        let id = id.into();
        if id.is_empty() {
            return Err(FrecencyError::EmptyId);
        }
        if uses == 0 {
            return Err(FrecencyError::ZeroUses);
        }
        if last_used_ms < 0 {
            return Err(FrecencyError::NegativeTimestamp);
        }
        if boosted_score < 0 {
            return Err(FrecencyError::NegativeScore);
        }
        Ok(Self { id, uses, last_used_ms, boosted_score })
    }
}

/// Non-negative, saturating score for one entry at a caller-supplied time.
fn score_entry(entry: &FrecencyEntry, now_ms: i64, half_life_ms: i64) -> i64 {
    let frequency = ((entry.uses.saturating_add(1) as f64).ln() * FREQUENCY_SCALE as f64).round();
    let frequency = if frequency.is_finite() && frequency > 0.0 {
        (frequency as i64).max(0)
    } else {
        0
    };
    let age = now_ms.max(0).saturating_sub(entry.last_used_ms.max(0));
    let half_lives = age as f64 / half_life_ms.max(1) as f64;
    let decay = 0.5_f64.powf(half_lives);
    let decay = if decay.is_finite() && decay > 0.0 {
        decay.min(1.0)
    } else {
        0.0
    };
    let value = frequency as f64 * decay;
    if value.is_finite() && value > 0.0 {
        (value as i64).max(0)
    } else {
        0
    }
}

/// Deterministic "keep the stronger observation" rule for merge dedupe.
fn preferred(incoming: &FrecencyEntry, current: &FrecencyEntry) -> bool {
    (incoming.uses, incoming.last_used_ms, incoming.boosted_score)
        > (current.uses, current.last_used_ms, current.boosted_score)
}

/// In-memory frecency table. All times are caller-supplied milliseconds.
#[derive(Debug, Clone)]
pub struct FrecencyStore {
    entries: HashMap<String, FrecencyEntry>,
    half_life_ms: i64,
}

impl Default for FrecencyStore {
    fn default() -> Self {
        Self::new(DEFAULT_HALF_LIFE_MS)
    }
}

impl FrecencyStore {
    /// Creates an empty store; non-positive half-lives are clamped to 1 ms.
    pub fn new(half_life_ms: i64) -> Self {
        Self {
            entries: HashMap::new(),
            half_life_ms: half_life_ms.max(1),
        }
    }

    pub fn half_life_ms(&self) -> i64 {
        self.half_life_ms
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: &str) -> Option<&FrecencyEntry> {
        self.entries.get(id)
    }

    pub fn entries(&self) -> impl Iterator<Item = &FrecencyEntry> {
        self.entries.values()
    }

    /// Increments `uses`, sets `last_used_ms = now_ms` and refreshes the cached
    /// score. Empty ids are ignored; timestamps are clamped to zero.
    pub fn record(&mut self, id: impl Into<String>, now_ms: i64) {
        let id = id.into();
        if id.is_empty() {
            return;
        }
        let now_ms = now_ms.max(0);
        match self.entries.entry(id) {
            Entry::Occupied(mut slot) => {
                let entry = slot.get_mut();
                entry.uses = entry.uses.saturating_add(1);
                entry.last_used_ms = now_ms;
                entry.boosted_score = score_entry(entry, now_ms, self.half_life_ms);
            }
            Entry::Vacant(slot) => {
                let id = slot.key().clone();
                let mut entry = FrecencyEntry { id, uses: 1, last_used_ms: now_ms, boosted_score: 0 };
                entry.boosted_score = score_entry(&entry, now_ms, self.half_life_ms);
                slot.insert(entry);
            }
        }
    }

    /// Live score for `id` at `now_ms`; unknown ids score zero.
    pub fn score(&self, id: &str, now_ms: i64) -> i64 {
        self.entries
            .get(id)
            .map_or(0, |entry| score_entry(entry, now_ms, self.half_life_ms))
    }

    /// Cached-score ranking, descending (id ascending breaks ties).
    pub fn ranking(&self) -> Vec<(String, i64)> {
        let mut pairs: Vec<(String, i64)> = self
            .entries
            .values()
            .map(|entry| (entry.id.clone(), entry.boosted_score))
            .collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        pairs
    }

    /// Live-score ranking at `now_ms`, same ordering as [`Self::ranking`].
    pub fn ranking_at(&self, now_ms: i64) -> Vec<(String, i64)> {
        let mut pairs: Vec<(String, i64)> = self
            .entries
            .values()
            .map(|entry| (entry.id.clone(), score_entry(entry, now_ms, self.half_life_ms)))
            .collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        pairs
    }

    /// Drops everything except the top `max_entries` by cached score. Returns
    /// the number removed; `max_entries == 0` clears the store.
    pub fn prune(&mut self, max_entries: usize) -> usize {
        if self.entries.len() <= max_entries {
            return 0;
        }
        let keep: HashSet<String> = self
            .ranking()
            .into_iter()
            .take(max_entries)
            .map(|(id, _)| id)
            .collect();
        let before = self.entries.len();
        self.entries.retain(|id, _| keep.contains(id));
        before - self.entries.len()
    }

    /// Merges another table, de-duplicating by id (idempotent stronger-entry
    /// wins). Returns how many entries were inserted or replaced.
    pub fn merge(&mut self, other: &FrecencyStore) -> usize {
        let mut changed = 0;
        for (id, incoming) in &other.entries {
            match self.entries.get(id) {
                Some(current) if !preferred(incoming, current) => {}
                _ => {
                    self.entries.insert(id.clone(), incoming.clone());
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Parses persisted JSON then merges it via [`Self::merge`].
    pub fn merge_json(&mut self, json: &str) -> Result<usize, FrecencyError> {
        let incoming = Self::from_json(json)?;
        Ok(self.merge(&incoming))
    }

    /// Serializes to a deterministic, compact JSON document.
    pub fn to_json(&self) -> String {
        let mut entries: Vec<&FrecencyEntry> = self.entries.values().collect();
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        let mut out = String::from("{\"version\":");
        out.push_str(&FORMAT_VERSION.to_string());
        out.push_str(",\"half_life_ms\":");
        out.push_str(&self.half_life_ms.to_string());
        out.push_str(",\"entries\":[");
        for (index, entry) in entries.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            out.push_str("{\"id\":");
            push_json_string(&mut out, &entry.id);
            out.push_str(",\"uses\":");
            out.push_str(&entry.uses.to_string());
            out.push_str(",\"last_used_ms\":");
            out.push_str(&entry.last_used_ms.to_string());
            out.push_str(",\"boosted_score\":");
            out.push_str(&entry.boosted_score.to_string());
            out.push('}');
        }
        out.push_str("]}");
        out
    }

    /// Tolerant reader: a malformed root is an error, but individual invalid
    /// entries are skipped and duplicate ids keep their first occurrence.
    pub fn from_json(json: &str) -> Result<Self, FrecencyError> {
        let root = JsonParser::new(json).parse()?;
        let fields = root
            .as_object()
            .ok_or_else(|| FrecencyError::MalformedJson("root must be an object".into()))?;
        let half_life = field(fields, "half_life_ms")
            .and_then(Json::as_i64)
            .unwrap_or(DEFAULT_HALF_LIFE_MS);
        let mut store = Self::new(half_life);
        if let Some(items) = field(fields, "entries").and_then(Json::as_array) {
            for item in items {
                let Some(obj) = item.as_object() else { continue };
                let (Some(id), Some(uses), Some(last_used)) = (
                    field(obj, "id").and_then(Json::as_str),
                    field(obj, "uses").and_then(Json::as_u64),
                    field(obj, "last_used_ms").and_then(Json::as_i64),
                ) else {
                    continue;
                };
                let boosted = field(obj, "boosted_score").and_then(Json::as_i64).unwrap_or(0);
                if let Ok(entry) = FrecencyEntry::new(id, uses, last_used, boosted) {
                    store.entries.entry(entry.id.clone()).or_insert(entry);
                }
            }
        }
        Ok(store)
    }

    /// Corrupt-JSON fallback: an empty store instead of an error.
    pub fn from_json_or_empty(json: &str) -> Self {
        Self::from_json(json).unwrap_or_default()
    }
}

/// Applies frecency to the launcher via its mutable policy hook. `boost_recent`
/// inserts at the front, so feeding ids lowest-score-first leaves the highest
/// scores at the front. That drives both empty-query order and the non-empty
/// `RECENT_BOOST - position` term. `Command.weight` is construction-only (the
/// model exposes no `commands_mut`), so it is intentionally left untouched.
pub fn boost_model(store: &FrecencyStore, model: &mut LauncherModel, now_ms: i64) {
    for (id, score) in store.ranking_at(now_ms).into_iter().rev() {
        if score > 0 {
            model.boost_recent(&id);
        }
    }
}

fn field<'a>(fields: &'a [(String, Json)], name: &str) -> Option<&'a Json> {
    fields.iter().find(|(key, _)| key == name).map(|(_, value)| value)
}

fn push_json_string(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if c < '\u{20}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Minimal JSON value tree. Numbers stay as text so `u64::MAX` round-trips
/// exactly instead of being lossy through `f64`.
enum Json {
    Null,
    Bool,
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

#[allow(dead_code)]
impl Json {
    fn as_object(&self) -> Option<&Vec<(String, Json)>> {
        match self {
            Self::Obj(fields) => Some(fields),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&Vec<Json>> {
        match self {
            Self::Arr(items) => Some(items),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(value) => Some(value),
            _ => None,
        }
    }

    fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Num(text) => text.parse().ok(),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Num(text) => text.parse().ok(),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(text: &'a str) -> Self {
        Self { bytes: text.as_bytes(), pos: 0 }
    }

    fn parse(mut self) -> Result<Json, FrecencyError> {
        self.whitespace();
        let value = self.value(0)?;
        self.whitespace();
        if self.pos != self.bytes.len() {
            return self.fail("trailing characters");
        }
        Ok(value)
    }

    fn fail<T>(&self, reason: &str) -> Result<T, FrecencyError> {
        Err(FrecencyError::MalformedJson(reason.into()))
    }

    fn whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn value(&mut self, depth: usize) -> Result<Json, FrecencyError> {
        if depth > MAX_JSON_DEPTH {
            return self.fail("nesting too deep");
        }
        self.whitespace();
        match self.peek() {
            Some(b'{') => self.object(depth + 1),
            Some(b'[') => self.array(depth + 1),
            Some(b'"') => self.string().map(Json::Str),
            Some(b't') => self.literal(b"true").map(|_| Json::Bool),
            Some(b'f') => self.literal(b"false").map(|_| Json::Bool),
            Some(b'n') => self.literal(b"null").map(|_| Json::Null),
            Some(b'-' | b'0'..=b'9') => self.number().map(Json::Num),
            _ => self.fail("unexpected token"),
        }
    }

    fn literal(&mut self, literal: &[u8]) -> Result<(), FrecencyError> {
        if self.bytes.get(self.pos..self.pos + literal.len()) == Some(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            self.fail("invalid literal")
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, FrecencyError> {
        self.bump();
        let mut fields = Vec::new();
        self.whitespace();
        if self.peek() == Some(b'}') {
            self.bump();
            return Ok(Json::Obj(fields));
        }
        loop {
            self.whitespace();
            if self.peek() != Some(b'"') {
                return self.fail("object key must be a string");
            }
            let key = self.string()?;
            self.whitespace();
            if self.bump() != Some(b':') {
                return self.fail("expected ':'");
            }
            let value = self.value(depth)?;
            fields.push((key, value));
            self.whitespace();
            match self.bump() {
                Some(b',') => {}
                Some(b'}') => return Ok(Json::Obj(fields)),
                _ => return self.fail("expected ',' or '}'"),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, FrecencyError> {
        self.bump();
        let mut items = Vec::new();
        self.whitespace();
        if self.peek() == Some(b']') {
            self.bump();
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.value(depth)?);
            self.whitespace();
            match self.bump() {
                Some(b',') => {}
                Some(b']') => return Ok(Json::Arr(items)),
                _ => return self.fail("expected ',' or ']'"),
            }
        }
    }

    fn number(&mut self) -> Result<String, FrecencyError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return self.fail("invalid number"),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return self.fail("invalid fraction");
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return self.fail("invalid exponent");
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        Ok(std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| FrecencyError::MalformedJson("invalid number".into()))?
            .to_owned())
    }

    fn string(&mut self) -> Result<String, FrecencyError> {
        if self.bump() != Some(b'"') {
            return self.fail("expected string");
        }
        let mut out = String::new();
        loop {
            let byte = self
                .bump()
                .ok_or_else(|| FrecencyError::MalformedJson("unterminated string".into()))?;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let escape = self
                        .bump()
                        .ok_or_else(|| FrecencyError::MalformedJson("unterminated escape".into()))?;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let high = self.hex4()?;
                            let code = if (0xd800..=0xdbff).contains(&high) {
                                if self.bump() != Some(b'\\') || self.bump() != Some(b'u') {
                                    return self.fail("invalid surrogate pair");
                                }
                                let low = self.hex4()?;
                                if !(0xdc00..=0xdfff).contains(&low) {
                                    return self.fail("invalid low surrogate");
                                }
                                0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00)
                            } else {
                                high
                            };
                            out.push(
                                char::from_u32(code)
                                    .ok_or_else(|| FrecencyError::MalformedJson("bad codepoint".into()))?,
                            );
                        }
                        _ => return self.fail("invalid escape"),
                    }
                }
                0x00..=0x1f => return self.fail("control character in string"),
                0x80..=0xff => {
                    self.pos -= 1;
                    let rest = std::str::from_utf8(&self.bytes[self.pos..])
                        .map_err(|_| FrecencyError::MalformedJson("invalid utf-8".into()))?;
                    let ch = rest
                        .chars()
                        .next()
                        .ok_or_else(|| FrecencyError::MalformedJson("invalid utf-8".into()))?;
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
                other => out.push(other as char),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, FrecencyError> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self
                .bump()
                .ok_or_else(|| FrecencyError::MalformedJson("short unicode escape".into()))?;
            let digit = (byte as char)
                .to_digit(16)
                .ok_or_else(|| FrecencyError::MalformedJson("bad hex digit".into()))?;
            value = (value << 4) | digit;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher_model::Command;

    const DAY: i64 = 24 * 60 * 60 * 1000;
    const NOW: i64 = 1_700_000_000_000;

    fn store_with(entries: &[(&str, u64, i64)]) -> FrecencyStore {
        let mut store = FrecencyStore::default();
        for (id, uses, last) in entries {
            let boost = score_entry(
                &FrecencyEntry::new(*id, *uses, *last, 0).unwrap(),
                *last,
                DEFAULT_HALF_LIFE_MS,
            );
            store
                .entries
                .insert((*id).into(), FrecencyEntry::new(*id, *uses, *last, boost).unwrap());
        }
        store
    }

    #[test]
    fn entry_argument_validation() {
        assert_eq!(FrecencyEntry::new("", 1, 0, 0), Err(FrecencyError::EmptyId));
        assert_eq!(FrecencyEntry::new("a", 0, 0, 0), Err(FrecencyError::ZeroUses));
        assert_eq!(FrecencyEntry::new("a", 1, -1, 0), Err(FrecencyError::NegativeTimestamp));
        assert_eq!(FrecencyEntry::new("a", 1, 0, -1), Err(FrecencyError::NegativeScore));
        assert!(FrecencyEntry::new("a", 1, 0, 0).is_ok());
    }

    #[test]
    fn fresh_vs_stale_half_life_ordering() {
        let store = store_with(&[("fresh", 2, NOW - DAY), ("stale", 2, NOW - 14 * DAY)]);
        assert!(store.score("fresh", NOW) > store.score("stale", NOW));
        let one_half_life = store_with(&[("hl", 2, NOW - DEFAULT_HALF_LIFE_MS)]);
        let fresh = store_with(&[("hl", 2, NOW)]);
        let a = one_half_life.score("hl", NOW);
        let b = fresh.score("hl", NOW);
        assert!(a > 0 && a * 2 <= b + 2 && a * 2 >= b - 2, "half-life should roughly halve: {a} vs {b}");
    }

    #[test]
    fn frequency_breaks_ties() {
        let store = store_with(&[("rare", 1, NOW), ("often", 9, NOW)]);
        assert!(store.score("often", NOW) > store.score("rare", NOW));
    }

    #[test]
    fn decay_never_negative_and_handles_time_skew() {
        let store = store_with(&[("a", 3, NOW)]);
        assert!(store.score("a", i64::MAX) >= 0);
        assert!(store.score("a", 0) >= 0); // caller time before last_used
        assert!(store.score("a", i64::MAX) < store.score("a", NOW));
    }

    #[test]
    fn prune_keeps_top_n_by_cached_score() {
        let mut store = store_with(&[
            ("low", 1, NOW - 20 * DAY),
            ("mid", 3, NOW - 2 * DAY),
            ("high", 8, NOW),
        ]);
        assert_eq!(store.prune(2), 1);
        let top: Vec<String> = store.ranking().into_iter().map(|(id, _)| id).collect();
        assert_eq!(top, vec!["high".to_owned(), "mid".to_owned()]);
        assert_eq!(store.prune(0), 2);
        assert!(store.is_empty());
    }

    #[test]
    fn json_roundtrip_preserves_every_field() {
        let store = store_with(&[("a\"b", 7, NOW), ("line\nbreak", 2, NOW - DAY)]);
        let json = store.to_json();
        let restored = FrecencyStore::from_json(&json).unwrap();
        assert_eq!(restored.len(), 2);
        for entry in store.entries() {
            let other = restored.get(&entry.id).unwrap();
            assert_eq!(entry, other);
        }
        assert_eq!(restored.half_life_ms(), store.half_life_ms());
        assert_eq!(FrecencyStore::from_json(&restored.to_json()).unwrap().to_json(), json);
    }

    #[test]
    fn corrupt_json_fallback_and_skipped_entries() {
        assert!(FrecencyStore::from_json("{not json").is_err());
        assert!(FrecencyStore::from_json("[]").is_err());
        assert!(FrecencyStore::from_json_or_empty("{not json").is_empty());
        let mixed = r#"{"version":1,"half_life_ms":604800000,"entries":[
            {"id":"ok","uses":3,"last_used_ms":100,"boosted_score":10},
            {"id":"bad","uses":0,"last_used_ms":100,"boosted_score":1},
            {"id":"missing"},
            {"id":"ok","uses":99,"last_used_ms":200,"boosted_score":99}]}"#;
        let store = FrecencyStore::from_json(mixed).unwrap();
        assert_eq!(store.len(), 1);
        assert_eq!(store.get("ok").unwrap().uses, 3); // first duplicate wins
    }

    #[test]
    fn saturating_overflow_on_huge_uses() {
        let mut store = FrecencyStore::default();
        store.entries.insert(
            "huge".into(),
            FrecencyEntry::new("huge", u64::MAX, NOW, 0).unwrap(),
        );
        let score = store.score("huge", NOW);
        assert!(score >= 0);
        let before = store.get("huge").unwrap().uses;
        store.record("huge", NOW + 1);
        assert_eq!(store.get("huge").unwrap().uses, before); // saturating_add: no wrap
        assert!(store.score("huge", i64::MAX) >= 0);
    }

    #[test]
    fn merge_dedupes_by_id_and_is_idempotent() {
        let mut left = store_with(&[("a", 1, NOW), ("b", 2, NOW)]);
        let right = store_with(&[("a", 5, NOW + 1), ("c", 1, NOW)]);
        assert_eq!(left.merge(&right), 2);
        assert_eq!(left.len(), 3);
        assert_eq!(left.get("a").unwrap().uses, 5);
        assert_eq!(left.merge(&right), 0);
        assert_eq!(left.merge_json(&right.to_json()).unwrap(), 0);
    }

    #[test]
    fn record_increments_and_refreshes_cache() {
        let mut store = FrecencyStore::default();
        store.record("x", NOW);
        store.record("x", NOW + 10);
        store.record("", NOW); // ignored
        assert_eq!(store.len(), 1);
        let entry = store.get("x").unwrap();
        assert_eq!(entry.uses, 2);
        assert_eq!(entry.last_used_ms, NOW + 10);
        assert_eq!(entry.boosted_score, store.score("x", NOW + 10));
        assert!(FrecencyStore::new(0).half_life_ms() >= 1);
    }

    #[test]
    fn boost_model_changes_ranking_order() {
        let model = LauncherModel::new(vec![
            Command::new("a", "alpha"),
            Command::new("b", "alpine"),
            Command::new("c", "altar"),
        ]);
        let mut model = model;
        let before: Vec<String> = model.search("al").into_iter().map(|r| r.id().into()).collect();
        assert_eq!(before, vec!["a", "b", "c"]);

        let mut store = FrecencyStore::default();
        store.record("c", NOW);
        store.record("c", NOW + 1);
        store.record("b", NOW + 2);
        boost_model(&store, &mut model, NOW + 3);
        let after: Vec<String> = model.search("al").into_iter().map(|r| r.id().into()).collect();
        assert_eq!(after, vec!["c", "b", "a"]);
        assert_eq!(model.recent_ids(), &["c", "b"]);
        let empty: Vec<String> = model.search("").into_iter().map(|r| r.id().into()).collect();
        assert_eq!(empty, vec!["c", "b"]);
    }
}
