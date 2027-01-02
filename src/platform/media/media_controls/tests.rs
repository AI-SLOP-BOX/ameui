use super::*;
use std::sync::Mutex;

static TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn native_backend_publishes_and_queues_commands() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    while native_media_session().poll_command().is_some() {}
    let backend = NativeMediaControlsBackend;
    let meta = MediaMetadata {
        title: "Song".into(),
        artist: Some("Artist".into()),
        album: Some("Album".into()),
        duration_ms: Some(120_000),
        artwork_url: None,
    };
    backend.set_metadata(&meta);
    assert_eq!(native_media_session().last_metadata(), meta);
    backend.set_playback_state(MediaPlaybackState::Playing, Some(1_000));
    assert_eq!(
        native_media_session().last_playback(),
        (MediaPlaybackState::Playing, Some(1_000))
    );
    push_media_command(MediaCommand::Next);
    assert_eq!(backend.poll_command(), Some(MediaCommand::Next));
    assert_eq!(backend.poll_command(), None);
}

#[test]
fn command_codes_roundtrip() {
    assert_eq!(media_command_from_code(1, -1), Some(MediaCommand::Play));
    assert_eq!(
        media_command_from_code(3, -1),
        Some(MediaCommand::TogglePlayPause)
    );
    assert_eq!(media_command_from_code(4, -1), Some(MediaCommand::Next));
    assert_eq!(media_command_from_code(5, -1), Some(MediaCommand::Previous));
    assert_eq!(
        media_command_from_code(6, 42),
        Some(MediaCommand::SeekToMs(42))
    );
    assert_eq!(media_command_from_code(6, -1), None);
    assert_eq!(media_command_from_code(99, 0), None);
    assert_eq!(media_command_to_code(MediaCommand::Pause), 2);
}
