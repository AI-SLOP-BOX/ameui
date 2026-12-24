#[cfg(any(test, target_os = "macos", target_os = "windows", target_os = "linux"))]
#[cfg_attr(not(feature = "tray"), allow(dead_code))]
pub(crate) fn validate_system_tray_config(
    config: &crate::app::SystemTrayConfig,
) -> Result<(), String> {
    if config.tooltip.trim().is_empty() {
        return Err("system-tray tooltip cannot be empty".to_owned());
    }
    let byte_count = config
        .icon_width
        .checked_mul(config.icon_height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| "system-tray icon dimensions overflow".to_owned())?;
    if config.icon_width == 0
        || config.icon_height == 0
        || config.icon_width > 512
        || config.icon_height > 512
        || config.icon_rgba.len() != byte_count as usize
    {
        return Err(
            "system-tray icon must be 1..512 pixels with exactly width * height * 4 RGBA bytes"
                .to_owned(),
        );
    }
    if config.items.len() > 64 {
        return Err("system-tray menus are limited to 64 items".to_owned());
    }
    let mut ids = std::collections::HashSet::new();
    for item in &config.items {
        if item.id.trim().is_empty() || item.label.trim().is_empty() {
            return Err("system-tray item ids and labels cannot be empty".to_owned());
        }
        if item.id.starts_with("__ame_tray__") {
            return Err("system-tray item ids may not use the reserved event prefix".to_owned());
        }
        if !ids.insert(item.id.as_str()) {
            return Err(format!("duplicate system-tray action id `{}`", item.id));
        }
    }
    Ok(())
}

use crate::app::SystemTrayConfig;
use crate::dynamic_tray::{TrayItem, TraySpec};
use std::hash::{Hash, Hasher};

use super::AmeApplication;

#[cfg_attr(
    not(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    )),
    allow(dead_code)
)]
pub(crate) fn system_tray_to_spec(config: &SystemTrayConfig) -> TraySpec {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    config.icon_width.hash(&mut hasher);
    config.icon_height.hash(&mut hasher);
    config.icon_rgba.hash(&mut hasher);
    let icon_id = format!(
        "rgba:{}x{}:{:016x}",
        config.icon_width,
        config.icon_height,
        hasher.finish()
    );
    let items = config
        .items
        .iter()
        .map(|item| TrayItem::new(&item.id, &item.label).with_enabled(item.enabled))
        .collect::<Vec<_>>();
    TraySpec::new(icon_id, &config.tooltip).with_items(items)
}

impl<A: crate::app::App> AmeApplication<A> {
    #[cfg(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    ))]
    pub(crate) fn sync_system_tray(&mut self) {
        use tray_icon::{
            Icon,
            menu::{IsMenuItem, Menu, MenuItem},
        };

        let Some(config) = self.app.system_tray() else {
            if self.tray_icon.is_some() {
                self.tray_icon = None;
                self.last_tray_spec = None;
            }
            return;
        };
        if super::validate_system_tray_config(&config).is_err() {
            return;
        }
        let desired = system_tray_to_spec(&config);
        if self.tray_icon.is_none() {
            if self.install_system_tray().is_ok() {
                self.last_tray_spec = Some(desired);
            }
            return;
        }
        let Some(current) = self.last_tray_spec.as_mut() else {
            self.last_tray_spec = Some(desired);
            return;
        };
        let diff = TraySpec::diff(current, &desired);
        if diff.is_empty() {
            return;
        }
        let Some(tray) = self.tray_icon.as_ref() else {
            return;
        };
        if diff.tooltip_changed {
            match tray.set_tooltip(Some(&config.tooltip)) {
                Ok(()) => current.tooltip = desired.tooltip.clone(),
                Err(error) => eprintln!("Ame UI tray set_tooltip failed: {error}"),
            }
        }
        if diff.icon_changed {
            match Icon::from_rgba(
                config.icon_rgba.clone(),
                config.icon_width,
                config.icon_height,
            ) {
                Ok(icon) => match tray.set_icon(Some(icon)) {
                    Ok(()) => current.icon_id = desired.icon_id.clone(),
                    Err(error) => eprintln!("Ame UI tray set_icon failed: {error}"),
                },
                Err(error) => eprintln!("Ame UI tray icon creation failed: {error}"),
            }
        }
        if !diff.added.is_empty() || !diff.removed.is_empty() || !diff.changed.is_empty() {
            let mut items = Vec::with_capacity(config.items.len());
            for item in &config.items {
                items.push(MenuItem::with_id(
                    format!("__ame_tray__{}", item.id),
                    &item.label,
                    item.enabled,
                    None,
                ));
            }
            let menu = Menu::new();
            let item_refs: Vec<&dyn IsMenuItem> =
                items.iter().map(|item| item as &dyn IsMenuItem).collect();
            match menu.append_items(&item_refs) {
                Ok(()) => {
                    tray.set_menu(Some(Box::new(menu)));
                    current.items = desired.items.clone();
                }
                Err(error) => eprintln!("Ame UI tray menu append_items failed: {error}"),
            }
        }
        if diff.visibility_changed {
            match tray.set_visible(desired.visible) {
                Ok(()) => current.visible = desired.visible,
                Err(error) => eprintln!("Ame UI tray set_visible failed: {error}"),
            }
        }
    }

    #[cfg(not(all(
        feature = "tray",
        any(target_os = "macos", target_os = "windows", target_os = "linux")
    )))]
    pub(crate) fn sync_system_tray(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::TrayMenuItem;

    #[test]
    fn system_tray_spec_sync_detects_tooltip_icon_and_item_changes() {
        let base_cfg = SystemTrayConfig::new(
            "Idle",
            vec![0, 0, 0, 255],
            1,
            1,
            vec![TrayMenuItem::new("open", "Open")],
        );
        let mut current = system_tray_to_spec(&base_cfg);
        assert!(TraySpec::sync(&mut current, &system_tray_to_spec(&base_cfg)).is_empty());

        let updated_cfg = SystemTrayConfig::new(
            "Running",
            vec![255, 0, 0, 255],
            1,
            1,
            vec![TrayMenuItem::new("open", "Open Window").enabled(false)],
        );
        let diff = TraySpec::sync(&mut current, &system_tray_to_spec(&updated_cfg));
        assert!(diff.tooltip_changed);
        assert!(diff.icon_changed);
        assert_eq!(diff.changed, vec!["open".to_owned()]);
    }
}
