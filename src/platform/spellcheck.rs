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

/// Reports whether the default platform spellcheck backend is available.
#[must_use]
pub fn spellcheck_availability() -> SpellcheckAvailability {
    NoopSpellcheckBackend.availability()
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
///
/// Currently returns an empty list until native macOS (`NSSpellChecker`), Windows
/// (Spell Checking API), and Linux (Hunspell/enchant) backends are linked.
pub fn check_spelling(text: &str, language: Option<&str>) -> Vec<SpellcheckIssue> {
    check_spelling_with(text, language, &NoopSpellcheckBackend)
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
            spellcheck_availability(),
            SpellcheckAvailability::Unavailable { .. }
        ));
        assert_eq!(
            StubSpellcheck.availability(),
            SpellcheckAvailability::Available
        );
        assert!(check_spelling("teh quick", Some("en-US")).is_empty());
        assert!(check_spelling_with("", None, &StubSpellcheck).is_empty());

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
}
