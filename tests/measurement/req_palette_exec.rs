//! Pins for the palette's real command execution (exec.rs) and the new
//! ViewMode / directory-history behaviour. Kept in a separate file so the
//! original req_palette.rs stays at exactly 800 lines.

#[path = "../../examples/palette/exec.rs"]
mod exec;

use std::path::Path;

use crate::model::{COMMANDS, PaletteState, Section, ViewMode, command_status};

#[test]
fn real_commands_no_longer_advertise_interactive_or_dry_run() {
    let real = [
        "app.search_files",
        "app.recent",
        "app.quick_actions",
        "git.status",
        "git.log",
        "git.diff",
        "nav.go_home",
        "nav.go_desktop",
        "nav.go_settings",
        "nav.back",
        "nav.forward",
        "file.markdown",
        "file.image",
        "file.database",
        "file.table",
        "settings.open",
        "settings.appearance",
        "settings.shortcuts",
        "settings.notifications",
        "settings.account",
        "media.play",
        "media.wifi",
        "action.refresh",
        "action.copy_path",
    ];
    for id in real {
        let status = command_status(id);
        assert!(
            !status.contains("Interactive") && !status.contains("Dry run"),
            "{id} really runs but still says: {status}"
        );
    }
}

#[test]
fn unsafe_commands_still_refuse_without_pretending() {
    for id in [
        "git.commit",
        "git.push",
        "git.pull",
        "git.branch",
        "action.trash",
        "file.rename",
        "file.archive",
        "action.new_file",
        "action.duplicate",
        "media.lock",
    ] {
        let status = command_status(id);
        assert!(
            status.contains("No safe automatic execution"),
            "{id} must refuse unsafe execution, got: {status}"
        );
        let outcome = exec::command_outcome(id);
        assert!(!outcome.ok, "{id} must not report success");
    }
}

#[test]
fn every_catalog_command_has_an_honest_status() {
    let mut missing = Vec::new();
    for command in COMMANDS {
        let status = command_status(command.id);
        if status.is_empty() || status.contains("Dry run") {
            missing.push(command.id);
        }
    }
    assert!(missing.is_empty(), "commands without honest status: {missing:?}");
}

#[test]
fn view_mode_filters_hits_without_touching_the_default() {
    let mut state = PaletteState::new();
    assert_eq!(state.view_mode, ViewMode::All);
    let all = state.hits().len();
    assert!(all > 0);

    let file = crate::model::index_dir(Path::new("."));
    let path = file.first().map(|f| f.path.clone()).unwrap_or_default();
    state.set_files(vec![crate::model::FileHit {
        name: "recent-one.txt".to_owned(),
        path: path.clone(),
        is_dir: false,
        icon: "file_text",
    }], None);
    state.note_use(&path);
    state.set_view_mode(ViewMode::Recent);
    let recent = state.hits();
    assert!(!recent.is_empty(), "recent view must show remembered files");
    assert!(
        recent.iter().all(|hit| hit.section == Section::Recent),
        "recent view leaked non-recent rows"
    );

    state.set_view_mode(ViewMode::Actions);
    let actions = state.hits();
    assert!(!actions.is_empty(), "actions view must show commands");
    assert!(
        actions.iter().all(|hit| hit.section == Section::Commands),
        "actions view leaked non-command rows"
    );

    state.set_view_mode(ViewMode::All);
    assert_eq!(state.hits().len(), all, "returning to All is lossless");
}
