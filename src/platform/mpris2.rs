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
    #[must_use]
    pub fn to_media_command(self) -> Option<MediaCommand> {
        match self {
            Self::Play => Some(MediaCommand::Play),
            Self::Pause => Some(MediaCommand::Pause),
            Self::PlayPause => Some(MediaCommand::TogglePlayPause),
            Self::Next => Some(MediaCommand::Next),
            Self::Previous => Some(MediaCommand::Previous),
            Self::Seek(offset) => {
                let position = if offset < 0 {
                    0
                } else {
                    (offset / 1000) as u64
                };
                Some(MediaCommand::SeekToMs(position))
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

fn dbus_escape(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// Returns `(property, dbus-send value)` pairs for the MPRIS2 metadata dict.
pub fn mpris_metadata_entries(metadata: &MediaMetadata) -> Vec<(&'static str, String)> {
    let mut entries = vec![
        (
            "xesam:title",
            format!("string:\"{}\"", dbus_escape(&metadata.title)),
        ),
        (
            "mpris:trackid",
            "objectpath:\"/org/ameui/track/0\"".to_string(),
        ),
    ];
    if let Some(artist) = &metadata.artist {
        entries.push((
            "xesam:artist",
            format!("array:string:\"{}\"", dbus_escape(artist)),
        ));
    }
    if let Some(album) = &metadata.album {
        entries.push(("xesam:album", format!("string:\"{}\"", dbus_escape(album))));
    }
    if let Some(duration) = metadata.duration_ms {
        entries.push((
            "mpris:length",
            format!("int64:{}", duration.saturating_mul(1000)),
        ));
    }
    if let Some(artwork) = &metadata.artwork_url {
        entries.push((
            "mpris:artUrl",
            format!("string:\"{}\"", dbus_escape(artwork)),
        ));
    }
    entries
}

/// Builds the `dbus-send` arguments for a `PropertiesChanged` signal.
pub fn mpris_properties_changed_args(
    _metadata: &MediaMetadata,
    state: MediaPlaybackState,
    position_ms: Option<u64>,
) -> Vec<String> {
    let mut props = vec![(
        "PlaybackStatus".to_string(),
        format!("string:{}", mpris_playback_status(state)),
    )];
    if let Some(position) = position_ms {
        props.push((
            "Position".to_string(),
            format!("int64:{}", position.saturating_mul(1000)),
        ));
    }
    let mut dict = String::from("dict:string:variant:");
    for (index, (key, value)) in props.iter().enumerate() {
        if index > 0 {
            dict.push(',');
        }
        dict.push_str(&format!("{key},{value}"));
    }
    vec![
        "--session".to_string(),
        "--type=signal".to_string(),
        MPRIS_OBJECT_PATH.to_string(),
        format!("org.freedesktop.DBus.Properties.PropertiesChanged"),
        format!("string:{MPRIS_PLAYER_INTERFACE}"),
        dict,
        "array:string:".to_string(),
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
        let _ = super::cli_runner::CliCommand::new("dbus-send")
            .args(args)
            .timeout(std::time::Duration::from_secs(5))
            .run();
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
        while let Some(command) = self.poll_mpris_command() {
            if let Some(mapped) = command.to_media_command() {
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
            Mpris2Command::Seek(2_000_000).to_media_command(),
            Some(MediaCommand::SeekToMs(2000))
        );
        assert_eq!(Mpris2Command::Stop.to_media_command(), None);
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
                .any(|(k, v)| *k == "xesam:title" && v.contains("Song \\\"One\\\""))
        );
        assert!(
            entries
                .iter()
                .any(|(k, v)| *k == "mpris:length" && v == "int64:120000000")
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
        assert_eq!(adapter.poll_command(), Some(MediaCommand::SeekToMs(3000)));
        assert_eq!(adapter.poll_command(), None);
        assert!(adapter.handle_method_call("Nope", None).is_err());
    }

    #[test]
    fn build_properties_changed_signal() {
        let metadata = MediaMetadata::default();
        let args = mpris_properties_changed_args(&metadata, MediaPlaybackState::Paused, Some(1000));
        assert!(args.iter().any(|a| a.contains("string:Paused")));
        assert!(args.iter().any(|a| a.contains("int64:1000000")));
        assert!(
            args.iter()
                .any(|a| a == "org.freedesktop.DBus.Properties.PropertiesChanged")
        );
    }
}
