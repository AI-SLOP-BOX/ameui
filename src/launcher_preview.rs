//! Raycast-style right-side Quick Look preview model for the launcher.
//!
//! The launcher list owns *selection*; this slice owns what a right-hand
//! preview pane would *show* for the selected command. It is a pure model:
//! no window, no painting, no clocks, no filesystem access and no command
//! execution. [`preview_for_command`] turns a [`Command`] into a bounded
//! [`PreviewContent`] record, and [`content_digest`] gives that record a stable
//! 128-bit identity suitable for cache keys or display-diffing.
//!
//! All text is clamped by fixed character limits ([`MAX_TITLE_CHARS`] etc.)
//! before a digest is taken. Truncation is character-based, so splitting a
//! multi-byte scalar or a combining sequence can never panic; an appended
//! [`TRUNCATION_MARKER`] makes the cut visible. Limits are small constants and
//! every length computation is saturating, so the model stays finite even for
//! adversarial inputs.
//!
//! # Human-facing content
//!
//! A preview is meant to be read in a daily-use launcher, so it shows a title,
//! a one-line purpose and a short hint — *never* command plumbing. There are no
//! `id:`, `weight:` or `action:` rows, no raw command id and no internal action
//! tokens in any field. Tags are cleaned category/keyword chips, capped at
//! [`MAX_USEFUL_TAGS`] and stripped of implementation tokens (`app`,
//! `application`, `launch-app`, the command id, ...).
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! This module does not read the file named by an `OpenFile` command, resolve
//! an app bundle for `LaunchApp`, or fetch anything for a `Url`. Those previews
//! describe what the host *would* show using data already on the [`Command`];
//! the image/file/url classification is a string heuristic on the subtitle.
//! Icons are single `char` hints, not textures. Rendering the pane, animating
//! its appearance and wiring it to selection are host concerns.

use std::fmt;

use crate::launcher_model::{ActionKind, Command};

/// Visible marker appended when a field is cut short. One `char`, so it fits
/// even the smallest limit without overshooting.
pub const TRUNCATION_MARKER: &str = "…";

pub const MAX_TITLE_CHARS: usize = 96;
pub const MAX_SUBTITLE_CHARS: usize = 120;
pub const MAX_BODY_CHARS: usize = 512;
pub const MAX_LINES: usize = 12;
pub const MAX_LINE_CHARS: usize = 120;
pub const MAX_TAGS: usize = 8;
pub const MAX_TAG_CHARS: usize = 32;

/// Hard cap on the *useful* chips a command preview shows. [`MAX_TAGS`] stays
/// the builder's safety ceiling; command-derived tags are held to this smaller
/// number so the Quick Look pane stays scannable.
pub const MAX_USEFUL_TAGS: usize = 3;

/// Which flavour of Quick Look pane a command wants. The string form is part
/// of the digest, so two otherwise identical previews of different kinds can
/// never collide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PreviewKind {
    #[default]
    None,
    Text,
    Image,
    FileMeta,
    CommandHelp,
    Url,
}

impl PreviewKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Text => "text",
            Self::Image => "image",
            Self::FileMeta => "file-meta",
            Self::CommandHelp => "command-help",
            Self::Url => "url",
        }
    }
}

/// Bounded, host-agnostic payload for one preview pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewContent {
    pub kind: PreviewKind,
    pub title: String,
    pub subtitle: String,
    /// Primary prose. Already truncated to [`MAX_BODY_CHARS`].
    pub body: String,
    /// Short human-facing hint rows rendered below the body. Never raw
    /// command metadata such as an id, weight or action tag.
    pub lines: Vec<String>,
    /// Optional glyph carried over from the command's icon column.
    pub icon_hint: Option<char>,
    /// Finite set of keyword chips, stripped of internal tokens and capped at
    /// [`MAX_USEFUL_TAGS`].
    pub tags: Vec<String>,
}

impl PreviewContent {
    /// An empty `None` preview: the state before a command is selected.
    pub fn empty() -> Self {
        Self {
            kind: PreviewKind::None,
            title: String::new(),
            subtitle: String::new(),
            body: String::new(),
            lines: Vec::new(),
            icon_hint: None,
            tags: Vec::new(),
        }
    }

    pub fn digest(&self) -> PreviewDigest {
        content_digest(self)
    }

    /// Whether this is the empty no-preview state.
    pub fn is_empty(&self) -> bool {
        self.kind == PreviewKind::None
            && self.title.is_empty()
            && self.subtitle.is_empty()
            && self.body.is_empty()
            && self.lines.is_empty()
            && self.tags.is_empty()
    }
}

/// Truncate `text` to at most `limit` characters, appending
/// [`TRUNCATION_MARKER`] when anything was cut. Returns `(text, was_cut)`.
/// Empty input and a zero limit are both safe.
fn truncate_chars(text: &str, limit: usize) -> (String, bool) {
    if text.chars().count() <= limit {
        return (text.to_owned(), false);
    }
    let marker_len = TRUNCATION_MARKER.chars().count();
    if limit <= marker_len {
        // No room for content: emit (at most) the marker itself.
        return (TRUNCATION_MARKER.chars().take(limit).collect(), true);
    }
    let keep = limit.saturating_sub(marker_len);
    let mut out: String = text.chars().take(keep).collect();
    out.push_str(TRUNCATION_MARKER);
    (out, true)
}

fn fallback<'a>(value: &'a str, default: &'a str) -> &'a str {
    if value.trim().is_empty() {
        default
    } else {
        value
    }
}

/// Whether a candidate chip is blank, equals the command id, or is an
/// implementation token rather than something a user would search for.
fn is_internal_tag(value: &str, command: &Command) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if !command.id.trim().is_empty() && lower == command.id.trim().to_ascii_lowercase() {
        return true;
    }
    matches!(
        lower.as_str(),
        "app" | "apps"
            | "application" | "applications"
            | "launch-app" | "open-file" | "run-script"
            | "open-url" | "system-setting" | "custom"
    )
}

/// Clean a command's category/keywords into at most [`MAX_USEFUL_TAGS`]
/// human-facing chips: blanks, the id, internal tokens and case-insensitive
/// duplicates are dropped.
fn useful_tags(command: &Command) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut tags = Vec::new();
    let candidates = std::iter::once(&command.category).chain(command.keywords.iter());
    for candidate in candidates {
        let value = candidate.trim();
        if is_internal_tag(value, command) {
            continue;
        }
        let lower = value.to_ascii_lowercase();
        if seen.iter().any(|existing| existing == &lower) {
            continue;
        }
        seen.push(lower);
        tags.push(value.to_owned());
        if tags.len() == MAX_USEFUL_TAGS {
            break;
        }
    }
    tags
}

/// Incremental constructor for [`PreviewContent`]. Every setter is finite:
/// lines and tags are stored untruncated while building, then capped and
/// clamped by [`Self::build`], so the canonical content is always bounded.
#[derive(Debug, Clone)]
pub struct PreviewBuilder {
    content: PreviewContent,
}

impl Default for PreviewBuilder {
    fn default() -> Self {
        Self::new(PreviewKind::None)
    }
}

impl PreviewBuilder {
    pub fn new(kind: PreviewKind) -> Self {
        let mut content = PreviewContent::empty();
        content.kind = kind;
        Self { content }
    }

    /// Seed a builder from a launcher command's title, subtitle, icon and
    /// cleaned tags. Kind-specific builders override what they need.
    pub fn from_command(command: &Command) -> Self {
        Self::new(PreviewKind::Text)
            .title(command.title.clone())
            .subtitle(command.subtitle.clone())
            .icon(command.icon)
            .tags(useful_tags(command))
    }

    pub fn kind(mut self, kind: PreviewKind) -> Self {
        self.content.kind = kind;
        self
    }

    pub fn title(mut self, value: impl Into<String>) -> Self {
        self.content.title = value.into();
        self
    }

    pub fn subtitle(mut self, value: impl Into<String>) -> Self {
        self.content.subtitle = value.into();
        self
    }

    /// Set the subtitle only when the command left it blank.
    pub fn subtitle_or(mut self, value: &str) -> Self {
        if self.content.subtitle.trim().is_empty() {
            self.content.subtitle = value.to_owned();
        }
        self
    }

    pub fn body(mut self, value: impl Into<String>) -> Self {
        self.content.body = value.into();
        self
    }

    pub fn line(mut self, value: impl Into<String>) -> Self {
        self.content.lines.push(value.into());
        self
    }

    pub fn lines<I, S>(mut self, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.content
            .lines
            .extend(values.into_iter().map(Into::into));
        self
    }

    pub fn icon(mut self, glyph: char) -> Self {
        self.content.icon_hint = Some(glyph);
        self
    }

    pub fn tag(mut self, value: impl Into<String>) -> Self {
        self.content.tags.push(value.into());
        self
    }

    pub fn tags<I, S>(mut self, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.content.tags.extend(values.into_iter().map(Into::into));
        self
    }

    /// Apply every finite limit and return canonical content.
    pub fn build(mut self) -> PreviewContent {
        let c = &mut self.content;
        c.title = truncate_chars(&c.title, MAX_TITLE_CHARS).0;
        c.subtitle = truncate_chars(&c.subtitle, MAX_SUBTITLE_CHARS).0;
        c.body = truncate_chars(&c.body, MAX_BODY_CHARS).0;
        c.lines = c
            .lines
            .iter()
            .take(MAX_LINES)
            .map(|line| truncate_chars(line, MAX_LINE_CHARS).0)
            .collect();
        c.tags = c
            .tags
            .iter()
            .filter(|tag| !tag.trim().is_empty())
            .take(MAX_TAGS)
            .map(|tag| truncate_chars(tag, MAX_TAG_CHARS).0)
            .collect();
        self.content
    }
}

// ---- per-action content --------------------------------------------------

fn preview_path(command: &Command) -> String {
    let candidate = fallback(&command.subtitle, &command.title);
    if candidate.contains('/') || candidate.contains('\\') || candidate.contains('.') {
        candidate.to_owned()
    } else {
        command.title.clone()
    }
}

/// Return the file name and (lowercased) extension of a path-like string.
fn split_path(path: &str) -> (String, String) {
    let trimmed = path.trim().trim_end_matches(|c| c == '/' || c == '\\');
    let name = trimmed.rsplit(|c| c == '/' || c == '\\').next().unwrap_or("");
    let ext = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
    .chars()
    .take(MAX_TAG_CHARS)
    .collect();
    (name.to_owned(), ext)
}

fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tiff"
    )
}

/// A short, human label for a path extension. Unknown types fall back to
/// "File" rather than showing the raw extension as metadata.
fn file_kind_label(ext: &str) -> &'static str {
    match ext {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "tiff" => "Image",
        "pdf" | "doc" | "docx" | "rtf" | "odt" | "pages" | "txt" | "md" | "csv"
        | "xls" | "xlsx" | "ppt" | "pptx" => "Document",
        "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "c" | "cpp" | "h" | "hpp"
        | "go" | "java" | "rb" | "sh" | "html" | "css" | "json" | "yaml"
        | "yml" | "toml" | "swift" | "kt" | "sql" => "Source",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" => "Archive",
        _ => "File",
    }
}

/// The folder portion of a path, or "" when the path is just a file name.
fn folder_of(path: &str) -> String {
    let trimmed = path.trim().trim_end_matches(|c| c == '/' || c == '\\');
    match trimmed.rfind(|c| c == '/' || c == '\\') {
        Some(index) if index > 0 => trimmed[..index].to_owned(),
        Some(_) => "/".to_owned(),
        None => String::new(),
    }
}

fn looks_like_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("://") || lower.starts_with("www.")
}

/// Minimal string-only URL split: `(scheme, host)`. Never parses or fetches.
fn url_parts(url: &str) -> (String, String) {
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) if !scheme.is_empty() => (scheme.to_owned(), rest),
        Some((_, rest)) => ("unknown".to_owned(), rest),
        None => ("https".to_owned(), url),
    };
    let host = rest.split(|c| matches!(c, '/' | '?' | '#')).next().unwrap_or("");
    (scheme, host.to_owned())
}

fn launch_app_preview(command: &Command) -> PreviewContent {
    PreviewBuilder::from_command(command)
        .kind(PreviewKind::CommandHelp)
        .subtitle_or("Opens an application on this device")
        .body("Open this application.")
        .line("Press Enter to launch.")
        .build()
}

fn open_file_preview(command: &Command) -> PreviewContent {
    let path = preview_path(command);
    let (name, ext) = split_path(&path);
    let kind = file_kind_label(&ext);
    let name = fallback(&name, &command.title).to_owned();
    let folder = folder_of(&path);
    let location = if folder.is_empty() {
        "the current folder".to_owned()
    } else {
        folder
    };
    PreviewBuilder::from_command(command)
        .kind(if is_image_ext(&ext) {
            PreviewKind::Image
        } else {
            PreviewKind::FileMeta
        })
        .title(name)
        .subtitle(kind)
        .body(format!("In {location}"))
        .line("Open with the default application.")
        .build()
}

fn run_script_preview(command: &Command) -> PreviewContent {
    let purpose = fallback(&command.subtitle, &command.title);
    PreviewBuilder::from_command(command)
        .kind(PreviewKind::Text)
        .subtitle(purpose)
        .body("Scripts run only after you confirm.")
        .line("Press Enter to request execution.")
        .build()
}

fn open_url_preview(command: &Command) -> PreviewContent {
    let url = if looks_like_url(&command.subtitle) {
        command.subtitle.clone()
    } else if looks_like_url(&command.title) {
        command.title.clone()
    } else {
        fallback(&command.subtitle, &command.title).to_owned()
    };
    let (scheme, host) = url_parts(&url);
    let title = fallback(&host, &command.title).to_owned();
    let host_label = fallback(&host, "this link");
    let web = matches!(scheme.as_str(), "http" | "https");
    let scheme_label = if web {
        "Web link".to_owned()
    } else {
        format!("{scheme} link")
    };
    let body = if web {
        format!("Opens {host_label} in your browser.")
    } else {
        format!("Opens {host_label} with the default handler.")
    };
    PreviewBuilder::from_command(command)
        .kind(PreviewKind::Url)
        .title(title)
        .subtitle(scheme_label)
        .body(body)
        .line("Press Enter to open the link.")
        .build()
}

fn system_setting_preview(command: &Command) -> PreviewContent {
    let purpose = fallback(&command.subtitle, &command.title);
    PreviewBuilder::from_command(command)
        .kind(PreviewKind::Text)
        .subtitle(purpose)
        .body("System settings change only after you confirm.")
        .line("Press Enter to request the change.")
        .build()
}

fn custom_preview(command: &Command) -> PreviewContent {
    let purpose = fallback(&command.subtitle, &command.title);
    PreviewBuilder::from_command(command)
        .kind(PreviewKind::Text)
        .subtitle(purpose)
        .body("The host defines this command; nothing runs in this preview.")
        .line("Press Enter to request execution.")
        .build()
}

/// Build a human-facing, bounded preview for any launcher command. Each
/// [`ActionKind`] gets a one-line purpose and a short, safe hint; an `OpenFile`
/// command pointing at a known image extension upgrades to
/// [`PreviewKind::Image`], while every other action uses its natural kind
/// below. No field carries command plumbing (`id:`, `weight:`, `action:`,
/// the raw id or internal action tokens).
pub fn preview_for_command(command: &Command) -> PreviewContent {
    match command.action {
        ActionKind::LaunchApp => launch_app_preview(command),
        ActionKind::OpenFile => open_file_preview(command),
        ActionKind::RunScript => run_script_preview(command),
        ActionKind::OpenUrl => open_url_preview(command),
        ActionKind::SystemSetting => system_setting_preview(command),
        ActionKind::Custom => custom_preview(command),
    }
}

/// Classify a path-like string for hosts that want a preview kind without
/// building the full content. Empty input yields [`PreviewKind::None`].
pub fn preview_kind_for_path(path: &str) -> PreviewKind {
    if path.trim().is_empty() {
        return PreviewKind::None;
    }
    let (_, ext) = split_path(path);
    if is_image_ext(&ext) {
        PreviewKind::Image
    } else {
        PreviewKind::FileMeta
    }
}

// ---- deterministic digest ------------------------------------------------

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const LANE_B_OFFSET: u64 = 0x9e37_79b9_7f4a_7c15;
const LANE_B_PRIME: u64 = 0x0000_0100_0000_01b5;

/// 128-bit identity of one canonical preview. Two equal digests mean "same
/// bounded content", not "pixels were compared".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PreviewDigest([u8; 16]);

impl PreviewDigest {
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    pub fn to_hex(self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            out.push(char::from_digit((byte >> 4) as u32, 16).expect("hex nibble"));
            out.push(char::from_digit((byte & 0x0f) as u32, 16).expect("hex nibble"));
        }
        out
    }
}

impl fmt::Display for PreviewDigest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

fn mix(mut value: u64) -> u64 {
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^ value >> 33
}

struct PreviewHasher {
    lane_a: u64,
    lane_b: u64,
}

impl PreviewHasher {
    fn new() -> Self {
        Self {
            lane_a: FNV_OFFSET,
            lane_b: LANE_B_OFFSET,
        }
    }

    fn raw(&mut self, data: &[u8]) {
        for &byte in data {
            self.lane_a = (self.lane_a ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
            self.lane_b = (self.lane_b ^ u64::from(byte)).wrapping_mul(LANE_B_PRIME);
        }
    }

    /// Length-prefixed, name-tagged field so distinct layouts cannot collide.
    fn field(&mut self, label: &str, data: &[u8]) {
        self.raw(label.as_bytes());
        self.raw(&[0xff]);
        self.raw(&(data.len() as u64).to_le_bytes());
        self.raw(data);
    }

    fn str(&mut self, label: &str, value: &str) {
        self.field(label, value.as_bytes());
    }

    fn u64(&mut self, label: &str, value: u64) {
        self.field(label, &value.to_le_bytes());
    }

    fn finish(self) -> PreviewDigest {
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&mix(self.lane_a).to_le_bytes());
        bytes[8..].copy_from_slice(&mix(self.lane_b).to_le_bytes());
        PreviewDigest(bytes)
    }
}

/// Stable identity of `content`. Pure, allocation-free in the hash itself and
/// independent of `DefaultHasher` or map iteration order.
pub fn content_digest(content: &PreviewContent) -> PreviewDigest {
    let mut h = PreviewHasher::new();
    h.str("format", "ameui.launcher_preview.v1");
    h.str("kind", content.kind.as_str());
    h.str("title", &content.title);
    h.str("subtitle", &content.subtitle);
    h.str("body", &content.body);
    h.u64("line_count", content.lines.len() as u64);
    for (index, line) in content.lines.iter().enumerate() {
        h.u64("line_index", index as u64);
        h.str("line", line);
    }
    h.u64("icon_some", u64::from(content.icon_hint.is_some()));
    h.u64(
        "icon",
        content.icon_hint.map_or(0, |glyph| u64::from(u32::from(glyph))),
    );
    h.u64("tag_count", content.tags.len() as u64);
    for (index, tag) in content.tags.iter().enumerate() {
        h.u64("tag_index", index as u64);
        h.str("tag", tag);
    }
    h.finish()
}

/// Convenience: digest of the preview a host would show for `command`.
pub fn digest_for_command(command: &Command) -> PreviewDigest {
    content_digest(&preview_for_command(command))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    const KINDS: [PreviewKind; 6] = [
        PreviewKind::None,
        PreviewKind::Text,
        PreviewKind::Image,
        PreviewKind::FileMeta,
        PreviewKind::CommandHelp,
        PreviewKind::Url,
    ];

    fn sample(action: ActionKind, subtitle: &str) -> Command {
        Command::new("cmd-1", "Preview title")
            .subtitle(subtitle)
            .category("Utilities")
            .keyword("alpha")
            .icon('◆')
            .action(action)
            .weight(3)
    }

    #[test]
    fn each_kind_produces_distinct_content() {
        let mut seen = HashSet::new();
        for kind in KINDS {
            let content = PreviewBuilder::new(kind)
                .title("Same")
                .subtitle("Same")
                .body("Same")
                .build();
            assert_eq!(content.kind, kind);
            assert!(!kind.as_str().is_empty());
            assert!(seen.insert(content.digest()), "duplicate digest for {kind:?}");
        }
        assert_eq!(seen.len(), KINDS.len());
    }

    #[test]
    fn long_text_truncates_with_marker() {
        let long = "x".repeat(MAX_BODY_CHARS + 64);
        let content = PreviewBuilder::new(PreviewKind::Text)
            .title(long.clone())
            .subtitle(long.clone())
            .body(long.clone())
            .line(long.clone())
            .tag(long.clone())
            .build();
        assert!(content.title.chars().count() <= MAX_TITLE_CHARS);
        assert!(content.subtitle.chars().count() <= MAX_SUBTITLE_CHARS);
        assert!(content.body.chars().count() <= MAX_BODY_CHARS);
        assert!(content.lines[0].chars().count() <= MAX_LINE_CHARS);
        assert!(content.tags[0].chars().count() <= MAX_TAG_CHARS);
        for field in [
            &content.title,
            &content.subtitle,
            &content.body,
            &content.lines[0],
            &content.tags[0],
        ] {
            assert!(field.ends_with(TRUNCATION_MARKER), "{field}");
        }
        assert_eq!(truncate_chars("hello", 10), ("hello".to_owned(), false));
        assert_eq!(truncate_chars("", 4), (String::new(), false));
        assert_eq!(truncate_chars("abcd", 0), (String::new(), true));
    }

    #[test]
    fn empty_and_unicode_inputs_do_not_panic() {
        assert!(preview_for_command(&Command::new("", "")).is_empty() == false);
        let unicode = Command::new("🌟-id", "日本語タイトル 🍣 e\u{0301}")
            .subtitle("https://例え.テスト/パス?q=🙏")
            .keyword("🙂")
            .action(ActionKind::OpenUrl);
        let content = preview_for_command(&unicode);
        assert!(content.title.chars().count() <= MAX_TITLE_CHARS);
        let _ = content.digest().to_hex();
        let emoji = Command::new("id", "🙂".repeat(200)).subtitle("🙂".repeat(200));
        let _ = preview_for_command(&emoji).digest();
        assert!(PreviewBuilder::default().build().is_empty());
    }

    #[test]
    fn digest_is_stable_and_sensitive() {
        let a = sample(ActionKind::LaunchApp, "unused");
        assert_eq!(digest_for_command(&a), digest_for_command(&a.clone()));
        assert_eq!(a_preview_hex(&a), a_preview_hex(&a));
        let mut changed = a.clone();
        changed.title.push('!');
        assert_ne!(digest_for_command(&a), digest_for_command(&changed));
        assert_eq!(content_digest(&preview_for_command(&a)).to_hex().len(), 32);
    }

    fn a_preview_hex(command: &Command) -> String {
        preview_for_command(command).digest().to_hex()
    }

    #[test]
    fn tags_are_finite() {
        let mut builder = PreviewBuilder::new(PreviewKind::Text);
        for index in 0..200 {
            builder = builder.tag(format!("tag-{index}-{}", "y".repeat(50)));
        }
        let content = builder.build();
        assert_eq!(content.tags.len(), MAX_TAGS);
        assert!(content
            .tags
            .iter()
            .all(|tag| tag.chars().count() <= MAX_TAG_CHARS));
    }

    #[test]
    fn every_action_kind_yields_useful_distinct_content() {
        let actions = [
            (ActionKind::LaunchApp, "unused"),
            (ActionKind::OpenFile, "/tmp/report.txt"),
            (ActionKind::RunScript, "echo hello"),
            (ActionKind::OpenUrl, "https://example.com/path"),
            (ActionKind::SystemSetting, "unused"),
            (ActionKind::Custom, "unused"),
        ];
        let mut seen = HashSet::new();
        for (action, subtitle) in actions {
            let content = preview_for_command(&sample(action, subtitle));
            assert!(!content.title.is_empty(), "{action:?}");
            assert!(!content.body.is_empty(), "{action:?}");
            assert!(!content.lines.is_empty(), "{action:?}");
            assert!(!content.tags.is_empty(), "{action:?}");
            assert!(seen.insert(content.digest()), "duplicate for {action:?}");
        }
    }

    #[test]
    fn path_and_url_heuristics_are_predictable() {
        assert_eq!(
            preview_for_command(&sample(ActionKind::OpenFile, "/tmp/photo.PNG")).kind,
            PreviewKind::Image
        );
        assert_eq!(
            preview_for_command(&sample(ActionKind::OpenFile, "/tmp/note.txt")).kind,
            PreviewKind::FileMeta
        );
        assert_eq!(preview_kind_for_path(""), PreviewKind::None);
        assert_eq!(preview_kind_for_path("a.gif"), PreviewKind::Image);
        assert_eq!(preview_kind_for_path("dir/a.md"), PreviewKind::FileMeta);
        let url = preview_for_command(&sample(ActionKind::OpenUrl, "www.example.com/a"));
        assert_eq!(url.title, "www.example.com");
        assert!(url.subtitle.contains("Web link"));
        assert!(url.body.contains("www.example.com"));
        assert!(url.lines.iter().any(|line| line.contains("open the link")));
    }
}
