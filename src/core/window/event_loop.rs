use super::*;

/// Starts the native winit event loop and displays the first Vello frame.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    run_with(|_| app)
}

pub fn run_with<A: App + 'static>(
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    let event_loop = EventLoop::<RuntimeEvent>::with_user_event().build()?;
    run_on_event_loop(event_loop, app_factory)
}

/// Start several independent app instances on one native event loop. The
/// factory receives one shared state context, so windows can share model state
/// while retaining independent layout, focus, input, and rendering state.
/// Returning an empty vector exits immediately without opening a window.
pub fn run_with_windows<A: App + 'static>(
    app_factory: impl FnOnce(&StateContext) -> Vec<A>,
) -> Result<(), winit::error::EventLoopError> {
    let event_loop = EventLoop::<RuntimeEvent>::with_user_event().build()?;
    let state_context = StateContext::default();
    let proxy = event_loop.create_proxy();
    install_platform_event_handlers(&proxy);
    state_context.bind(proxy.clone());
    let apps = app_factory(&state_context);
    if apps.is_empty() {
        return Ok(());
    }
    let windows: Vec<_> = apps
        .into_iter()
        .enumerate()
        .map(|(index, app)| {
            let view_state = state_context.view_state_store();
            let mut runtime =
                AmeApplication::new_with_id(app, state_context.clone(), view_state, index as u64);
            runtime.exit_on_close = false;
            runtime.managed_window_group = true;
            runtime.set_event_loop_proxy(proxy.clone());
            runtime
        })
        .collect();
    let next_app_id = windows.len() as u64;
    event_loop.run_app(&mut AmeWindowGroup {
        apps: windows,
        window_keys: HashMap::new(),
        modal_parent_apps: HashMap::new(),
        managed_drag: None,
        state_context: None,
        window_manager: None,
        window_factory: None,
        next_app_id,
        event_loop_proxy: Some(proxy),
    })
}

pub fn run_with_window_factory<A, I, K>(
    initial_keys: I,
    factory: impl FnMut(&StateContext, &str) -> A + 'static,
) -> Result<(), winit::error::EventLoopError>
where
    A: App + 'static,
    I: IntoIterator<Item = K>,
    K: Into<String>,
{
    let event_loop = EventLoop::<RuntimeEvent>::with_user_event().build()?;
    let state_context = StateContext::default();
    let proxy = event_loop.create_proxy();
    install_platform_event_handlers(&proxy);
    state_context.bind(proxy.clone());
    let manager_proxy = proxy.clone();
    let manager = WindowManager::new(move |command| {
        manager_proxy
            .send_event(RuntimeEvent::WindowCommand(command))
            .is_ok()
    });
    let mut factory = Box::new(factory);
    let mut apps = Vec::new();
    let mut window_keys = HashMap::new();
    for key in initial_keys.into_iter().map(Into::into) {
        if key.trim().is_empty() || window_keys.contains_key(&key) {
            continue;
        }
        let app_id = apps.len() as u64;
        let app = factory(&state_context, &key);
        let view_state = state_context.view_state_store();
        let mut runtime =
            AmeApplication::new_with_id(app, state_context.clone(), view_state, app_id);
        runtime.exit_on_close = false;
        runtime.managed_window_group = true;
        runtime.set_event_loop_proxy(proxy.clone());
        window_keys.insert(key, app_id);
        apps.push(runtime);
    }
    if apps.is_empty() {
        return Ok(());
    }
    manager.publish_open_keys(window_keys.keys().cloned());
    let next_app_id = window_keys.len() as u64;
    event_loop.run_app(&mut AmeWindowGroup {
        apps,
        window_keys,
        modal_parent_apps: HashMap::new(),
        managed_drag: None,
        state_context: Some(state_context),
        window_manager: Some(manager),
        window_factory: Some(factory),
        next_app_id,
        event_loop_proxy: Some(proxy),
    })
}

#[cfg(target_os = "android")]
pub fn run_android<A: App + 'static>(
    android_app: crate::app::AndroidApp,
    app: A,
) -> Result<(), winit::error::EventLoopError> {
    run_with_android(android_app, |_| app)
}

#[cfg(target_os = "android")]
pub fn run_with_android<A: App + 'static>(
    android_app: crate::app::AndroidApp,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    use winit::platform::android::EventLoopBuilderExtAndroid;

    let event_loop = EventLoop::<RuntimeEvent>::with_user_event()
        .with_android_app(android_app)
        .build()?;
    run_on_event_loop(event_loop, app_factory)
}

fn run_on_event_loop<A: App + 'static>(
    event_loop: EventLoop<RuntimeEvent>,
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    let state_context = StateContext::default();
    let proxy = event_loop.create_proxy();
    install_platform_event_handlers(&proxy);
    state_context.bind(proxy.clone());
    let app = app_factory(&state_context);
    let view_state = state_context.view_state_store();
    let mut application = AmeApplication::new(app, state_context, view_state);
    application.set_event_loop_proxy(proxy);
    event_loop.run_app(&mut application)
}

fn install_platform_event_handlers(_proxy: &EventLoopProxy<RuntimeEvent>) {
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    tray_icon::menu::MenuEvent::set_event_handler(Some({
        let menu_proxy = _proxy.clone();
        move |event: tray_icon::menu::MenuEvent| {
            let _ = menu_proxy.send_event(RuntimeEvent::NativeMenuAction(event.id.0));
        }
    }));
    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    tray_icon::TrayIconEvent::set_event_handler(Some({
        let tray_proxy = _proxy.clone();
        move |event: tray_icon::TrayIconEvent| {
            if let Some(app_id) = tray_activation_app_id(&event) {
                let _ = tray_proxy.send_event(RuntimeEvent::TrayIconActivated { app_id });
            }
        }
    }));
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
fn tray_activation_app_id(event: &tray_icon::TrayIconEvent) -> Option<u64> {
    let activates = matches!(
        event,
        tray_icon::TrayIconEvent::Click {
            button: tray_icon::MouseButton::Left,
            button_state: tray_icon::MouseButtonState::Up,
            ..
        } | tray_icon::TrayIconEvent::DoubleClick {
            button: tray_icon::MouseButton::Left,
            ..
        }
    );
    activates
        .then(|| event.id().0.strip_prefix("ame-app-")?.parse::<u64>().ok())
        .flatten()
}

#[cfg(test)]
mod native_menu_accelerator_tests {
    use crate::app::native_menu_accelerator;
    use crate::event::Shortcut;
    use muda::accelerator::Modifiers;

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[test]
    fn tray_activation_accepts_left_release_and_double_click_only_for_known_app_ids() {
        use super::tray_activation_app_id;
        use tray_icon::{
            MouseButton, MouseButtonState, TrayIconEvent, TrayIconId,
            dpi::{PhysicalPosition, PhysicalSize},
        };

        let click = |id: &str, button, button_state| TrayIconEvent::Click {
            id: TrayIconId::new(id),
            position: PhysicalPosition::new(20.0, 30.0),
            rect: tray_icon::Rect {
                position: PhysicalPosition::new(10.0, 10.0),
                size: PhysicalSize::new(16, 16),
            },
            button,
            button_state,
        };
        assert_eq!(
            tray_activation_app_id(&click(
                "ame-app-42",
                MouseButton::Left,
                MouseButtonState::Up,
            )),
            Some(42)
        );
        assert_eq!(
            tray_activation_app_id(&click(
                "ame-app-42",
                MouseButton::Left,
                MouseButtonState::Down,
            )),
            None,
            "press events must not activate twice before release"
        );
        assert_eq!(
            tray_activation_app_id(&click(
                "ame-app-42",
                MouseButton::Right,
                MouseButtonState::Up,
            )),
            None
        );
        assert_eq!(
            tray_activation_app_id(&click(
                "ame-app-not-a-number",
                MouseButton::Left,
                MouseButtonState::Up,
            )),
            None
        );

        let double_click = TrayIconEvent::DoubleClick {
            id: TrayIconId::new("ame-app-7"),
            position: PhysicalPosition::new(20.0, 30.0),
            rect: tray_icon::Rect::default(),
            button: MouseButton::Left,
        };
        assert_eq!(tray_activation_app_id(&double_click), Some(7));
    }

    #[test]
    fn native_menu_accelerator_accepts_shared_shortcut_patterns() {
        for pattern in ["Primary+S", "Ctrl+Shift+P", "F5", "Alt+Escape"] {
            let shortcut = Shortcut::parse(pattern).expect("valid app shortcut");
            native_menu_accelerator(&shortcut).unwrap_or_else(|error| panic!("{pattern}: {error}"));
        }
    }

    #[test]
    fn primary_modifier_is_preserved_for_native_menu_shortcuts() {
        let shortcut = Shortcut::parse("Primary+S").expect("valid primary shortcut");
        let accelerator = native_menu_accelerator(&shortcut).expect("native accelerator");
        let modifiers = accelerator.modifiers();
        if crate::platform::DesktopPlatform::current() == crate::platform::DesktopPlatform::MacOs {
            assert!(modifiers.contains(Modifiers::META));
            assert!(!modifiers.contains(Modifiers::CONTROL));
        } else {
            assert!(modifiers.contains(Modifiers::CONTROL));
            assert!(!modifiers.contains(Modifiers::META));
        }
    }
}
