//! OS media controls / Now Playing integration contract.
//!
//! Covers Linux MPRIS D-Bus, Windows SMTC, macOS/iOS
//! `MPNowPlayingInfoCenter` / `MPRemoteCommandCenter`, and Android `MediaSession`.

/// Current playback state reported to the OS Now Playing surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MediaPlaybackState {
    #[default]
    Stopped,
    Playing,
    Paused,
}

impl MediaPlaybackState {
    /// Returns `true` when media is actively playing.
    #[must_use]
    pub const fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }

    /// Toggles between `Playing` and `Paused` (starting playback when `Stopped`).
    #[must_use]
    pub const fn toggle(self) -> Self {
        match self {
            Self::Playing => Self::Paused,
            Self::Stopped | Self::Paused => Self::Playing,
        }
    }
}

/// Now Playing metadata published to the host OS.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MediaMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
    pub artwork_url: Option<String>,
}

impl MediaMetadata {
    /// Returns `true` when no title text is present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.trim().is_empty()
    }
}

/// Transport control command delivered by the host OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaCommand {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    SeekToMs(u64),
}

/// Host backend contract for publishing metadata and polling media commands.
pub trait MediaControlsBackend {
    /// Updates the OS Now Playing metadata.
    fn set_metadata(&self, metadata: &MediaMetadata);

    /// Updates the OS playback state and optional position in milliseconds.
    fn set_playback_state(&self, state: MediaPlaybackState, position_ms: Option<u64>);

    /// Polls the next queued remote transport command, if any.
    fn poll_command(&self) -> Option<MediaCommand>;
}

/// Default no-op media controls backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopMediaControlsBackend;

impl MediaControlsBackend for NoopMediaControlsBackend {
    fn set_metadata(&self, _metadata: &MediaMetadata) {}

    fn set_playback_state(&self, _state: MediaPlaybackState, _position_ms: Option<u64>) {}

    fn poll_command(&self) -> Option<MediaCommand> {
        None
    }
}

/// Runtime effect produced by applying a remote media command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaControlEffect {
    Play,
    Pause,
    SeekTo(u64),
    NextTrack,
    PreviousTrack,
}

/// Applies remote media commands to local playback state and exposes the
/// resulting runtime effect for the player host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaControlsController {
    metadata: MediaMetadata,
    state: MediaPlaybackState,
    position_ms: Option<u64>,
}

impl MediaControlsController {
    /// Creates an empty controller in the `Stopped` state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the current published metadata.
    #[must_use]
    pub fn metadata(&self) -> &MediaMetadata {
        &self.metadata
    }

    /// Returns the current playback state.
    #[must_use]
    pub const fn playback_state(&self) -> MediaPlaybackState {
        self.state
    }

    /// Returns the last reported playback position.
    #[must_use]
    pub const fn position_ms(&self) -> Option<u64> {
        self.position_ms
    }

    /// Updates metadata and pushes it to `backend`.
    pub fn set_metadata(&mut self, metadata: MediaMetadata, backend: &dyn MediaControlsBackend) {
        backend.set_metadata(&metadata);
        self.metadata = metadata;
    }

    /// Updates playback state/position and pushes them to `backend`.
    pub fn set_playback_state(
        &mut self,
        state: MediaPlaybackState,
        position_ms: Option<u64>,
        backend: &dyn MediaControlsBackend,
    ) {
        backend.set_playback_state(state, position_ms);
        self.state = state;
        self.position_ms = position_ms;
    }

    /// Applies one remote command, updating state and returning the effect.
    pub fn apply_command(&mut self, command: MediaCommand) -> MediaControlEffect {
        match command {
            MediaCommand::Play => {
                self.state = MediaPlaybackState::Playing;
                MediaControlEffect::Play
            }
            MediaCommand::Pause => {
                self.state = MediaPlaybackState::Paused;
                MediaControlEffect::Pause
            }
            MediaCommand::TogglePlayPause => match self.state.toggle() {
                MediaPlaybackState::Playing => {
                    self.state = MediaPlaybackState::Playing;
                    MediaControlEffect::Play
                }
                _ => {
                    self.state = MediaPlaybackState::Paused;
                    MediaControlEffect::Pause
                }
            },
            MediaCommand::SeekToMs(ms) => {
                self.position_ms = Some(ms);
                MediaControlEffect::SeekTo(ms)
            }
            MediaCommand::Next => MediaControlEffect::NextTrack,
            MediaCommand::Previous => MediaControlEffect::PreviousTrack,
        }
    }

    /// Drains all queued remote commands from `backend`, applying each in order.
    pub fn drain_commands(
        &mut self,
        backend: &dyn MediaControlsBackend,
    ) -> Vec<MediaControlEffect> {
        let mut effects = Vec::new();
        while let Some(command) = backend.poll_command() {
            effects.push(self.apply_command(command));
        }
        effects
    }
}

/// Host-queue media controls backend used by native adapters (MPRIS, SMTC,
/// `MPNowPlayingInfoCenter`/`MPRemoteCommandCenter`, Android `MediaSession`).
///
/// Native shims publish metadata/playback state into this backend and push
/// inbound transport commands; the runtime polls commands via
/// [`MediaControlsBackend::poll_command`].
#[derive(Debug, Default)]
pub struct HostMediaControlsBackend {
    metadata: std::sync::Mutex<MediaMetadata>,
    playback: std::sync::Mutex<(MediaPlaybackState, Option<u64>)>,
    commands: std::sync::Mutex<std::collections::VecDeque<MediaCommand>>,
    published_metadata: std::sync::atomic::AtomicUsize,
    published_state: std::sync::atomic::AtomicUsize,
}

impl HostMediaControlsBackend {
    /// Creates an empty host media controls backend.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes a transport command received from the OS Now Playing surface.
    pub fn push_command(&self, command: MediaCommand) {
        if let Ok(mut queue) = self.commands.lock() {
            queue.push_back(command);
        }
    }

    /// Returns the last metadata published to the host.
    #[must_use]
    pub fn last_metadata(&self) -> MediaMetadata {
        self.metadata
            .lock()
            .map(|meta| meta.clone())
            .unwrap_or_default()
    }

    /// Returns the last playback state published to the host.
    #[must_use]
    pub fn last_playback(&self) -> (MediaPlaybackState, Option<u64>) {
        self.playback.lock().map(|guard| *guard).unwrap_or_default()
    }

    /// Number of metadata updates received.
    #[must_use]
    pub fn metadata_updates(&self) -> usize {
        self.published_metadata
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Number of playback-state updates received.
    #[must_use]
    pub fn state_updates(&self) -> usize {
        self.published_state
            .load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl MediaControlsBackend for HostMediaControlsBackend {
    fn set_metadata(&self, metadata: &MediaMetadata) {
        if let Ok(mut slot) = self.metadata.lock() {
            *slot = metadata.clone();
        }
        self.published_metadata
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn set_playback_state(&self, state: MediaPlaybackState, position_ms: Option<u64>) {
        if let Ok(mut slot) = self.playback.lock() {
            *slot = (state, position_ms);
        }
        self.published_state
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    fn poll_command(&self) -> Option<MediaCommand> {
        self.commands.lock().ok()?.pop_front()
    }
}

/// Native media controls backend selected for this process.
pub fn native_media_controls_backend() -> HostMediaControlsBackend {
    HostMediaControlsBackend::new()
}

static NATIVE_MEDIA_SESSION: std::sync::OnceLock<HostMediaControlsBackend> =
    std::sync::OnceLock::new();

/// Returns the process-wide native media session state.
pub fn native_media_session() -> &'static HostMediaControlsBackend {
    NATIVE_MEDIA_SESSION.get_or_init(HostMediaControlsBackend::new)
}

/// Encodes a [`MediaCommand`] as a stable integer for the C-ABI / JNI bridge.
#[must_use]
pub const fn media_command_to_code(command: MediaCommand) -> i32 {
    match command {
        MediaCommand::Play => 1,
        MediaCommand::Pause => 2,
        MediaCommand::TogglePlayPause => 3,
        MediaCommand::Next => 4,
        MediaCommand::Previous => 5,
        MediaCommand::SeekToMs(ms) => {
            // Seek commands are encoded as `1000 + ms` by the bridge helpers.
            let _ = ms;
            6
        }
    }
}

/// Decodes a transport command code produced by the native Swift/Kotlin bridge.
#[must_use]
pub const fn media_command_from_code(code: i32, seek_ms: i64) -> Option<MediaCommand> {
    match code {
        1 => Some(MediaCommand::Play),
        2 => Some(MediaCommand::Pause),
        3 => Some(MediaCommand::TogglePlayPause),
        4 => Some(MediaCommand::Next),
        5 => Some(MediaCommand::Previous),
        6 if seek_ms >= 0 => Some(MediaCommand::SeekToMs(seek_ms as u64)),
        _ => None,
    }
}

/// Pushes a remote transport command received by the native media session.
pub fn push_media_command(command: MediaCommand) {
    native_media_session().push_command(command);
}

/// Native media controls backend selected for mobile hosts.
///
/// - iOS: forwards published metadata/state to the Swift `MPNowPlayingInfoCenter`
///   adapter (`swift/Mobile/AmeNowPlaying.swift`) and queues remote commands
///   coming back from `MPRemoteCommandCenter`.
/// - Android: publishes metadata and playback state to a platform `MediaSession`
///   through JNI and queues commands forwarded by the host adapter.
/// - Other targets: keeps the in-process queue only.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeMediaControlsBackend;

impl MediaControlsBackend for NativeMediaControlsBackend {
    fn set_metadata(&self, metadata: &MediaMetadata) {
        native_media_session().set_metadata(metadata);
        publish_native_metadata(metadata);
    }

    fn set_playback_state(&self, state: MediaPlaybackState, position_ms: Option<u64>) {
        native_media_session().set_playback_state(state, position_ms);
        publish_native_playback(state, position_ms);
    }

    fn poll_command(&self) -> Option<MediaCommand> {
        native_media_session().poll_command()
    }
}

fn publish_native_metadata(metadata: &MediaMetadata) {
    #[cfg(target_os = "ios")]
    {
        ios_now_playing_apply(metadata);
    }
    #[cfg(target_os = "android")]
    {
        android_publish_metadata(metadata);
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let _ = metadata;
    }
}

fn publish_native_playback(state: MediaPlaybackState, position_ms: Option<u64>) {
    #[cfg(target_os = "ios")]
    {
        let metadata = native_media_session().last_metadata();
        let _ = metadata;
        let raw = match state {
            MediaPlaybackState::Stopped => 0,
            MediaPlaybackState::Playing => 1,
            MediaPlaybackState::Paused => 2,
        };
        // SAFETY: implemented by the Swift Now Playing helper.
        unsafe {
            ame_ios_now_playing_set_state(raw, position_ms.map(|v| v as i64).unwrap_or(-1));
        }
    }
    #[cfg(target_os = "android")]
    {
        android_publish_playback(state, position_ms);
    }
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    {
        let _ = (state, position_ms);
    }
}

#[cfg(target_os = "ios")]
unsafe extern "C" {
    fn ame_ios_now_playing_set_metadata(
        title: *const std::os::raw::c_char,
        artist: *const std::os::raw::c_char,
        album: *const std::os::raw::c_char,
        duration_ms: i64,
    );
    fn ame_ios_now_playing_set_state(state: i32, position_ms: i64);
}

#[cfg(target_os = "ios")]
fn ios_now_playing_apply(metadata: &MediaMetadata) {
    let c_title = std::ffi::CString::new(metadata.title.as_str()).unwrap_or_default();
    let c_artist = metadata
        .artist
        .as_deref()
        .and_then(|v| std::ffi::CString::new(v).ok());
    let c_album = metadata
        .album
        .as_deref()
        .and_then(|v| std::ffi::CString::new(v).ok());
    // SAFETY: all pointers are valid for the duration of the call.
    unsafe {
        ame_ios_now_playing_set_metadata(
            c_title.as_ptr(),
            c_artist.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            c_album.as_ref().map_or(std::ptr::null(), |v| v.as_ptr()),
            metadata.duration_ms.map(|v| v as i64).unwrap_or(-1),
        );
    }
}

#[cfg(target_os = "android")]
type AndroidMediaSessionGlobal =
    std::sync::Arc<jni::objects::Global<jni::objects::JObject<'static>>>;

#[cfg(target_os = "android")]
static ANDROID_MEDIA_SESSION: std::sync::OnceLock<
    std::sync::Mutex<Option<jni::refs::Global<jni::objects::JObject<'static>>>>,
> = std::sync::OnceLock::new();

#[cfg(target_os = "android")]
fn android_media_session(
    env: &mut jni::Env<'_>,
) -> Option<jni::refs::Global<jni::objects::JObject<'static>>> {
    use jni::objects::{JObject, JValue};
    use jni::{jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let slot = ANDROID_MEDIA_SESSION.get_or_init(|| std::sync::Mutex::new(None));
    let existing = slot.lock().ok().and_then(|g| {
        g.as_ref()
            .and_then(|global| env.new_global_ref(global.as_obj()).ok())
    });
    if let Some(existing) = existing {
        return Some(existing);
    }
    let app = crate::platform::android::android_app()?;
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if act_ptr.is_null() {
        return None;
    }
    let activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
    let name: JObject = env.new_string("ame-ui").ok()?.into();
    let session = env
        .new_object(
            jni_str!("android/media/session/MediaSession"),
            jni_sig!("(Landroid/content/Context;Ljava/lang/String;)V"),
            &[JValue::Object(&*activity), JValue::Object(&name)],
        )
        .ok()?;
    if session.is_null() {
        return None;
    }
    let activated = env.call_method(
        &session,
        jni_str!("setActive"),
        jni_sig!("(Z)V"),
        &[JValue::Bool(true)],
    );
    if activated.is_err() || env.exception_check() {
        let _ = crate::platform::clear_and_describe_exception(env);
        let _ = env.call_method(&session, jni_str!("release"), jni_sig!("()V"), &[]);
        return None;
    }
    let mut guard = slot
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(existing) = guard.as_ref() {
        let _ = env.call_method(&session, jni_str!("release"), jni_sig!("()V"), &[]);
        return env.new_global_ref(existing.as_obj()).ok();
    }
    let cached = env.new_global_ref(&session).ok()?;
    *guard = Some(cached);
    env.new_global_ref(&session).ok()
}

#[cfg(target_os = "android")]
fn android_publish_metadata(metadata: &MediaMetadata) {
    use jni::objects::{JObject, JValue};
    use jni::{Env, JavaVM, jni_sig, jni_str};
    use std::mem::ManuallyDrop;

    let Some(app) = crate::platform::android::android_app() else {
        return;
    };
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    let act_ptr = app.activity_as_ptr().cast::<jni::sys::_jobject>();
    if vm_ptr.is_null() || act_ptr.is_null() {
        return;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    let title = metadata.title.clone();
    let artist = metadata.artist.clone().unwrap_or_default();
    let album = metadata.album.clone().unwrap_or_default();
    let duration_ms = metadata.duration_ms.map(|v| v as i64).unwrap_or(-1);
    let _ = vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
        let result = (|| -> Result<(), JniErr> {
            let _activity = ManuallyDrop::new(unsafe { JObject::from_raw(env, act_ptr) });
            let Some(session) = android_media_session(env) else {
                return Ok(());
            };
            let builder = env.new_object(
                jni_str!("android/media/MediaMetadata$Builder"),
                jni_sig!("()V"),
                &[],
            )?;
            let title: JObject = env.new_string(title)?.into();
            let title_key: JObject = env.new_string("android.media.metadata.TITLE")?.into();
            env.call_method(
                &builder,
                jni_str!("putString"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/media/MediaMetadata$Builder;"),
                &[
                    JValue::Object(&title_key),
                    JValue::Object(&title),
                ],
            )?;
            if !artist.is_empty() {
                let artist_key: JObject = env.new_string("android.media.metadata.ARTIST")?.into();
                let artist_val: JObject = env.new_string(artist)?.into();
                env.call_method(
                    &builder,
                    jni_str!("putString"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/media/MediaMetadata$Builder;"),
                    &[
                        JValue::Object(&artist_key),
                        JValue::Object(&artist_val),
                    ],
                )?;
            }
            if !album.is_empty() {
                let album_key: JObject = env.new_string("android.media.metadata.ALBUM")?.into();
                let album_val: JObject = env.new_string(album)?.into();
                env.call_method(
                    &builder,
                    jni_str!("putString"),
                    jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/media/MediaMetadata$Builder;"),
                    &[
                        JValue::Object(&album_key),
                        JValue::Object(&album_val),
                    ],
                )?;
            }
            if duration_ms >= 0 {
                let duration_key: JObject = env.new_string("android.media.metadata.DURATION")?.into();
                env.call_method(
                    &builder,
                    jni_str!("putLong"),
                    jni_sig!("(Ljava/lang/String;J)Landroid/media/MediaMetadata$Builder;"),
                    &[
                        JValue::Object(&duration_key),
                        JValue::Long(duration_ms),
                    ],
                )?;
            }
            let built = env.call_method(&builder, jni_str!("build"), jni_sig!("()Landroid/media/MediaMetadata;"), &[])?.l()?;
            env.call_method(
                session.as_obj(),
                jni_str!("setMetadata"),
                jni_sig!("(Landroid/media/MediaMetadata;)V"),
                &[JValue::Object(&built)],
            )?;
            Ok(())
        })();
        let _ = crate::platform::clear_and_describe_exception(env);
        result
    });
}

#[cfg(target_os = "android")]
fn android_publish_playback(state: MediaPlaybackState, position_ms: Option<u64>) {
    use jni::objects::JValue;
    use jni::{Env, JavaVM, jni_sig, jni_str};

    let Some(app) = crate::platform::android::android_app() else {
        return;
    };
    let vm_ptr = app.vm_as_ptr().cast::<jni::sys::JavaVM>();
    if vm_ptr.is_null() {
        return;
    }
    let vm = unsafe { JavaVM::from_raw(vm_ptr) };
    struct JniErr;
    impl From<jni::errors::Error> for JniErr {
        fn from(_: jni::errors::Error) -> Self {
            Self
        }
    }
    let (jni_state, position, playback_speed) = android_playback_state_args(state, position_ms);
    let actions: i64 = 0x0000_0001 | 0x0000_0002 | 0x0000_0010 | 0x0000_0020 | 0x0000_0100;
    let _ = vm.attach_current_thread(|env: &mut Env<'_>| -> Result<(), JniErr> {
        let result = (|| -> Result<(), JniErr> {
            let Some(session) = android_media_session(env) else {
                return Ok(());
            };
            let builder = env.new_object(
                jni_str!("android/media/session/PlaybackState$Builder"),
                jni_sig!("()V"),
                &[],
            )?;
            env.call_method(
                &builder,
                jni_str!("setState"),
                jni_sig!("(IJF)Landroid/media/session/PlaybackState$Builder;"),
                &[
                    JValue::Int(jni_state),
                    JValue::Long(position),
                    JValue::Float(playback_speed),
                ],
            )?;
            env.call_method(
                &builder,
                jni_str!("setActions"),
                jni_sig!("(J)Landroid/media/session/PlaybackState$Builder;"),
                &[JValue::Long(actions)],
            )?;
            let built = env
                .call_method(
                    &builder,
                    jni_str!("build"),
                    jni_sig!("()Landroid/media/session/PlaybackState;"),
                    &[],
                )?
                .l()?;
            env.call_method(
                session.as_obj(),
                jni_str!("setPlaybackState"),
                jni_sig!("(Landroid/media/session/PlaybackState;)V"),
                &[JValue::Object(&built)],
            )?;
            Ok(())
        })();
        let _ = crate::platform::clear_and_describe_exception(env);
        result
    });
}

#[cfg(any(target_os = "android", test))]
const PLAYBACK_POSITION_UNKNOWN: i64 = -1;

#[cfg(any(target_os = "android", test))]
fn android_playback_state_args(
    state: MediaPlaybackState,
    position_ms: Option<u64>,
) -> (i32, i64, f32) {
    // android.media.session.PlaybackState constants:
    // STATE_PLAYING = 3, STATE_PAUSED = 2, STATE_STOPPED = 1.
    let jni_state = match state {
        MediaPlaybackState::Playing => 3,
        MediaPlaybackState::Paused => 2,
        MediaPlaybackState::Stopped => 1,
    };
    let position = position_ms.map_or(PLAYBACK_POSITION_UNKNOWN, |v| {
        i64::try_from(v).unwrap_or(i64::MAX)
    });
    let playback_speed = if state.is_playing() { 1.0 } else { 0.0 };
    (jni_state, position, playback_speed)
}

/// C-ABI bridge used by native adapters to queue a remote transport command.
#[unsafe(no_mangle)]
pub extern "C" fn ame_media_controls_push_command(code: i32, seek_ms: i64) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(command) = media_command_from_code(code, seek_ms) {
            push_media_command(command);
        }
    }));
}

/// C-ABI bridge used by native adapters to pop the next queued command code.
#[unsafe(no_mangle)]
pub extern "C" fn ame_media_controls_poll_command() -> i32 {
    native_media_session()
        .poll_command()
        .map_or(0, media_command_to_code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_playback_state_args_match_the_jni_set_state_overload() {
        assert_eq!(
            android_playback_state_args(MediaPlaybackState::Playing, Some(1_500)),
            (3, 1_500, 1.0)
        );
        assert_eq!(
            android_playback_state_args(MediaPlaybackState::Paused, None),
            (2, PLAYBACK_POSITION_UNKNOWN, 0.0)
        );
        assert_eq!(
            android_playback_state_args(MediaPlaybackState::Stopped, Some(0)),
            (1, 0, 0.0)
        );
        assert_eq!(
            android_playback_state_args(MediaPlaybackState::Playing, Some(u64::MAX)),
            (3, i64::MAX, 1.0)
        );
    }
    #[test]
    fn noop_media_controls_handles_metadata_and_returns_no_commands() {
        let backend = NoopMediaControlsBackend;
        let meta = MediaMetadata {
            title: "Track 1".to_owned(),
            artist: Some("Artist".to_owned()),
            album: None,
            duration_ms: Some(180_000),
            artwork_url: None,
        };
        assert!(!meta.is_empty());
        assert!(MediaMetadata::default().is_empty());

        backend.set_metadata(&meta);
        backend.set_playback_state(MediaPlaybackState::Playing, Some(1_000));
        assert_eq!(backend.poll_command(), None);

        assert!(MediaPlaybackState::Playing.is_playing());
        assert_eq!(
            MediaPlaybackState::Playing.toggle(),
            MediaPlaybackState::Paused
        );
        assert_eq!(
            MediaPlaybackState::Stopped.toggle(),
            MediaPlaybackState::Playing
        );
    }

    #[test]
    fn applies_remote_commands_and_reflects_state_into_controller() {
        let backend = native_media_controls_backend();
        let mut controller = MediaControlsController::new();
        let meta = MediaMetadata {
            title: "Track 2".to_owned(),
            artist: Some("Artist".to_owned()),
            album: None,
            duration_ms: Some(120_000),
            artwork_url: None,
        };
        controller.set_metadata(meta.clone(), &backend);
        controller.set_playback_state(MediaPlaybackState::Playing, Some(500), &backend);
        assert_eq!(backend.last_metadata(), meta);
        assert_eq!(
            backend.last_playback(),
            (MediaPlaybackState::Playing, Some(500))
        );
        assert_eq!(backend.metadata_updates(), 1);
        assert_eq!(backend.state_updates(), 1);

        backend.push_command(MediaCommand::Pause);
        backend.push_command(MediaCommand::SeekToMs(42_000));
        backend.push_command(MediaCommand::TogglePlayPause);
        backend.push_command(MediaCommand::Next);
        backend.push_command(MediaCommand::Previous);
        let effects = controller.drain_commands(&backend);
        assert_eq!(
            effects,
            vec![
                MediaControlEffect::Pause,
                MediaControlEffect::SeekTo(42_000),
                MediaControlEffect::Play,
                MediaControlEffect::NextTrack,
                MediaControlEffect::PreviousTrack,
            ]
        );
        assert_eq!(controller.playback_state(), MediaPlaybackState::Playing);
        assert_eq!(controller.position_ms(), Some(42_000));
        assert!(controller.drain_commands(&backend).is_empty());

        assert_eq!(
            controller.apply_command(MediaCommand::Play),
            MediaControlEffect::Play
        );
        assert_eq!(
            controller.apply_command(MediaCommand::TogglePlayPause),
            MediaControlEffect::Pause
        );
        assert_eq!(controller.playback_state(), MediaPlaybackState::Paused);
        let noop = NoopMediaControlsBackend;
        noop.set_metadata(&meta);
        noop.set_playback_state(MediaPlaybackState::Stopped, None);
        assert_eq!(noop.poll_command(), None);
    }
}

#[cfg(test)]
mod native_backend_tests {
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
}
