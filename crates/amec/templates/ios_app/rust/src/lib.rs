//! Minimal iOS starter showing host-hook registration around an embedded Ame
//! program. The exported C entry point [`ame_ios_main`] is what the Xcode app
//! target (or the reference `AmeHostBridge.swift`) calls; the plugin adapters
//! below forward to Swift shims. See `examples/ios_app/README.md`.

use std::ffi::{CString, c_char};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use ame_ui::platform::{
    BackgroundTaskBackend, BackgroundTaskHandle, Permission, PermissionBackend, PermissionStatus,
    SceneLifecycleBackend, ScenePhase, SplashScreenBackend, TalkBackAction, TalkBackBridge,
    TalkBackNode, register_host_background_task_backend, register_host_permission_backend,
    register_host_scene_lifecycle_backend, register_host_splash_screen_backend,
    register_host_talkback_bridge,
};

// C ABI provided by the Swift host (see `swift/AmeHostBridge.swift`).
unsafe extern "C" {
    fn ame_ios_request_permission(permission: i32);
    fn ame_ios_begin_background_task(name: *const c_char) -> u32;
    fn ame_ios_end_background_task(handle: u32);
    fn ame_ios_accessibility_announce(text: *const c_char) -> i32;
}

const PERMISSION_COUNT: usize = 7;

fn permission_code(permission: Permission) -> i32 {
    match permission {
        Permission::Camera => 0,
        Permission::Microphone => 1,
        Permission::Photos => 2,
        Permission::Location => 3,
        Permission::Notifications => 4,
        Permission::Contacts => 5,
        Permission::Calendar => 6,
    }
}

fn permission_from_code(code: i32) -> Option<Permission> {
    match code {
        0 => Some(Permission::Camera),
        1 => Some(Permission::Microphone),
        2 => Some(Permission::Photos),
        3 => Some(Permission::Location),
        4 => Some(Permission::Notifications),
        5 => Some(Permission::Contacts),
        6 => Some(Permission::Calendar),
        _ => None,
    }
}

fn status_from_code(code: i32) -> PermissionStatus {
    match code {
        0 => PermissionStatus::Granted,
        1 => PermissionStatus::Denied,
        2 => PermissionStatus::PermanentlyDenied,
        _ => PermissionStatus::NotDetermined,
    }
}

const fn code_from_status(status: PermissionStatus) -> i32 {
    match status {
        PermissionStatus::Granted => 0,
        PermissionStatus::Denied => 1,
        PermissionStatus::PermanentlyDenied => 2,
        PermissionStatus::NotDetermined => 3,
    }
}

fn phase_from_code(code: i32) -> ScenePhase {
    match code {
        0 => ScenePhase::WillConnect,
        1 => ScenePhase::DidBecomeActive,
        2 => ScenePhase::WillResignActive,
        3 => ScenePhase::DidEnterBackground,
        4 => ScenePhase::WillEnterForeground,
        _ => ScenePhase::DidDisconnect,
    }
}

const fn code_from_phase(phase: ScenePhase) -> i32 {
    match phase {
        ScenePhase::WillConnect => 0,
        ScenePhase::DidBecomeActive => 1,
        ScenePhase::WillResignActive => 2,
        ScenePhase::DidEnterBackground => 3,
        ScenePhase::WillEnterForeground => 4,
        ScenePhase::DidDisconnect => 5,
    }
}

// Scene phase updates pushed by the Swift `UISceneDelegate` shim.
static SCENE_PHASE: AtomicU8 = AtomicU8::new(code_from_phase(ScenePhase::DidBecomeActive) as u8);

// Permission results pushed by the Swift permission shim. The default state
// is `NotDetermined`, matching a fresh iOS install.
static PERMISSION_STATUSES: Mutex<[u8; PERMISSION_COUNT]> =
    Mutex::new([code_from_status(PermissionStatus::NotDetermined) as u8; PERMISSION_COUNT]);

fn permission_status(permission: Permission) -> PermissionStatus {
    let index = permission_code(permission).clamp(0, PERMISSION_COUNT as i32 - 1) as usize;
    PERMISSION_STATUSES
        .lock()
        .map(|statuses| status_from_code(i32::from(statuses[index])))
        .unwrap_or(PermissionStatus::NotDetermined)
}

struct IosSceneLifecycle;

impl SceneLifecycleBackend for IosSceneLifecycle {
    fn current_phase(&self) -> ScenePhase {
        phase_from_code(i32::from(SCENE_PHASE.load(Ordering::Relaxed)))
    }
}

struct IosSplashScreen;

impl SplashScreenBackend for IosSplashScreen {
    fn hold(&self) {}
    fn hide(&self) {}
}

struct IosPermissions;

impl PermissionBackend for IosPermissions {
    fn check(&self, permission: Permission) -> PermissionStatus {
        permission_status(permission)
    }

    fn request(&self, permission: Permission) -> PermissionStatus {
        // The UIKit prompt is asynchronous; Swift calls
        // `ame_ios_set_permission_status` from the completion handler, so this
        // returns the last reported status until the system answers.
        // SAFETY: the Swift shim fixes the exported permission-request ABI and takes only an integer code.
        unsafe { ame_ios_request_permission(permission_code(permission)) };
        permission_status(permission)
    }
}

struct IosBackgroundTask;

impl BackgroundTaskBackend for IosBackgroundTask {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
        let c_name = CString::new(name)
            .map_err(|_| "background task name contains an interior NUL".to_owned())?;
        // SAFETY: `c_name` is a NUL-terminated CString that stays alive for the synchronous FFI call.
        let id = unsafe { ame_ios_begin_background_task(c_name.as_ptr()) };
        if id == 0 {
            return Err(format!(
                "UIApplication.beginBackgroundTask rejected {name:?}"
            ));
        }
        Ok(BackgroundTaskHandle {
            id: u64::from(id),
            name: name.to_owned(),
        })
    }

    fn end_task(&self, handle: &BackgroundTaskHandle) -> Result<(), String> {
        let id = u32::try_from(handle.id).map_err(|_| {
            format!(
                "background task id {} does not fit a UIBackgroundTaskIdentifier",
                handle.id
            )
        })?;
        // SAFETY: the exported end-task shim takes only the previously returned task identifier.
        unsafe { ame_ios_end_background_task(id) };
        Ok(())
    }
}

struct IosVoiceOver;

impl TalkBackBridge for IosVoiceOver {
    fn announce(&self, text: &str) -> bool {
        let Ok(c_text) = CString::new(text) else {
            return false;
        };
        // SAFETY: `c_text` is a NUL-terminated CString alive for the synchronous FFI call.
        unsafe { ame_ios_accessibility_announce(c_text.as_ptr()) != 0 }
    }

    fn update_nodes(&self, _nodes: &[TalkBackNode]) -> usize {
        // VoiceOver reads the accesskit tree directly on iOS.
        0
    }

    fn perform_action(&self, _node_id: u64, _action: TalkBackAction) -> bool {
        false
    }
}

fn register_host_adapters() {
    register_host_scene_lifecycle_backend(Some(Arc::new(IosSceneLifecycle)));
    register_host_splash_screen_backend(Some(Arc::new(IosSplashScreen)));
    register_host_permission_backend(Some(Arc::new(IosPermissions)));
    register_host_background_task_backend(Some(Arc::new(IosBackgroundTask)));
    register_host_talkback_bridge(Some(Arc::new(IosVoiceOver)));
}

/// Registers the host adapters and runs the embedded starter program.
pub fn run_starter() -> Result<(), String> {
    register_host_adapters();
    let program = ame_ui::lang::compile("main.ame", include_str!("main.ame"))
        .map_err(|error| format!("starter Ame program failed to compile: {error}"))?;
    program
        .run()
        .map_err(|error| format!("Ame iOS runtime failed: {error}"))
}

/// C-ABI entry point for the Xcode app target.
///
/// Returns `0` on success, `1` when the embedded program fails to compile or
/// run, and `2` when the runtime panicked. Panics are caught here because
/// unwinding across the `extern "C"` boundary is undefined behaviour.
#[unsafe(no_mangle)]
pub extern "C" fn ame_ios_main() -> i32 {
    match std::panic::catch_unwind(run_starter) {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            eprintln!("{error}");
            1
        }
        Err(_) => {
            eprintln!("Ame iOS runtime panicked");
            2
        }
    }
}

/// Reports a `UIScene` lifecycle transition from the Swift scene delegate.
#[unsafe(no_mangle)]
pub extern "C" fn ame_ios_set_scene_phase(phase: i32) {
    SCENE_PHASE.store(
        code_from_phase(phase_from_code(phase)) as u8,
        Ordering::Relaxed,
    );
}

/// Reports the result of a permission prompt back to [`IosPermissions`].
#[unsafe(no_mangle)]
pub extern "C" fn ame_ios_set_permission_status(permission: i32, status: i32) {
    let Some(permission) = permission_from_code(permission) else {
        return;
    };
    let index = permission_code(permission) as usize;
    if let Ok(mut statuses) = PERMISSION_STATUSES.lock() {
        statuses[index] = code_from_status(status_from_code(status)) as u8;
    }
}
