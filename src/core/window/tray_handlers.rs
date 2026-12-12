use super::*;

pub(super) fn install_tray_handlers(proxy: &EventLoopProxy<RuntimeEvent>) {
    let _ = proxy;
    #[cfg(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    tray_icon::menu::MenuEvent::set_event_handler(Some({
        let menu_proxy = proxy.clone();
        move |event: tray_icon::menu::MenuEvent| {
            let _ = menu_proxy.send_event(RuntimeEvent::NativeMenuAction(event.id.0));
        }
    }));
    #[cfg(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    tray_icon::TrayIconEvent::set_event_handler(Some({
        let tray_proxy = proxy.clone();
        move |event| {
            if matches!(
                event,
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                } | tray_icon::TrayIconEvent::DoubleClick {
                    button: tray_icon::MouseButton::Left,
                    ..
                }
            ) {
                let _ = tray_proxy.send_event(RuntimeEvent::TrayIconActivated);
            }
        }
    }));
}
