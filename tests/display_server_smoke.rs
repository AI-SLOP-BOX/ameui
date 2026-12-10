//! Cross-OS contract and live X11 / Wayland display-server smoke tests.
//!
//! - Always verifies OS capability matrix and platform-handle contracts.
//! - When `DISPLAY` or `WAYLAND_DISPLAY` is present (e.g. under `xvfb-run` or
//!   `weston --backend=headless-backend.so`), opens a real `winit` window,
//!   verifies `PlatformWindowHandle::from_winit_window`, and exercises a live
//!   redraw cycle against the active display server. Set
//!   `AMEUI_REQUIRE_DISPLAY_SERVER=1` in CI to fail if no display server is
//!   available.

use ame_ui::app::PlatformWindowHandle;
use ame_ui::os_feature_matrix::{Capability, OsKind, diagnose_gaps, support};

#[test]
fn cross_os_platform_matrix_contracts_cover_every_target() {
    for os in OsKind::ALL {
        let gaps = diagnose_gaps(Capability::ALL, os);
        for gap in &gaps {
            assert!(!gap.capability.as_str().is_empty());
        }
    }

    assert!(support(OsKind::MacOS, Capability::NativeMenu));
    assert!(support(OsKind::Windows, Capability::NativeMenu));
    assert!(!support(OsKind::Linux, Capability::NativeMenu));
    assert!(!support(OsKind::Web, Capability::DynamicTray));

    assert_eq!(PlatformWindowHandle::Unsupported.as_u64(), 0);
    assert_eq!(PlatformWindowHandle::X11Window(42).as_u64(), 42);
    assert_eq!(PlatformWindowHandle::WaylandSurface(99).as_u64(), 99);
}

#[cfg(target_os = "linux")]
#[test]
fn live_display_server_window_and_handle_smoke() {
    use winit::application::ApplicationHandler;
    use winit::event::WindowEvent;
    use winit::event_loop::{ActiveEventLoop, EventLoop};
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    use winit::platform::x11::EventLoopBuilderExtX11;
    use winit::window::{Window, WindowAttributes, WindowId};

    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let has_x11 = std::env::var_os("DISPLAY").is_some();
    let required = std::env::var_os("AMEUI_REQUIRE_DISPLAY_SERVER").is_some();

    if !has_wayland && !has_x11 {
        if required {
            panic!(
                "AMEUI_REQUIRE_DISPLAY_SERVER is set, but neither DISPLAY nor WAYLAND_DISPLAY is available"
            );
        }
        return;
    }

    struct SmokeApp {
        expect_wayland: bool,
        verified_handle: Option<PlatformWindowHandle>,
        saw_redraw: bool,
        window: Option<Window>,
    }

    impl ApplicationHandler for SmokeApp {
        fn resumed(&mut self, event_loop: &ActiveEventLoop) {
            let attrs = WindowAttributes::default()
                .with_title("ameui-display-smoke")
                .with_inner_size(winit::dpi::LogicalSize::new(320.0, 240.0));
            let window = event_loop
                .create_window(attrs)
                .expect("failed to create live winit window on display server");
            let scale = window.scale_factor();
            assert!(scale.is_finite() && scale > 0.0, "invalid scale: {scale}");

            let handle = PlatformWindowHandle::from_winit_window(&window);
            if self.expect_wayland {
                assert!(
                    matches!(handle, PlatformWindowHandle::WaylandSurface(ptr) if ptr != 0),
                    "expected non-zero WaylandSurface handle, got {handle:?}"
                );
            } else {
                assert!(
                    matches!(handle, PlatformWindowHandle::X11Window(id) if id != 0),
                    "expected non-zero X11Window handle, got {handle:?}"
                );
            }

            self.verified_handle = Some(handle);
            window.request_redraw();
            self.window = Some(window);
        }

        fn window_event(
            &mut self,
            event_loop: &ActiveEventLoop,
            _window_id: WindowId,
            event: WindowEvent,
        ) {
            match event {
                WindowEvent::RedrawRequested => {
                    self.saw_redraw = true;
                    event_loop.exit();
                }
                WindowEvent::CloseRequested => {
                    event_loop.exit();
                }
                _ => {}
            }
        }
    }

    let mut builder = EventLoop::builder();
    if has_wayland {
        EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
    } else {
        EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
    }

    let event_loop = builder
        .build()
        .expect("failed to build winit EventLoop on display server");
    let mut app = SmokeApp {
        expect_wayland: has_wayland,
        verified_handle: None,
        saw_redraw: false,
        window: None,
    };
    event_loop
        .run_app(&mut app)
        .expect("event_loop.run_app failed");
    assert!(
        app.verified_handle.is_some(),
        "resumed() did not run to verify the live window handle"
    );
    assert!(
        app.saw_redraw,
        "display server did not deliver RedrawRequested for the live window"
    );
}
