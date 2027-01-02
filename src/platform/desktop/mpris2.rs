//! Linux MPRIS2 (`org.mpris.MediaPlayer2` / `Player`) D-Bus adapter contract (#2655).
//!
//! The adapter mirrors [`MediaMetadata`] and playback state into MPRIS2
//! property names, parses incoming player method calls into queued commands,
//! and emits `PropertiesChanged` through `dbus-send` when a session bus is
//! reachable. Without a session bus it stays a safe no-op.

use super::media_controls::{
    MediaCommand, MediaControlsBackend, MediaMetadata, MediaPlaybackState,
};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Bus name prefix used for MPRIS2 player instances.
pub const MPRIS_BUS_PREFIX: &str = "org.mpris.MediaPlayer2.";
/// Object path exported by MPRIS2 players.
pub const MPRIS_OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
/// Player interface name.
pub const MPRIS_PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";

/// Transport command received from MPRIS2 clients or desktop media keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mpris2Command {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    Stop,
    Seek(i64),
}

impl Mpris2Command {
    /// Maps to the platform-agnostic media command, if representable.
    ///
    /// MPRIS2 `Seek` offsets are relative to `position_ms` (the current
    /// playback position), unlike `SetPosition` which is absolute.
    #[must_use]
    pub fn to_media_command(self, position_ms: Option<u64>) -> Option<MediaCommand> {
        match self {
            Self::Play => Some(MediaCommand::Play),
            Self::Pause => Some(MediaCommand::Pause),
            Self::PlayPause => Some(MediaCommand::TogglePlayPause),
            Self::Next => Some(MediaCommand::Next),
            Self::Previous => Some(MediaCommand::Previous),
            Self::Seek(offset) => {
                let current = position_ms.unwrap_or(0);
                let delta_ms = offset / 1000;
                let target = if delta_ms < 0 {
                    current.saturating_sub(delta_ms.unsigned_abs())
                } else {
                    current.saturating_add(delta_ms as u64)
                };
                Some(MediaCommand::SeekToMs(target))
            }
            Self::Stop => None,
        }
    }

    /// Parses an MPRIS2 method member name into a command.
    pub fn from_member(member: &str, seek_offset: Option<i64>) -> Result<Self, String> {
        match member {
            "Play" => Ok(Self::Play),
            "Pause" => Ok(Self::Pause),
            "PlayPause" => Ok(Self::PlayPause),
            "Next" => Ok(Self::Next),
            "Previous" => Ok(Self::Previous),
            "Stop" => Ok(Self::Stop),
            "Seek" => seek_offset
                .map(Self::Seek)
                .ok_or_else(|| "Seek requires an offset argument".to_string()),
            other => Err(format!("unknown MPRIS2 method: {other}")),
        }
    }
}

/// Validates an app identifier used as the MPRIS2 bus name suffix.
pub fn validate_mpris_app_id(app_id: &str) -> Result<(), String> {
    if app_id.is_empty()
        || app_id.len() > 64
        || !app_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("MPRIS2 app_id must be 1-64 ASCII letters, digits, '-' or '_'".to_string());
    }
    Ok(())
}

/// Returns the MPRIS2 bus name for `app_id`.
pub fn mpris_bus_name(app_id: &str) -> String {
    format!("{MPRIS_BUS_PREFIX}{app_id}")
}

/// Maps playback state to the MPRIS2 `PlaybackStatus` string.
#[must_use]
pub const fn mpris_playback_status(state: MediaPlaybackState) -> &'static str {
    match state {
        MediaPlaybackState::Playing => "Playing",
        MediaPlaybackState::Paused => "Paused",
        MediaPlaybackState::Stopped => "Stopped",
    }
}

fn gvariant_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('\'');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            ch => out.push(ch),
        }
    }
    out.push('\'');
    out
}

fn mpris_microseconds(value_ms: u64) -> i64 {
    i64::try_from(value_ms.saturating_mul(1000)).unwrap_or(i64::MAX)
}

/// Returns `(property, GVariant value)` pairs for the MPRIS2 metadata dict.
pub fn mpris_metadata_entries(metadata: &MediaMetadata) -> Vec<(&'static str, String)> {
    let mut entries = vec![
        ("xesam:title", gvariant_string(&metadata.title)),
        ("mpris:trackid", "@o '/org/ameui/track/0'".to_string()),
    ];
    if let Some(artist) = &metadata.artist {
        entries.push(("xesam:artist", format!("[{}]", gvariant_string(artist))));
    }
    if let Some(album) = &metadata.album {
        entries.push(("xesam:album", gvariant_string(album)));
    }
    if let Some(duration) = metadata.duration_ms {
        entries.push((
            "mpris:length",
            format!("int64 {}", mpris_microseconds(duration)),
        ));
    }
    if let Some(artwork) = &metadata.artwork_url {
        entries.push(("mpris:artUrl", gvariant_string(artwork)));
    }
    entries
}

/// Builds the `gdbus emit` arguments for a `PropertiesChanged` signal.
pub fn mpris_properties_changed_args(
    metadata: &MediaMetadata,
    state: MediaPlaybackState,
    position_ms: Option<u64>,
) -> Vec<String> {
    let mut entries: Vec<(String, String)> = vec![(
        "PlaybackStatus".to_string(),
        gvariant_string(mpris_playback_status(state)),
    )];
    if let Some(position) = position_ms {
        entries.push((
            "Position".to_string(),
            format!("int64 {}", mpris_microseconds(position)),
        ));
    }
    let metadata_entries = mpris_metadata_entries(metadata);
    let metadata_dict = metadata_entries
        .iter()
        .map(|(key, value)| format!("'{}': <{}>", key, value))
        .collect::<Vec<_>>()
        .join(", ");
    entries.push(("Metadata".to_string(), format!("{{{metadata_dict}}}")));
    let changed_properties = entries
        .iter()
        .map(|(key, value)| format!("'{}': <{}>", key, value))
        .collect::<Vec<_>>()
        .join(", ");
    vec![
        "emit".to_string(),
        "--session".to_string(),
        "--object-path".to_string(),
        MPRIS_OBJECT_PATH.to_string(),
        "--signal".to_string(),
        "org.freedesktop.DBus.Properties.PropertiesChanged".to_string(),
        gvariant_string(MPRIS_PLAYER_INTERFACE),
        format!("{{{changed_properties}}}"),
        "[]".to_string(),
    ]
}

/// Returns `true` when a D-Bus session bus address is configured.
#[must_use]
pub fn session_bus_available() -> bool {
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|value| !value.is_empty())
}

/// MPRIS2 adapter wrapping a [`MediaControlsBackend`] surface with a command queue.
pub struct Mpris2Adapter {
    app_id: String,
    metadata: Mutex<MediaMetadata>,
    state: Mutex<(MediaPlaybackState, Option<u64>)>,
    queue: Mutex<VecDeque<Mpris2Command>>,
    emit_signals: bool,
}

impl Mpris2Adapter {
    /// Creates an adapter for `app_id`. Signals are emitted only when a session
    /// bus is available.
    pub fn new(app_id: &str) -> Result<Self, String> {
        validate_mpris_app_id(app_id)?;
        Ok(Self {
            app_id: app_id.to_string(),
            metadata: Mutex::new(MediaMetadata::default()),
            state: Mutex::new((MediaPlaybackState::Stopped, None)),
            queue: Mutex::new(VecDeque::new()),
            emit_signals: session_bus_available(),
        })
    }

    /// MPRIS2 bus name owned by this adapter.
    #[must_use]
    pub fn bus_name(&self) -> String {
        mpris_bus_name(&self.app_id)
    }

    /// Feeds an incoming D-Bus method call into the command queue.
    pub fn handle_method_call(&self, member: &str, seek_offset: Option<i64>) -> Result<(), String> {
        let command = Mpris2Command::from_member(member, seek_offset)?;
        if let Ok(mut queue) = self.queue.lock() {
            if queue.len() < 64 {
                queue.push_back(command);
            }
        }
        Ok(())
    }

    /// Pops the next queued MPRIS2 command.
    pub fn poll_mpris_command(&self) -> Option<Mpris2Command> {
        self.queue.lock().ok().and_then(|mut q| q.pop_front())
    }

    /// Current published metadata.
    #[must_use]
    pub fn current_metadata(&self) -> MediaMetadata {
        self.metadata.lock().map(|m| m.clone()).unwrap_or_default()
    }

    /// Current playback state and position.
    #[must_use]
    pub fn current_playback(&self) -> (MediaPlaybackState, Option<u64>) {
        self.state
            .lock()
            .map(|s| *s)
            .unwrap_or((MediaPlaybackState::Stopped, None))
    }

    fn emit(&self, metadata: &MediaMetadata, state: MediaPlaybackState, position: Option<u64>) {
        if !self.emit_signals || !session_bus_available() {
            return;
        }
        let args = mpris_properties_changed_args(metadata, state, position);
        if let Err(error) = super::cli_runner::CliCommand::new("gdbus")
            .args(args)
            .timeout(std::time::Duration::from_secs(5))
            .run_checked()
        {
            eprintln!("MPRIS2 signal emission failed: {error}");
        }
    }
}

impl MediaControlsBackend for Mpris2Adapter {
    fn set_metadata(&self, metadata: &MediaMetadata) {
        if let Ok(mut guard) = self.metadata.lock() {
            *guard = metadata.clone();
        }
        let (state, position) = self.current_playback();
        self.emit(metadata, state, position);
    }

    fn set_playback_state(&self, state: MediaPlaybackState, position_ms: Option<u64>) {
        if let Ok(mut guard) = self.state.lock() {
            *guard = (state, position_ms);
        }
        let metadata = self.current_metadata();
        self.emit(&metadata, state, position_ms);
    }

    fn poll_command(&self) -> Option<MediaCommand> {
        let (_, position) = self.current_playback();
        while let Some(command) = self.poll_mpris_command() {
            if let Some(mapped) = command.to_media_command(position) {
                return Some(mapped);
            }
        }
        None
    }
}

/// Native MPRIS2 backend. Alias kept for symmetry with other platform modules.
pub type NativeMpris2Backend = Mpris2Adapter;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_bus_names_and_parses_commands() {
        assert!(validate_mpris_app_id("ameui").is_ok());
        assert!(validate_mpris_app_id("bad id").is_err());
        assert_eq!(mpris_bus_name("ameui"), "org.mpris.MediaPlayer2.ameui");
        assert_eq!(
            Mpris2Command::from_member("PlayPause", None),
            Ok(Mpris2Command::PlayPause)
        );
        assert_eq!(
            Mpris2Command::from_member("Seek", Some(2_000_000)),
            Ok(Mpris2Command::Seek(2_000_000))
        );
        assert!(Mpris2Command::from_member("Seek", None).is_err());
        assert!(Mpris2Command::from_member("Bogus", None).is_err());
        assert_eq!(
            Mpris2Command::Seek(2_000_000).to_media_command(None),
            Some(MediaCommand::SeekToMs(2000))
        );
        assert_eq!(
            Mpris2Command::Seek(2_000_000).to_media_command(Some(5_000)),
            Some(MediaCommand::SeekToMs(7_000))
        );
        assert_eq!(
            Mpris2Command::Seek(-5_000_000).to_media_command(Some(10_000)),
            Some(MediaCommand::SeekToMs(5_000))
        );
        assert_eq!(
            Mpris2Command::Seek(-5_000_000).to_media_command(Some(1_000)),
            Some(MediaCommand::SeekToMs(0))
        );
        assert_eq!(
            Mpris2Command::Seek(i64::MIN).to_media_command(Some(1_000)),
            Some(MediaCommand::SeekToMs(0))
        );
        assert_eq!(Mpris2Command::Stop.to_media_command(None), None);
        assert_eq!(
            mpris_playback_status(MediaPlaybackState::Playing),
            "Playing"
        );
    }

    #[test]
    fn publishes_metadata_and_queues_remote_commands() {
        let adapter = Mpris2Adapter::new("ameui").unwrap();
        let metadata = MediaMetadata {
            title: "Song \"One\"".into(),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
            duration_ms: Some(120_000),
            artwork_url: Some("https://example.com/art.png".into()),
        };
        let entries = mpris_metadata_entries(&metadata);
        assert!(
            entries
                .iter()
                .any(|(k, v)| *k == "xesam:title" && v == "'Song \"One\"'")
        );
        assert!(
            entries
                .iter()
                .any(|(k, v)| *k == "mpris:length" && v == "int64 120000000")
        );
        assert!(entries.iter().any(|(k, _)| *k == "mpris:artUrl"));
        assert!(entries.iter().any(|(k, _)| *k == "xesam:artist"));
        assert!(entries.iter().any(|(k, _)| *k == "xesam:album"));

        adapter.set_metadata(&metadata);
        adapter.set_playback_state(MediaPlaybackState::Playing, Some(500));
        assert_eq!(adapter.current_metadata(), metadata);
        assert_eq!(
            adapter.current_playback(),
            (MediaPlaybackState::Playing, Some(500))
        );

        adapter.handle_method_call("Pause", None).unwrap();
        adapter.handle_method_call("Seek", Some(3_000_000)).unwrap();
        assert_eq!(adapter.poll_command(), Some(MediaCommand::Pause));
        assert_eq!(adapter.poll_command(), Some(MediaCommand::SeekToMs(3500)));
        assert_eq!(adapter.poll_command(), None);
        assert!(adapter.handle_method_call("Nope", None).is_err());
    }

    #[test]
    fn build_properties_changed_signal() {
        let metadata = MediaMetadata::default();
        let args = mpris_properties_changed_args(&metadata, MediaPlaybackState::Paused, Some(1000));
        assert!(args.iter().any(|a| a.contains("'Paused'")));
        assert!(args.iter().any(|a| a.contains("int64 1000000")));
        assert!(
            args.iter()
                .any(|a| a == "org.freedesktop.DBus.Properties.PropertiesChanged")
        );
        assert!(args.iter().any(|a| a.contains("'Metadata': <{")));
    }

    #[test]
    fn clamps_int64_microsecond_gvariant_literals() {
        let metadata = MediaMetadata {
            title: "Long".into(),
            duration_ms: Some(u64::MAX),
            ..MediaMetadata::default()
        };
        let entries = mpris_metadata_entries(&metadata);
        assert!(
            entries
                .iter()
                .any(|(k, v)| *k == "mpris:length" && v == "int64 9223372036854775807")
        );
        let args =
            mpris_properties_changed_args(&metadata, MediaPlaybackState::Playing, Some(u64::MAX));
        assert!(args.iter().any(|a| a.contains("int64 9223372036854775807")));
        assert!(!args.iter().any(|a| a.contains("int64 18446744073709551")));
    }
}
