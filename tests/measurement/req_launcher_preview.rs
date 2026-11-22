//! Measurement pins for the pure launcher Quick Look model (`launcher_preview`).
//!
//! All assertions use PUBLIC `ame_ui::launcher_preview` (plus `launcher_model`)
//! paths and combine properties that the inline unit tests keep separate:
//! * `preview_for_command` maps every `ActionKind` to its documented `PreviewKind`
//!   (including the image-extension upgrade) yet every action yields a distinct
//!   content digest, and `preview_kind_for_path` agrees with the full builder;
//! * overlong multi-byte text from a real `Command` is clamped by every limit
//!   and ends in the truncation marker, without panicking on scalar boundaries;
//! * digests are stable for equal content and sensitive to a single changed
//!   character or a changed kind;
//! * tags derived from a command's category/keywords stay finite and drop blanks.

use std::collections::HashSet;

use ame_ui::launcher_model::{ActionKind, Command};
use ame_ui::launcher_preview::{
    content_digest, digest_for_command, preview_for_command, preview_kind_for_path, PreviewBuilder,
    PreviewContent, PreviewDigest, PreviewKind, MAX_BODY_CHARS, MAX_LINES, MAX_LINE_CHARS,
    MAX_SUBTITLE_CHARS, MAX_TAG_CHARS, MAX_TAGS, MAX_TITLE_CHARS, TRUNCATION_MARKER,
};

fn command(action: ActionKind, subtitle: &str) -> Command {
    Command::new("cmd-1", "Preview title")
        .subtitle(subtitle)
        .category("Utilities")
        .keyword("alpha")
        .icon('◆')
        .action(action)
        .weight(3)
}

/// Every action maps to a predictable kind (several legitimately share
/// `Text`), the image-extension upgrade applies only to `OpenFile`, and two
/// otherwise identical commands of different actions never share a digest.
#[test]
fn action_to_kind_mapping_is_predictable_and_digests_stay_distinct() {
    let cases = [
        (ActionKind::LaunchApp, "unused", PreviewKind::CommandHelp),
        (ActionKind::OpenFile, "/tmp/report.txt", PreviewKind::FileMeta),
        (ActionKind::OpenFile, "/tmp/photo.PNG", PreviewKind::Image),
        (ActionKind::RunScript, "echo hi", PreviewKind::Text),
        (ActionKind::OpenUrl, "https://example.com/a", PreviewKind::Url),
        (ActionKind::SystemSetting, "unused", PreviewKind::Text),
        (ActionKind::Custom, "unused", PreviewKind::Text),
    ];
    let mut digests = HashSet::<PreviewDigest>::new();
    for (action, subtitle, expected_kind) in cases {
        let content = preview_for_command(&command(action, subtitle));
        assert_eq!(content.kind, expected_kind, "{action:?}/{subtitle}");
        assert!(!content.title.is_empty());
        assert!(!content.body.is_empty());
        assert!(digests.insert(content.digest()), "duplicate digest for {action:?}/{subtitle}");
    }
    assert_eq!(digests.len(), cases.len());

    // The cheap classifier agrees with the full builder for file paths.
    assert_eq!(preview_kind_for_path("/tmp/photo.png"), PreviewKind::Image);
    assert_eq!(preview_kind_for_path("dir/note.md"), PreviewKind::FileMeta);
    assert_eq!(preview_kind_for_path("  "), PreviewKind::None);
    assert_eq!(
        preview_for_command(&command(ActionKind::OpenFile, "dir/a.gif")).kind,
        preview_kind_for_path("dir/a.gif")
    );
}

/// Overlong multi-byte text coming from a real `Command` is clamped on every
/// field and visibly marked, and the digest of that clamped content is finite.
#[test]
fn overlong_command_text_is_clamped_and_marked() {
    let long = "日本語🙂".repeat(400); // multi-byte scalars across every limit
    let cmd = Command::new("big-id", long.clone())
        .subtitle(long.clone())
        .category(long.clone())
        .keyword(long.clone())
        .action(ActionKind::RunScript);
    let content = preview_for_command(&cmd);

    assert!(content.title.chars().count() <= MAX_TITLE_CHARS);
    assert!(content.subtitle.chars().count() <= MAX_SUBTITLE_CHARS);
    assert!(content.body.chars().count() <= MAX_BODY_CHARS);
    assert!(content.lines.len() <= MAX_LINES);
    assert!(content.lines.iter().all(|line| line.chars().count() <= MAX_LINE_CHARS));
    assert!(content.tags.iter().all(|tag| tag.chars().count() <= MAX_TAG_CHARS));

    // Truncation is visible on the fields that actually carried the long text.
    for field in [&content.title, &content.subtitle, &content.body] {
        assert!(field.ends_with(TRUNCATION_MARKER), "no marker on {field:?}");
    }
    assert!(
        content.lines.iter().any(|line| line.starts_with("source: ") && line.ends_with(TRUNCATION_MARKER))
    );
    assert!(content.tags[0].ends_with(TRUNCATION_MARKER)); // long keyword from base_tags

    assert_eq!(content.digest().to_hex().len(), 32);
    assert_eq!(content.digest().as_bytes().len(), 16);
}

/// Equal content hashes equal (via both the convenience and raw entry points),
/// while a single changed character or a changed kind changes the digest.
#[test]
fn digest_is_stable_for_equal_content_and_sensitive_to_change() {
    let a = command(ActionKind::LaunchApp, "unused");
    let same = command(ActionKind::LaunchApp, "unused");
    assert_eq!(digest_for_command(&a), digest_for_command(&a.clone()));
    assert_eq!(digest_for_command(&a), digest_for_command(&same));
    assert_eq!(
        content_digest(&preview_for_command(&a)),
        preview_for_command(&a).digest()
    );
    assert_eq!(preview_for_command(&a).digest().to_hex(), preview_for_command(&a).digest().to_hex());

    let changed_title = Command::new("cmd-1", "Preview title!");
    let changed = changed_title
        .subtitle("unused")
        .category("Utilities")
        .keyword("alpha")
        .icon('◆')
        .action(ActionKind::LaunchApp)
        .weight(3);
    assert_ne!(digest_for_command(&a), digest_for_command(&changed));

    // Identical text, different kind: the kind string is part of the digest.
    let text = PreviewBuilder::new(PreviewKind::Text).title("Same").body("Same").build();
    let url = PreviewBuilder::new(PreviewKind::Url).title("Same").body("Same").build();
    assert_ne!(content_digest(&text), content_digest(&url));
    assert_ne!(PreviewContent::empty().digest(), text.digest());
}

/// Tags built from a command's category and keywords never exceed `MAX_TAGS`,
/// are each clamped to `MAX_TAG_CHARS`, and blank entries are dropped.
#[test]
fn tags_derived_from_a_command_are_finite_and_drop_blanks() {
    let many: Vec<String> = (0..200).map(|index| format!("k{index}-{}", "y".repeat(50))).collect();
    let cmd = Command::new("id", "Title")
        .category("  ") // blank category must be dropped
        .keywords(many)
        .action(ActionKind::Custom);
    let content = preview_for_command(&cmd);

    assert_eq!(content.tags.len(), MAX_TAGS);
    assert!(content.tags.iter().all(|tag| tag.chars().count() <= MAX_TAG_CHARS));
    assert!(content.tags.iter().all(|tag| !tag.trim().is_empty()), "no blank tags");
    assert!(content.tags.iter().all(|tag| tag.ends_with(TRUNCATION_MARKER)));
}
