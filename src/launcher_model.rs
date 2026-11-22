//! Pure data/command model for a Raycast-style launcher.
//!
//! This slice owns only the *policy* of turning a query into an ordered list of
//! commands: the command record, the fuzzy/prefix/keyword scorer, recency
//! boosting, a category filter and a result cap. It deliberately knows nothing
//! about windows, hotkeys, painting, clocks or the filesystem. The resident
//! show/filter/hide lifecycle lives in [`crate::launcher_cycle`]; a host drives
//! this model from its own query field and renders whatever `search` returns.
//!
//! # Match tiers
//!
//! Every non-empty query is lower-cased (ASCII) and matched against a command
//! in tiers, best first:
//!
//! 1. exact title, 2. title prefix, 3. exact keyword, 4. keyword prefix,
//! 5. fuzzy subsequence of the title, 6. fuzzy subsequence of a keyword.
//!
//! The subtitle is treated as another keyword alias. A tier gap (1000) is far
//! larger than the two within-tier adjustments — `weight` (clamped to
//! ±[`WEIGHT_LIMIT`]) and recency (up to [`RECENT_BOOST`]) — so boosting a
//! recent command or raising a weight reorders peers but never promotes a
//! weaker match tier over a stronger one. Subsequence matches add a small
//! `0..=16` quality term (tighter runs score higher). Equal totals fall back to
//! registration order, so results are stable across calls.
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! No I/O, threads, timers, clocks, persistence or OS/UI wiring. Recency is an
//! in-memory `Vec` and is lost on drop (no history file). Scoring is a fixed
//! heuristic, not a learned ranker; ASCII case folding only, so non-ASCII case
//! variants do not match. `ActionKind` is a tag — this module never launches
//! an app, opens a file or runs a script. Icons are single `char` glyphs; real
//! glyph/texture atlases, keyboard navigation and painting are host concerns.

/// Default result cap: enough to fill a palette without scrolling on a laptop.
pub const DEFAULT_MAX_RESULTS: usize = 10;

/// How many recently used command ids are remembered in memory.
pub const DEFAULT_MAX_RECENTS: usize = 20;

/// Score added to the most recently used command, decreasing one point per
/// older recent entry. Deliberately smaller than a tier gap.
pub const RECENT_BOOST: i32 = 64;

/// Absolute cap applied to a command's `weight` before it joins the score.
pub const WEIGHT_LIMIT: i32 = 32;

/// Score floor for empty-query recents (always above any scored match).
pub const EMPTY_QUERY_BASE: i32 = 100_000;

/// Title equals the query exactly (case-insensitive).
pub const SCORE_EXACT_TITLE: i32 = 5_000;
/// Title starts with the query.
pub const SCORE_PREFIX_TITLE: i32 = 4_000;
/// A keyword or the subtitle equals the query exactly.
pub const SCORE_EXACT_KEYWORD: i32 = 3_000;
/// A keyword or the subtitle starts with the query.
pub const SCORE_PREFIX_KEYWORD: i32 = 2_000;
/// The query is a fuzzy subsequence of the title.
pub const SCORE_SUBSEQUENCE_TITLE: i32 = 1_000;
/// The query is a fuzzy subsequence of a keyword or the subtitle.
pub const SCORE_SUBSEQUENCE_KEYWORD: i32 = 500;

/// What a selected command asks the host to do. Pure tag; never executed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    LaunchApp,
    OpenFile,
    RunScript,
    OpenUrl,
    SystemSetting,
    Custom,
}

impl ActionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LaunchApp => "launch-app",
            Self::OpenFile => "open-file",
            Self::RunScript => "run-script",
            Self::OpenUrl => "open-url",
            Self::SystemSetting => "system-setting",
            Self::Custom => "custom",
        }
    }
}

impl Default for ActionKind {
    fn default() -> Self {
        Self::Custom
    }
}

/// One searchable command in the launcher palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub category: String,
    pub keywords: Vec<String>,
    /// Single monospaced/nerd-font glyph used by the host's icon column.
    pub icon: char,
    pub action: ActionKind,
    /// Static preference, clamped to ±[`WEIGHT_LIMIT`] when scoring.
    pub weight: i32,
}

impl Command {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: String::new(),
            category: String::new(),
            keywords: Vec::new(),
            icon: '◆',
            action: ActionKind::Custom,
            weight: 0,
        }
    }

    pub fn subtitle(mut self, value: impl Into<String>) -> Self {
        self.subtitle = value.into();
        self
    }

    pub fn category(mut self, value: impl Into<String>) -> Self {
        self.category = value.into();
        self
    }

    pub fn keyword(mut self, value: impl Into<String>) -> Self {
        self.keywords.push(value.into());
        self
    }

    pub fn keywords<I, S>(mut self, words: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.keywords.extend(words.into_iter().map(Into::into));
        self
    }

    pub fn icon(mut self, glyph: char) -> Self {
        self.icon = glyph;
        self
    }

    pub fn action(mut self, kind: ActionKind) -> Self {
        self.action = kind;
        self
    }

    pub fn weight(mut self, value: i32) -> Self {
        self.weight = value;
        self
    }
}

/// A command together with the score it earned for the last query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedCommand {
    pub command: Command,
    pub score: i32,
}

impl RankedCommand {
    pub fn id(&self) -> &str {
        &self.command.id
    }

    pub fn title(&self) -> &str {
        &self.command.title
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MatchGrade {
    None,
    /// Tighter matches (fewer gaps) carry a larger `0..=16` quality term.
    Subsequence(i32),
    Prefix,
    Exact,
}

impl MatchGrade {
    fn title_tier(self) -> i32 {
        match self {
            Self::Exact => SCORE_EXACT_TITLE,
            Self::Prefix => SCORE_PREFIX_TITLE,
            Self::Subsequence(_) => SCORE_SUBSEQUENCE_TITLE,
            Self::None => 0,
        }
    }

    fn keyword_tier(self) -> i32 {
        match self {
            Self::Exact => SCORE_EXACT_KEYWORD,
            Self::Prefix => SCORE_PREFIX_KEYWORD,
            Self::Subsequence(_) => SCORE_SUBSEQUENCE_KEYWORD,
            Self::None => 0,
        }
    }

    fn quality(self) -> i32 {
        match self {
            Self::Subsequence(value) => value,
            _ => 0,
        }
    }
}

/// Grade one haystack against an already lower-cased needle.
fn grade(haystack: &str, needle: &[char]) -> MatchGrade {
    let hay: Vec<char> = haystack.chars().collect();
    if hay.len() < needle.len() {
        return MatchGrade::None;
    }
    if hay.as_slice() == needle {
        return MatchGrade::Exact;
    }
    if hay.starts_with(needle) {
        return MatchGrade::Prefix;
    }
    let mut next = 0usize;
    let mut first = 0usize;
    let mut last = 0usize;
    for (index, ch) in hay.iter().enumerate() {
        if *ch == needle[next] {
            if next == 0 {
                first = index;
            }
            last = index;
            next += 1;
            if next == needle.len() {
                break;
            }
        }
    }
    if next < needle.len() {
        return MatchGrade::None;
    }
    let span = last - first + 1;
    let gaps = span - needle.len();
    MatchGrade::Subsequence(16_i32.saturating_sub(gaps.min(16) as i32))
}

/// Best tier + quality a command achieves for this needle, or `None` if it does
/// not match at all. Keyword and subtitle grades use the lower keyword tiers.
fn match_score(command: &Command, needle: &[char]) -> Option<i32> {
    let title = grade(&command.title.to_ascii_lowercase(), needle);
    let mut best = title.title_tier() + title.quality();
    for word in command
        .keywords
        .iter()
        .map(|word| word.to_ascii_lowercase())
        .chain(std::iter::once(command.subtitle.to_ascii_lowercase()))
    {
        let alias = grade(&word, needle);
        best = best.max(alias.keyword_tier() + alias.quality());
    }
    (best > 0).then_some(best)
}

/// Ordered, mutable palette with recency, an optional category filter and a
/// result cap. All query methods take `&self`: searching never mutates state.
#[derive(Debug, Clone)]
pub struct LauncherModel {
    commands: Vec<Command>,
    recents: Vec<String>,
    category_filter: Option<String>,
    max_results: usize,
}

impl Default for LauncherModel {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl LauncherModel {
    pub fn new(commands: Vec<Command>) -> Self {
        Self {
            commands,
            recents: Vec::new(),
            category_filter: None,
            max_results: DEFAULT_MAX_RESULTS,
        }
    }

    /// Builder form of [`Self::new`] with an explicit result cap.
    pub fn with_max_results(commands: Vec<Command>, max_results: usize) -> Self {
        let mut model = Self::new(commands);
        model.set_max_results(max_results);
        model
    }

    pub fn add_command(&mut self, command: Command) {
        self.commands.push(command);
    }

    pub fn commands(&self) -> impl Iterator<Item = &Command> {
        self.commands.iter()
    }

    pub fn len(&self) -> usize {
        self.commands.len()
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Most-recent-first ids. Drives empty-query results.
    pub fn recent_ids(&self) -> &[String] {
        &self.recents
    }

    /// Record `id` as the most recently used command. Unknown ids are ignored
    /// (and return `false`). Re-boosting an id moves it to the front, and the
    /// list is capped at [`DEFAULT_MAX_RECENTS`].
    pub fn boost_recent(&mut self, id: &str) -> bool {
        if !self.commands.iter().any(|command| command.id == id) {
            return false;
        }
        self.recents.retain(|recent| recent != id);
        self.recents.insert(0, id.to_owned());
        self.recents.truncate(DEFAULT_MAX_RECENTS);
        true
    }

    /// Filter results by exact (case-insensitive) category. `None` means all.
    pub fn set_category_filter(&mut self, category: impl Into<String>) {
        self.category_filter = Some(category.into().to_ascii_lowercase());
    }

    pub fn clear_category_filter(&mut self) {
        self.category_filter = None;
    }

    pub fn category_filter(&self) -> Option<&str> {
        self.category_filter.as_deref()
    }

    /// Result cap; clamped to at least one so a palette is never silently blank.
    pub fn set_max_results(&mut self, max_results: usize) {
        self.max_results = max_results.clamp(1, 1_000);
    }

    pub fn max_results(&self) -> usize {
        self.max_results
    }

    fn category_allows(&self, command: &Command) -> bool {
        self.category_filter
            .as_ref()
            .map_or(true, |filter| command.category.eq_ignore_ascii_case(filter))
    }

    fn recency_bonus(&self, id: &str) -> i32 {
        self.recents
            .iter()
            .position(|recent| recent == id)
            .map_or(0, |position| RECENT_BOOST.saturating_sub(position as i32))
    }

    /// Rank matching commands for `query`, best first, capped at
    /// [`Self::max_results`]. An empty (or whitespace-only) query returns the
    /// recently used commands in recency order instead of a scored list.
    pub fn search(&self, query: &str) -> Vec<RankedCommand> {
        let needle = query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.recent_results();
        }
        let needle: Vec<char> = needle.chars().collect();
        let mut scored: Vec<(usize, i32, &Command)> = Vec::new();
        for (index, command) in self.commands.iter().enumerate() {
            if !self.category_allows(command) {
                continue;
            }
            let Some(base) = match_score(command, &needle) else {
                continue;
            };
            let weight = command.weight.clamp(-WEIGHT_LIMIT, WEIGHT_LIMIT);
            scored.push((index, base + weight + self.recency_bonus(&command.id), command));
        }
        // Score descending, then registration index ascending: fully stable.
        scored.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(&right.0)));
        scored.truncate(self.max_results);
        scored
            .into_iter()
            .map(|(_, score, command)| RankedCommand {
                command: command.clone(),
                score,
            })
            .collect()
    }

    /// Empty-query path: recents only, most recent first. Built directly in
    /// recency order so ties can never scramble the history; the category
    /// filter and result cap still apply.
    fn recent_results(&self) -> Vec<RankedCommand> {
        let mut results = Vec::new();
        for (position, id) in self.recents.iter().enumerate() {
            let Some((index, command)) = self
                .commands
                .iter()
                .enumerate()
                .find(|(_, command)| &command.id == id)
            else {
                continue;
            };
            if !self.category_allows(command) {
                continue;
            }
            let score = EMPTY_QUERY_BASE.saturating_sub(position as i32);
            results.push((index, RankedCommand {
                command: command.clone(),
                score,
            }));
        }
        results.sort_by(|left, right| right.1.score.cmp(&left.1.score).then(left.0.cmp(&right.0)));
        results.truncate(self.max_results);
        results.into_iter().map(|(_, ranked)| ranked).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grade_distinguishes_tiers_and_subsequence_quality() {
        assert_eq!(grade("open", &['o', 'p', 'e', 'n']), MatchGrade::Exact);
        assert_eq!(grade("open file", &['o', 'p', 'e', 'n']), MatchGrade::Prefix);
        assert_eq!(grade("copenhagen", &['o', 'p', 'e', 'n']), MatchGrade::Subsequence(16));
        assert_eq!(grade("clip", &['o', 'p', 'e', 'n']), MatchGrade::None);
    }

    #[test]
    fn defaults_and_builder_carry_all_command_fields() {
        let command = Command::new("id", "Title")
            .subtitle("Sub")
            .category("Files")
            .keyword("alias")
            .icon('⚙')
            .action(ActionKind::OpenFile)
            .weight(3);
        assert_eq!(command.icon, '⚙');
        assert_eq!(command.action, ActionKind::OpenFile);
        assert_eq!(command.action.as_str(), "open-file");
        let model = LauncherModel::new(vec![command]);
        assert_eq!(model.max_results(), DEFAULT_MAX_RESULTS);
        assert!(model.category_filter().is_none());
    }
}
