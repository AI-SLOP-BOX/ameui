//! OS native spellcheck contract (`NSSpellChecker` / Windows Spell Checking API / Hunspell) (#891).

/// Byte-offset span in UTF-8 text flagged as misspelled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellcheckIssue {
    /// Start byte index (inclusive).
    pub start: usize,
    /// End byte index (exclusive).
    pub end: usize,
    /// Replacement suggestions ordered best-first.
    pub suggestions: Vec<String>,
}

impl SpellcheckIssue {
    /// Returns the length of the flagged span in UTF-8 bytes.
    #[must_use]
    pub const fn len_bytes(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Returns `true` when `start..end` is a valid UTF-8 slice inside `text`.
    #[must_use]
    pub fn is_valid_for(&self, text: &str) -> bool {
        self.start <= self.end
            && self.end <= text.len()
            && text.is_char_boundary(self.start)
            && text.is_char_boundary(self.end)
    }

    /// Returns the highest-ranked replacement suggestion, if any.
    #[must_use]
    pub fn best_suggestion(&self) -> Option<&str> {
        self.suggestions.first().map(String::as_str)
    }

    /// Replaces the flagged span with the suggestion at `suggestion_index`, if valid.
    #[must_use]
    pub fn apply_suggestion(&self, text: &str, suggestion_index: usize) -> Option<String> {
        if !self.is_valid_for(text) {
            return None;
        }
        let replacement = self.suggestions.get(suggestion_index)?;
        let mut updated = String::with_capacity(text.len() - self.len_bytes() + replacement.len());
        updated.push_str(&text[..self.start]);
        updated.push_str(replacement);
        updated.push_str(&text[self.end..]);
        Some(updated)
    }
}

impl SpellcheckIssue {
    /// Returns `true` when two byte spans overlap with positive length.
    #[must_use]
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.start < self.end
            && other.start < other.end
            && self.start < other.end
            && other.start < self.end
    }
}

/// Sorts valid issues by start/end offset and drops overlapping duplicates.
#[must_use]
pub fn deduplicate_issues(text: &str, issues: Vec<SpellcheckIssue>) -> Vec<SpellcheckIssue> {
    let mut valid = filter_valid_issues(text, issues);
    valid.sort_by_key(|issue| (issue.start, issue.end));
    let mut out: Vec<SpellcheckIssue> = Vec::with_capacity(valid.len());
    for issue in valid {
        if out.last().is_some_and(|prev| prev.overlaps(&issue)) {
            continue;
        }
        out.push(issue);
    }
    out
}

/// Drops issues whose byte spans are invalid for `text` (out-of-bounds or mid-codepoint).
#[must_use]
pub fn filter_valid_issues(text: &str, issues: Vec<SpellcheckIssue>) -> Vec<SpellcheckIssue> {
    issues
        .into_iter()
        .filter(|issue| issue.is_valid_for(text))
        .collect()
}

/// Explicit host capability status for optional native spellchecking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpellcheckAvailability {
    Available,
    Unavailable { reason: &'static str },
}

/// Host backend contract for checking spelling and fetching word suggestions.
pub trait SpellcheckBackend {
    /// Reports whether this backend provides real OS spellchecking.
    fn availability(&self) -> SpellcheckAvailability {
        SpellcheckAvailability::Available
    }

    /// Checks `text` in optional BCP-47 `language` tag (e.g. `"en-US"`).
    fn check_text(&self, text: &str, language: Option<&str>) -> Vec<SpellcheckIssue>;

    /// Returns replacement suggestions for a single misspelled `word`.
    fn suggestions(&self, word: &str, language: Option<&str>) -> Vec<String>;
}

/// Default no-op backend returning no issues or suggestions.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSpellcheckBackend;

impl SpellcheckBackend for NoopSpellcheckBackend {
    fn availability(&self) -> SpellcheckAvailability {
        SpellcheckAvailability::Unavailable {
            reason: "No native spellcheck backend is linked on this host",
        }
    }

    fn check_text(&self, _text: &str, _language: Option<&str>) -> Vec<SpellcheckIssue> {
        Vec::new()
    }

    fn suggestions(&self, _word: &str, _language: Option<&str>) -> Vec<String> {
        Vec::new()
    }
}

const MAX_DICTIONARY_BYTES: usize = 4 * 1024 * 1024;

/// Dictionary-backed spellchecker usable by native and custom backends.
#[derive(Clone, Debug, Default)]
pub struct WordListSpellcheckBackend {
    words: std::collections::HashSet<String>,
    by_len: std::collections::HashMap<usize, Vec<String>>,
    has_non_ascii_words: bool,
}

impl WordListSpellcheckBackend {
    /// Builds a checker from an iterator of known-correct words.
    pub fn from_words<I, S>(words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut set = std::collections::HashSet::new();
        for word in words {
            let trimmed = word.as_ref().trim();
            if trimmed.is_empty() {
                continue;
            }
            let normalized = trimmed.to_lowercase();
            set.insert(normalized);
        }
        let mut by_len: std::collections::HashMap<usize, Vec<String>> =
            std::collections::HashMap::new();
        let mut has_non_ascii_words = false;
        for word in &set {
            if !word.is_ascii() {
                has_non_ascii_words = true;
            }
            let len = word.chars().count();
            if (2..=64).contains(&len) {
                by_len.entry(len).or_default().push(word.clone());
            }
        }
        Self {
            words: set,
            by_len,
            has_non_ascii_words,
        }
    }

    /// Loads a whitespace-separated dictionary file (one word per line or
    /// space-separated entries), returning an error when the file is unreadable
    /// or contains no usable words.
    pub fn from_dictionary_file(path: &std::path::Path) -> Result<Self, String> {
        let bytes = crate::atomic_file::read_file_bounded(path, MAX_DICTIONARY_BYTES)
            .map_err(|e| format!("cannot read dictionary {}: {e}", path.display()))?;
        let raw = String::from_utf8(bytes)
            .map_err(|e| format!("cannot read dictionary {}: {e}", path.display()))?;
        let backend = Self::from_words(raw.split_whitespace());
        if backend.is_empty() {
            Err(format!("dictionary {} contains no words", path.display()))
        } else {
            Ok(backend)
        }
    }

    /// Returns `true` when the dictionary has no usable words.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Returns the number of loaded words.
    #[must_use]
    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    fn language_uses_latin_script(language: Option<&str>) -> bool {
        let Some(tag) = language else {
            return true;
        };
        let primary = tag
            .split(['-', '_'])
            .next()
            .unwrap_or(tag)
            .to_ascii_lowercase();
        !matches!(
            primary.as_str(),
            "ja" | "zh" | "ko" | "th" | "ar" | "he" | "hi" | "ru" | "uk"
        )
    }

    fn should_check_word(&self, word: &str, language: Option<&str>) -> bool {
        let has_alpha = word.chars().any(char::is_alphabetic);
        if !has_alpha {
            return false;
        }
        if word.is_ascii() {
            return Self::language_uses_latin_script(language) || language.is_none();
        }
        self.has_non_ascii_words
    }

    fn suggestions_for_word(&self, word: &str) -> Vec<String> {
        let needle = word.to_lowercase();
        let needle_len = needle.chars().count();
        let max_distance = if needle_len <= 2 { 1 } else { 2 };
        let mut scored: Vec<(usize, String)> = Vec::new();
        let min_len = needle_len.saturating_sub(max_distance).max(2);
        let max_len = needle_len + max_distance;
        for len in min_len..=max_len {
            let Some(candidates) = self.by_len.get(&len) else {
                continue;
            };
            for candidate in candidates {
                let distance = bounded_levenshtein(&needle, candidate, max_distance);
                if let Some(distance) = distance {
                    scored.push((distance, candidate.clone()));
                }
            }
        }
        scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().take(5).map(|(_, word)| word).collect()
    }
}

/// Computes Levenshtein distance up to `max_distance`, returning `None` when exceeded.
fn bounded_levenshtein(a: &str, b: &str, max_distance: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > max_distance {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        let mut row_min = current[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (prev[j] + cost).min(prev[j + 1] + 1).min(current[j] + 1);
            row_min = row_min.min(current[j + 1]);
        }
        if row_min > max_distance {
            return None;
        }
        std::mem::swap(&mut prev, &mut current);
    }
    let distance = prev[b.len()];
    (distance <= max_distance).then_some(distance)
}

/// Iterates alphabetic word spans as `(start_byte, end_byte, word)`.
pub fn word_spans<'a>(text: &'a str) -> Vec<(usize, usize, &'a str)> {
    let mut spans = Vec::new();
    let mut start: Option<(usize, char)> = None;
    for (index, ch) in text.char_indices() {
        if ch.is_alphabetic() {
            if start.is_none() {
                start = Some((index, ch));
            }
        } else if let Some((start_index, _)) = start.take() {
            spans.push((start_index, index, &text[start_index..index]));
        }
    }
    if let Some((start_index, _)) = start {
        spans.push((start_index, text.len(), &text[start_index..]));
    }
    spans
}

impl SpellcheckBackend for WordListSpellcheckBackend {
    fn availability(&self) -> SpellcheckAvailability {
        if self.is_empty() {
            SpellcheckAvailability::Unavailable {
                reason: "Dictionary contains no words",
            }
        } else {
            SpellcheckAvailability::Available
        }
    }

    fn check_text(&self, text: &str, language: Option<&str>) -> Vec<SpellcheckIssue> {
        if self.is_empty() {
            return Vec::new();
        }
        let mut issues = Vec::new();
        for (start, end, word) in word_spans(text) {
            if word.chars().count() < 2 || !self.should_check_word(word, language) {
                continue;
            }
            if self.words.contains(&word.to_lowercase()) {
                continue;
            }
            issues.push(SpellcheckIssue {
                start,
                end,
                suggestions: self.suggestions_for_word(word),
            });
        }
        deduplicate_issues(text, issues)
    }

    fn suggestions(&self, word: &str, _language: Option<&str>) -> Vec<String> {
        if self.is_empty() || word.trim().is_empty() {
            return Vec::new();
        }
        self.suggestions_for_word(word)
    }
}

fn native_dictionary_path() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("AMEUI_SPELLCHECK_DICTIONARY") {
        let path = std::path::PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
        return None;
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        for candidate in [
            "/usr/share/dict/words",
            "/usr/share/dict/american-english",
            "/usr/share/dict/british-english",
        ] {
            let path = std::path::PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

static NATIVE_DICTIONARY: std::sync::LazyLock<Option<WordListSpellcheckBackend>> =
    std::sync::LazyLock::new(|| {
        native_dictionary_path()
            .and_then(|path| WordListSpellcheckBackend::from_dictionary_file(&path).ok())
    });

/// Native spellcheck backend backed by the OS dictionary file.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSpellcheckBackend;

impl SpellcheckBackend for NativeSpellcheckBackend {
    fn availability(&self) -> SpellcheckAvailability {
        match &*NATIVE_DICTIONARY {
            Some(dict) if !dict.is_empty() => SpellcheckAvailability::Available,
            _ => SpellcheckAvailability::Unavailable {
                reason: "No system dictionary file is available",
            },
        }
    }

    fn check_text(&self, text: &str, language: Option<&str>) -> Vec<SpellcheckIssue> {
        match &*NATIVE_DICTIONARY {
            Some(dict) => dict.check_text(text, language),
            None => Vec::new(),
        }
    }

    fn suggestions(&self, word: &str, language: Option<&str>) -> Vec<String> {
        match &*NATIVE_DICTIONARY {
            Some(dict) => dict.suggestions(word, language),
            None => Vec::new(),
        }
    }
}

/// Detects likely BCP-47 language tags from the writing systems used in `text`.
#[must_use]
pub fn detect_language_tags(text: &str) -> Vec<&'static str> {
    let mut tags = Vec::new();
    let mut has_latin = false;
    let mut has_cyrillic = false;
    let mut has_hiragana_katakana = false;
    let mut has_hangul = false;
    let mut has_han = false;
    let mut has_arabic = false;
    let mut has_hebrew = false;
    for ch in text.chars() {
        match ch as u32 {
            0x0041..=0x024F => has_latin = true,
            0x0400..=0x04FF => has_cyrillic = true,
            0x3040..=0x30FF => has_hiragana_katakana = true,
            0xAC00..=0xD7AF => has_hangul = true,
            0x4E00..=0x9FFF => has_han = true,
            0x0600..=0x06FF => has_arabic = true,
            0x0590..=0x05FF => has_hebrew = true,
            _ => {}
        }
    }
    if has_latin {
        tags.push("en");
    }
    if has_hiragana_katakana {
        tags.push("ja");
    }
    if has_han {
        tags.push("zh");
        if !has_hiragana_katakana {
            tags.push("ja");
        }
    }
    if has_hangul {
        tags.push("ko");
    }
    if has_cyrillic {
        tags.push("ru");
    }
    if has_arabic {
        tags.push("ar");
    }
    if has_hebrew {
        tags.push("he");
    }
    tags.sort_unstable();
    tags.dedup();
    tags
}

/// Builds context-menu replacement entries for `issue`: each entry is
/// `(label, updated_text)` and applying it produces the full replaced text.
#[must_use]
pub fn context_menu_suggestion_actions(
    text: &str,
    issue: &SpellcheckIssue,
) -> Vec<(String, String)> {
    issue
        .suggestions
        .iter()
        .enumerate()
        .filter_map(|(index, suggestion)| {
            issue
                .apply_suggestion(text, index)
                .map(|updated| (suggestion.clone(), updated))
        })
        .collect()
}

/// Reports whether the default platform spellcheck backend is available.
#[must_use]
pub fn spellcheck_availability() -> SpellcheckAvailability {
    NativeSpellcheckBackend.availability()
}

static SPELLCHECK_CACHE: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<(String, Option<String>), Vec<SpellcheckIssue>>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashMap::new()));

/// Cached wrapper around the default platform spellchecker used by text paint.
#[must_use]
pub fn check_spelling_cached(text: &str, language: Option<&str>) -> Vec<SpellcheckIssue> {
    if text.is_empty() || text.len() > 4096 {
        return Vec::new();
    }
    let key = (text.to_string(), language.map(str::to_string));
    if let Ok(cache) = SPELLCHECK_CACHE.lock()
        && let Some(hit) = cache.get(&key)
    {
        return hit.clone();
    }
    let issues = check_spelling(text, language);
    if let Ok(mut cache) = SPELLCHECK_CACHE.lock() {
        if cache.len() >= 64 {
            cache.clear();
        }
        cache.insert(key, issues.clone());
    }
    issues
}

/// Checks `text` for spelling issues via `backend`.
pub fn check_spelling_with(
    text: &str,
    language: Option<&str>,
    backend: &dyn SpellcheckBackend,
) -> Vec<SpellcheckIssue> {
    if text.is_empty() {
        return Vec::new();
    }
    backend.check_text(text, language)
}

/// Fetches spelling replacement suggestions for `word` via `backend`.
pub fn spellcheck_suggestions_with(
    word: &str,
    language: Option<&str>,
    backend: &dyn SpellcheckBackend,
) -> Vec<String> {
    if word.trim().is_empty() {
        return Vec::new();
    }
    backend.suggestions(word, language)
}

/// Checks `text` using the default platform spellcheck backend.
pub fn check_spelling(text: &str, language: Option<&str>) -> Vec<SpellcheckIssue> {
    check_spelling_with(text, language, &NativeSpellcheckBackend)
}

/// Fetches suggestions using the default platform spellcheck backend.
pub fn spellcheck_suggestions(word: &str, language: Option<&str>) -> Vec<String> {
    spellcheck_suggestions_with(word, language, &NativeSpellcheckBackend)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StubSpellcheck;

    impl SpellcheckBackend for StubSpellcheck {
        fn check_text(&self, text: &str, _language: Option<&str>) -> Vec<SpellcheckIssue> {
            match text.find("teh") {
                Some(start) => vec![SpellcheckIssue {
                    start,
                    end: start + 3,
                    suggestions: vec!["the".to_string()],
                }],
                None => Vec::new(),
            }
        }

        fn suggestions(&self, word: &str, _language: Option<&str>) -> Vec<String> {
            if word == "teh" {
                vec!["the".to_string()]
            } else {
                Vec::new()
            }
        }
    }

    #[test]
    fn checks_text_and_returns_suggestions() {
        assert!(matches!(
            NoopSpellcheckBackend.availability(),
            SpellcheckAvailability::Unavailable { .. }
        ));
        assert_eq!(
            StubSpellcheck.availability(),
            SpellcheckAvailability::Available
        );
        assert!(check_spelling_with("teh quick", Some("en-US"), &NoopSpellcheckBackend).is_empty());
        assert!(check_spelling_with("", None, &StubSpellcheck).is_empty());
        // Default spelling never panics regardless of whether the host ships a
        // system dictionary.
        let _ = check_spelling("teh quick", Some("en-US"));
        let _ = check_spelling_cached("teh quick", Some("en-US"));

        let text = "fix teh typo";
        let issues = check_spelling_with(text, Some("en-US"), &StubSpellcheck);
        assert_eq!(
            issues,
            vec![SpellcheckIssue {
                start: 4,
                end: 7,
                suggestions: vec!["the".to_string()],
            }]
        );
        assert!(issues[0].is_valid_for(text));
        assert_eq!(issues[0].len_bytes(), 3);
        assert_eq!(issues[0].best_suggestion(), Some("the"));
        assert!(!issues[0].is_valid_for("あいうえ"));
        assert_eq!(
            spellcheck_suggestions_with("teh", Some("en-US"), &StubSpellcheck),
            vec!["the".to_string()]
        );
        assert!(spellcheck_suggestions_with("  ", None, &StubSpellcheck).is_empty());
        assert_eq!(
            issues[0].apply_suggestion(text, 0),
            Some("fix the typo".to_string())
        );
        assert_eq!(issues[0].apply_suggestion(text, 9), None);
        assert_eq!(issues[0].apply_suggestion("あいうえ", 0), None);
        assert_eq!(filter_valid_issues(text, issues.clone()).len(), 1);
        assert!(filter_valid_issues("あいうえ", issues.clone()).is_empty());
        let dup = SpellcheckIssue {
            start: 5,
            end: 8,
            suggestions: vec!["then".to_string()],
        };
        assert!(issues[0].overlaps(&dup));
        let deduped = deduplicate_issues(text, vec![dup, issues[0].clone()]);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].start, 4);
    }

    #[test]
    fn word_list_backend_handles_languages_and_unavailable_dictionary() {
        let dict = WordListSpellcheckBackend::from_words(["the", "quick", "brown", "fox"]);
        assert_eq!(dict.availability(), SpellcheckAvailability::Available);
        assert_eq!(
            dict.check_text("teh quick brown fox", Some("en-US")).len(),
            1
        );
        assert_eq!(
            dict.check_text("teh quick brown fox", Some("en-US"))[0].suggestions[0],
            "the"
        );
        // CJK text is not flagged by a Latin-only dictionary.
        assert!(dict.check_text("これはペンです", Some("ja-JP")).is_empty());
        // A dictionary containing multi-language entries can check them.
        let multi = WordListSpellcheckBackend::from_words(["hello", "こんにちは"]);
        assert!(multi.check_text("こんにちは hello", Some("ja")).is_empty());
        assert!(multi.check_text("こんにちわ hello", Some("ja")).len() == 1);
        let empty = WordListSpellcheckBackend::default();
        assert!(matches!(
            empty.availability(),
            SpellcheckAvailability::Unavailable { .. }
        ));
        assert!(empty.check_text("teh", None).is_empty());
        assert!(empty.suggestions("teh", None).is_empty());
        let words = word_spans("hi, 世界! ok");
        assert_eq!(words.len(), 3);
    }

    #[test]
    fn detects_languages_and_builds_context_menu_actions() {
        assert!(detect_language_tags("hello world").contains(&"en"));
        assert!(detect_language_tags("こんにちは").contains(&"ja"));
        assert!(detect_language_tags("안녕하세요").contains(&"ko"));
        assert!(detect_language_tags("💡").is_empty());

        let issue = SpellcheckIssue {
            start: 4,
            end: 7,
            suggestions: vec!["the".into(), "tee".into()],
        };
        let actions = context_menu_suggestion_actions("fix teh typo", &issue);
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].0, "the");
        assert_eq!(actions[0].1, "fix the typo");
        assert_eq!(actions[1].1, "fix tee typo");
    }
}

impl SpellcheckIssue {
    /// Returns the best-ranked suggestion if present.
    #[must_use]
    pub fn primary_suggestion(&self) -> Option<&str> {
        self.suggestions.first().map(String::as_str)
    }
}

/// Applies the first suggestion of every non-overlapping valid issue from end to start.
#[must_use]
pub fn apply_all_primary_suggestions(text: &str, issues: Vec<SpellcheckIssue>) -> String {
    let mut out = text.to_owned();
    let mut ordered = deduplicate_issues(text, issues);
    ordered.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
    for issue in ordered {
        if let Some(replacement) = issue.primary_suggestion()
            && issue.end <= out.len()
            && out.is_char_boundary(issue.start)
            && out.is_char_boundary(issue.end)
        {
            out.replace_range(issue.start..issue.end, replacement);
        }
    }
    out
}

#[cfg(test)]
mod apply_all_tests {
    use super::*;

    #[test]
    fn apply_all_primary_suggestions_replaces_back_to_front() {
        let issues = vec![
            SpellcheckIssue {
                start: 0,
                end: 3,
                suggestions: vec!["the".into()],
            },
            SpellcheckIssue {
                start: 4,
                end: 8,
                suggestions: vec!["brown".into()],
            },
        ];
        assert_eq!(
            apply_all_primary_suggestions("teh bown", issues),
            "the brown"
        );
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    #[test]
    fn apply_all_skips_invalid_utf8_oob_overlap_and_empty_suggestions() {
        let text = "あい teh end";
        let issues = vec![
            // Mid-codepoint inside multi-byte Japanese char
            SpellcheckIssue {
                start: 1,
                end: 3,
                suggestions: vec!["x".into()],
            },
            // Out of bounds
            SpellcheckIssue {
                start: 0,
                end: 999,
                suggestions: vec!["x".into()],
            },
            // Valid with empty suggestions
            SpellcheckIssue {
                start: 0,
                end: 3,
                suggestions: vec![],
            },
            // Valid + overlapping duplicate
            SpellcheckIssue {
                start: 7,
                end: 10,
                suggestions: vec!["the".into()],
            },
            SpellcheckIssue {
                start: 8,
                end: 11,
                suggestions: vec!["then".into()],
            },
        ];
        assert_eq!(apply_all_primary_suggestions(text, issues), "あい the end");
    }

    #[test]
    fn dictionary_file_loader_is_bounded_and_rejects_oversized_files() {
        let dir = std::env::temp_dir().join(format!(
            "ameui-spellcheck-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let ok_path = dir.join("ok.dic");
        let big_path = dir.join("big.dic");
        std::fs::write(&ok_path, "hello\nworld\n").unwrap();
        std::fs::write(&big_path, "a".repeat(MAX_DICTIONARY_BYTES + 1)).unwrap();

        let backend = WordListSpellcheckBackend::from_dictionary_file(&ok_path).unwrap();
        assert_eq!(backend.word_count(), 2);
        assert!(
            WordListSpellcheckBackend::from_dictionary_file(&big_path)
                .unwrap_err()
                .contains("bounded read limit")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
