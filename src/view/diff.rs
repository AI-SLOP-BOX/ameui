use super::*;

/// Layout for a [`DiffView`]: two synchronized columns, or one column of
/// `-`/`+` rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffMode {
    /// Side-by-side old and new columns.
    #[default]
    Split,
    /// Single unified column with deletion and insertion rows.
    Unified,
}

/// One resolved line of a diff. `highlights` are changed-word spans in
/// byte-offset `(start, len)` pairs so renderers can draw the runs without
/// re-running a word diff.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DiffLine {
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub highlights: Vec<(u32, u32)>,
}

/// One diff row: an unchanged line shared by both sides, an inserted line
/// (new side only), or a deleted line (old side only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DiffRow {
    Equal {
        old_number: u32,
        new_number: u32,
        text: String,
    },
    Insert {
        new_number: u32,
        line: DiffLine,
    },
    Delete {
        old_number: u32,
        line: DiffLine,
    },
}
/// view is built, so repaints never re-run the diff and hosts can ship the
/// resolved rows across the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiffView {
    pub rows: Vec<DiffRow>,
    pub mode: DiffMode,
}

impl DiffView {
    /// Creates a split diff from the resolved rows.
    pub fn new(rows: Vec<DiffRow>) -> Self {
        Self {
            rows,
            mode: DiffMode::Split,
        }
    }

    /// Switches to the unified `-`/`+` layout.
    pub fn unified(mut self) -> Self {
        self.mode = DiffMode::Unified;
        self
    }

    /// Overrides the layout mode.
    pub fn mode(mut self, mode: DiffMode) -> Self {
        self.mode = mode;
        self
    }
}

impl From<DiffView> for View {
    fn from(diff: DiffView) -> Self {
        Self::Diff(diff)
    }
}

/// The largest inputs [`compute_diff_rows`] accepts.
pub const DIFF_MAX_LINES: usize = 5_000;
/// The largest per-side character count [`compute_diff_rows`] accepts.
pub const DIFF_MAX_CHARS: usize = 1_000_000;
/// Inputs up to this many middle lines use the exact LCS; larger middles
/// fall back to prefix/suffix alignment without inner matching.
const DIFF_EXACT_LCS_LINES: usize = 1_000;
/// Word-level highlight pairing is skipped beyond this many words per line.
const DIFF_EXACT_WORD_LINES: usize = 200;

/// Computes line-level diff rows between `old` and `new` (with word-level
/// highlight spans for replaced line pairs). Lines split on `\n`; a trailing
/// newline does not produce an empty final line.
pub fn compute_diff_rows(old: &str, new: &str) -> Result<Vec<DiffRow>, String> {
    let count_lines = |text: &str| text.lines().count();
    if count_lines(old) > DIFF_MAX_LINES || count_lines(new) > DIFF_MAX_LINES {
        return Err(format!(
            "diff inputs must contain at most {DIFF_MAX_LINES} lines each"
        ));
    }
    if old.chars().count() > DIFF_MAX_CHARS || new.chars().count() > DIFF_MAX_CHARS {
        return Err(format!(
            "diff inputs must contain at most {DIFF_MAX_CHARS} characters each"
        ));
    }
    let old_lines: Vec<&str> = old.lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut rows = Vec::new();

    // Trim the common prefix and suffix so the LCS only sees the changed
    // middle; unchanged flanks are emitted directly with running numbers.
    let mut prefix = 0;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let old_number = |index: usize| (index + 1) as u32;
    let new_number = |index: usize| (index + 1) as u32;
    for (index, line) in old_lines[..prefix].iter().enumerate() {
        rows.push(DiffRow::Equal {
            old_number: (index + 1) as u32,
            new_number: (index + 1) as u32,
            text: (*line).to_owned(),
        });
    }
    let old_middle = &old_lines[prefix..old_lines.len() - suffix];
    let new_middle = &new_lines[prefix..new_lines.len() - suffix];
    let old_start = prefix;
    let new_start = prefix;

    if old_middle.is_empty() {
        for (index, line) in new_middle.iter().enumerate() {
            rows.push(DiffRow::Insert {
                new_number: new_number(new_start + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
    } else if new_middle.is_empty() {
        for (index, line) in old_middle.iter().enumerate() {
            rows.push(DiffRow::Delete {
                old_number: old_number(old_start + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
    } else if old_middle.len() <= DIFF_EXACT_LCS_LINES && new_middle.len() <= DIFF_EXACT_LCS_LINES {
        let matches = lcs_matches(old_middle.len(), new_middle.len(), |a, b| {
            old_middle[a] == new_middle[b]
        });
        let emit_run = |rows: &mut Vec<DiffRow>,
                        deletes: &[usize],
                        inserts: &[usize],
                        old_start: usize,
                        new_start: usize,
                        old_middle: &[&str],
                        new_middle: &[&str],
                        old_number: &dyn Fn(usize) -> u32,
                        new_number: &dyn Fn(usize) -> u32| {
            for &delete_index in deletes {
                rows.push(DiffRow::Delete {
                    old_number: old_number(old_start + delete_index),
                    line: DiffLine {
                        text: (*old_middle[delete_index]).to_owned(),
                        highlights: Vec::new(),
                    },
                });
            }
            for (run_index, &insert_index) in inserts.iter().enumerate() {
                let line = deletes
                    .get(run_index)
                    .map(|&delete_index| {
                        diff_line_with_word_highlights(
                            old_middle[delete_index],
                            new_middle[insert_index],
                        )
                    })
                    .unwrap_or_else(|| DiffLine {
                        text: (*new_middle[insert_index]).to_owned(),
                        highlights: Vec::new(),
                    });
                rows.push(DiffRow::Insert {
                    new_number: new_number(new_start + insert_index),
                    line,
                });
            }
        };
        let mut old_index = 0;
        let mut new_index = 0;
        let mut pending_deletes: Vec<usize> = Vec::new();
        let mut pending_inserts: Vec<usize> = Vec::new();
        for (match_old, match_new) in matches {
            while old_index < match_old {
                pending_deletes.push(old_index);
                old_index += 1;
            }
            while new_index < match_new {
                pending_inserts.push(new_index);
                new_index += 1;
            }
            emit_run(
                &mut rows,
                &pending_deletes,
                &pending_inserts,
                old_start,
                new_start,
                old_middle,
                new_middle,
                &old_number,
                &new_number,
            );
            pending_deletes.clear();
            pending_inserts.clear();
            rows.push(DiffRow::Equal {
                old_number: old_number(old_start + match_old),
                new_number: new_number(new_start + match_new),
                text: (*old_middle[match_old]).to_owned(),
            });
            old_index += 1;
            new_index += 1;
        }
        while old_index < old_middle.len() {
            pending_deletes.push(old_index);
            old_index += 1;
        }
        while new_index < new_middle.len() {
            pending_inserts.push(new_index);
            new_index += 1;
        }
        emit_run(
            &mut rows,
            &pending_deletes,
            &pending_inserts,
            old_start,
            new_start,
            old_middle,
            new_middle,
            &old_number,
            &new_number,
        );
    } else {
        // Oversized middles keep a stable O(n) shape: every removed line
        // pairs positionally with its replacement so the block still reads
        // as a coherent replacement instead of one giant blob.
        let paired = old_middle.len().min(new_middle.len());
        for (index, line) in old_middle[..paired].iter().enumerate() {
            rows.push(DiffRow::Delete {
                old_number: old_number(old_start + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
        for (index, line) in new_middle[..paired].iter().enumerate() {
            rows.push(DiffRow::Insert {
                new_number: new_number(new_start + index),
                line: diff_line_with_word_highlights(old_middle[index], line),
            });
        }
        for (index, line) in old_middle[paired..].iter().enumerate() {
            rows.push(DiffRow::Delete {
                old_number: old_number(old_start + paired + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
        for (index, line) in new_middle[paired..].iter().enumerate() {
            rows.push(DiffRow::Insert {
                new_number: new_number(new_start + paired + index),
                line: DiffLine {
                    text: (*line).to_owned(),
                    highlights: Vec::new(),
                },
            });
        }
    }
    for index in 0..suffix {
        let old_index = old_lines.len() - suffix + index;
        let new_index = new_lines.len() - suffix + index;
        rows.push(DiffRow::Equal {
            old_number: (old_index + 1) as u32,
            new_number: (new_index + 1) as u32,
            text: old_lines[old_index].to_owned(),
        });
    }
    Ok(rows)
}

/// Longest-common-subsequence match pairs, walked front-to-back. The table
/// holds suffix lengths so the walk is deterministic without a second pass.
fn lcs_matches(
    a_len: usize,
    b_len: usize,
    equal: impl Fn(usize, usize) -> bool,
) -> Vec<(usize, usize)> {
    let stride = b_len + 1;
    let mut table = vec![0u32; (a_len + 1) * stride];
    for a in (0..a_len).rev() {
        for b in (0..b_len).rev() {
            table[a * stride + b] = if equal(a, b) {
                table[(a + 1) * stride + b + 1] + 1
            } else {
                table[(a + 1) * stride + b].max(table[a * stride + b + 1])
            };
        }
    }
    let mut matches = Vec::new();
    let (mut a, mut b) = (0usize, 0usize);
    while a < a_len && b < b_len {
        if equal(a, b) && table[a * stride + b] == table[(a + 1) * stride + b + 1] + 1 {
            matches.push((a, b));
            a += 1;
            b += 1;
        } else if table[(a + 1) * stride + b] >= table[a * stride + b + 1] {
            a += 1;
        } else {
            b += 1;
        }
    }
    matches
}

/// Computes a diff line for an inserted line paired with its deleted
/// predecessor: words present only in the new line are highlighted.
fn diff_line_with_word_highlights(old_text: &str, new_text: &str) -> DiffLine {
    if old_text.chars().count() > DIFF_EXACT_WORD_LINES
        || new_text.chars().count() > DIFF_EXACT_WORD_LINES
    {
        return DiffLine {
            text: new_text.to_owned(),
            highlights: Vec::new(),
        };
    }
    let words = |text: &str| -> Vec<(String, u32, u32)> {
        let mut words = Vec::new();
        let mut start: Option<u32> = None;
        for (index, ch) in text.char_indices() {
            if ch.is_whitespace() {
                if let Some(start) = start.take() {
                    words.push((
                        text[start as usize..index].to_owned(),
                        start,
                        (index - start as usize) as u32,
                    ));
                }
            } else if start.is_none() {
                start = Some(index as u32);
            }
        }
        if let Some(start) = start {
            words.push((
                text[start as usize..].to_owned(),
                start,
                (text.len() - start as usize) as u32,
            ));
        }
        words
    };
    let old_words = words(old_text);
    let new_words = words(new_text);
    let matches = lcs_matches(old_words.len(), new_words.len(), |a, b| {
        old_words[a].0 == new_words[b].0
    });
    let mut matched_new = vec![false; new_words.len()];
    for (_, b) in &matches {
        matched_new[*b] = true;
    }
    let highlights = new_words
        .iter()
        .enumerate()
        .filter(|(index, _)| !matched_new[*index])
        .map(|(_, (_, start, len))| (*start, *len))
        .collect();
    DiffLine {
        text: new_text.to_owned(),
        highlights,
    }
}

