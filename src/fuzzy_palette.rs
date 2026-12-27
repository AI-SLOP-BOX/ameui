//! Command palette fuzzy matcher & frecency-ranked index (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandEntry {
    pub id: String,
    pub title: String,
    pub category: String,
    pub shortcut: Option<String>,
    pub frecency: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub matched_char_indices: Vec<usize>,
}

/// Scores `query` as a subsequence of `candidate` with word-boundary & consecutive bonuses.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let q_chars: Vec<char> = query.trim().chars().flat_map(char::to_lowercase).collect();
    if q_chars.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            matched_char_indices: Vec::new(),
        });
    }
    let c_chars: Vec<char> = candidate.chars().collect();
    let mut matched = Vec::with_capacity(q_chars.len());
    let mut qi = 0_usize;
    let mut score = 0_i32;
    let mut prev_match: Option<usize> = None;

    for (ci, &ch) in c_chars.iter().enumerate() {
        if qi >= q_chars.len() {
            break;
        }
        let mut lower_matched = false;
        let lower_iter: Vec<char> = ch.to_lowercase().collect();
        if !lower_iter.is_empty()
            && qi + lower_iter.len() <= q_chars.len()
            && q_chars[qi..qi + lower_iter.len()] == lower_iter[..]
        {
            lower_matched = true;
            qi += lower_iter.len();
        }
        if lower_matched {
            let mut bonus = 10;
            if ci == 0 {
                bonus += 25;
            } else {
                let prev = c_chars[ci - 1];
                if matches!(prev, ' ' | '_' | '-' | '/' | ':' | '.')
                    || (prev.is_lowercase() && ch.is_uppercase())
                {
                    bonus += 18;
                }
            }
            if prev_match == Some(ci.saturating_sub(1)) {
                bonus += 15;
            }
            score += bonus;
            matched.push(ci);
            prev_match = Some(ci);
        } else if prev_match.is_some() {
            score -= 1;
        }
    }

    if qi == q_chars.len() {
        Some(FuzzyMatch {
            score,
            matched_char_indices: matched,
        })
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteHit<'a> {
    pub entry: &'a CommandEntry,
    pub score: i32,
    pub matched_char_indices: Vec<usize>,
}

#[derive(Debug, Default, Clone)]
pub struct CommandPaletteIndex {
    entries: Vec<CommandEntry>,
}

impl CommandPaletteIndex {
    pub fn new(entries: Vec<CommandEntry>) -> Self {
        Self { entries }
    }

    pub fn push(&mut self, entry: CommandEntry) {
        self.entries.push(entry);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<PaletteHit<'_>> {
        let mut hits: Vec<PaletteHit<'_>> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let m = fuzzy_match(query, &entry.title)?;
                let total = m.score + (entry.frecency.min(100) as i32);
                Some(PaletteHit {
                    entry,
                    score: total,
                    matched_char_indices: m.matched_char_indices,
                })
            })
            .collect();
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.entry.title.cmp(&b.entry.title))
        });
        hits.truncate(limit);
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_palette_ranks_boundary_matches_and_frecency_higher() {
        let index = CommandPaletteIndex::new(vec![
            CommandEntry {
                id: "1".into(),
                title: "Open Recent Project".into(),
                category: "File".into(),
                shortcut: None,
                frecency: 10,
            },
            CommandEntry {
                id: "2".into(),
                title: "Render Export Preview".into(),
                category: "Export".into(),
                shortcut: Some("Cmd+E".into()),
                frecency: 5,
            },
        ]);
        let hits = index.search("orp", 5);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].entry.id, "1");
        assert_eq!(hits[0].matched_char_indices, vec![0, 5, 12]);
    }

    #[test]
    fn fuzzy_match_handles_multi_char_unicode_case_folding() {
        let m = fuzzy_match("İ", "İstanbul").expect("should match dotted capital I");
        assert_eq!(m.matched_char_indices, vec![0]);
    }
}
