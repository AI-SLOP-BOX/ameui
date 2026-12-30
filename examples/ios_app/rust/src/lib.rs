//! Minimal iOS starter showing host-hook registration around an embedded Ame
//! program. Replace the placeholder adapters with Swift/Objective-C shims that
//! forward to UIKit APIs; see `examples/ios_app/README.md`.

use std::sync::Arc;

use ame_ui::platform::{
    BackgroundTaskBackend, BackgroundTaskHandle, Permission, PermissionBackend, PermissionStatus,
    SceneLifecycleBackend, ScenePhase, SplashScreenBackend, register_host_background_task_backend,
    register_host_permission_backend, register_host_scene_lifecycle_backend,
    register_host_splash_screen_backend,
};

struct IosSceneLifecycle;

impl SceneLifecycleBackend for IosSceneLifecycle {
    fn current_phase(&self) -> ScenePhase {
        ScenePhase::DidBecomeActive
    }
}

struct IosSplashScreen;

impl SplashScreenBackend for IosSplashScreen {
    fn hold(&self) {}
    fn hide(&self) {}
}

struct IosPermissions;

impl PermissionBackend for IosPermissions {
    fn check(&self, _permission: Permission) -> PermissionStatus {
        PermissionStatus::NotDetermined
    }

    fn request(&self, _permission: Permission) -> PermissionStatus {
        PermissionStatus::Denied
    }
}

struct IosBackgroundTask;

impl BackgroundTaskBackend for IosBackgroundTask {
    fn begin_task(&self, name: &str) -> Result<BackgroundTaskHandle, String> {
        Err(format!("wire UIApplication.beginBackgroundTask for {name}"))
    }

    fn end_task(&self, _handle: &BackgroundTaskHandle) -> Result<(), String> {
        Ok(())
    }
}

fn register_host_adapters() {
    register_host_scene_lifecycle_backend(Some(Arc::new(IosSceneLifecycle)));
    register_host_splash_screen_backend(Some(Arc::new(IosSplashScreen)));
    register_host_permission_backend(Some(Arc::new(IosPermissions)));
    register_host_background_task_backend(Some(Arc::new(IosBackgroundTask)));
}

fn main() {
    register_host_adapters();
    let program = ame_ui::lang::compile("main.ame", include_str!("main.ame"))
        .expect("starter Ame program failed to compile");
    if let Err(error) = program.run() {
        panic!("Ame iOS runtime failed: {error}");
    }
}
