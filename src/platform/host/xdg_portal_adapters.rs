//! Wayland XDG desktop portal adapters (GlobalShortcuts, Inhibit,
//! ScreenCast) and StatusNotifierItem tray contract (#2656).
//!
//! Builds `gdbus` argument vectors for the portal interfaces and keeps a
//! declarative SNI tray model. When no session bus or portal is reachable,
//! operations fail with explicit unsupported errors instead of silently
//! pretending to succeed.

use super::keep_awake::KeepAwakeBackend;

/// Portal adapter features covered by this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortalAdapterKind {
    GlobalShortcuts,
    Inhibit,
    ScreenCast,
    StatusNotifierItem,
}

impl PortalAdapterKind {
    /// D-Bus interface / destination name for the adapter.
    #[must_use]
    pub const fn dbus_name(self) -> &'static str {
        match self {
            Self::GlobalShortcuts => "org.freedesktop.portal.GlobalShortcuts",
            Self::Inhibit => "org.freedesktop.portal.Inhibit",
            Self::ScreenCast => "org.freedesktop.portal.ScreenCast",
            Self::StatusNotifierItem => "org.kde.StatusNotifierItem",
        }
    }

    /// Object path used for the adapter.
    #[must_use]
    pub const fn object_path(self) -> &'static str {
        match self {
            Self::StatusNotifierItem => "/StatusNotifierItem",
            _ => "/org/freedesktop/portal/desktop",
        }
    }
}

/// Errors returned by portal/tray adapters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalAdapterError {
    Unsupported(String),
    Invalid(String),
    Backend(String),
}

impl std::fmt::Display for PortalAdapterError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(reason) => write!(formatter, "portal adapter unsupported: {reason}"),
            Self::Invalid(reason) => write!(formatter, "invalid portal request: {reason}"),
            Self::Backend(reason) => write!(formatter, "portal backend failed: {reason}"),
        }
    }
}

impl std::error::Error for PortalAdapterError {}

fn validate_handle(value: &str) -> Result<(), PortalAdapterError> {
    if value.is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
        return Err(PortalAdapterError::Invalid(
            "portal handle must be 1-256 non-control characters".to_string(),
        ));
    }
    Ok(())
}

/// Returns `true` when a D-Bus session bus address is configured.
#[must_use]
pub fn portal_session_bus_available() -> bool {
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_some_and(|v| !v.is_empty())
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

fn gdbus_call_args(destination: &str, object_path: &str, method: &str) -> Vec<String> {
    vec![
        "call".to_string(),
        "--session".to_string(),
        "--dest".to_string(),
        destination.to_string(),
        "--object-path".to_string(),
        object_path.to_string(),
        "--method".to_string(),
        method.to_string(),
    ]
}

/// Builds `gdbus call` args for `GlobalShortcuts.CreateSession`.
pub fn global_shortcuts_create_session_args(
    app_id: &str,
) -> Result<Vec<String>, PortalAdapterError> {
    if app_id.trim().is_empty() || app_id.chars().any(char::is_control) {
        return Err(PortalAdapterError::Invalid("invalid app id".to_string()));
    }
    let mut args = gdbus_call_args(
        PortalAdapterKind::GlobalShortcuts.dbus_name(),
        PortalAdapterKind::GlobalShortcuts.object_path(),
        "org.freedesktop.portal.GlobalShortcuts.CreateSession",
    );
    args.push(format!(
        "{{'handle_token': <'ameui'>, 'session_handle_token': <{}>}}",
        gvariant_string(app_id)
    ));
    Ok(args)
}

/// Builds `gdbus call` args for `GlobalShortcuts.BindShortcuts`.
pub fn global_shortcuts_bind_args(
    session_handle: &str,
    shortcut_id: &str,
    trigger_description: &str,
    description: &str,
) -> Result<Vec<String>, PortalAdapterError> {
    validate_handle(session_handle)?;
    for (name, value) in [
        ("shortcut_id", shortcut_id),
        ("trigger", trigger_description),
        ("description", description),
    ] {
        if value.trim().is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
            return Err(PortalAdapterError::Invalid(format!("invalid {name}")));
        }
    }
    let mut args = gdbus_call_args(
        PortalAdapterKind::GlobalShortcuts.dbus_name(),
        PortalAdapterKind::GlobalShortcuts.object_path(),
        "org.freedesktop.portal.GlobalShortcuts.BindShortcuts",
    );
    args.push(format!("@o {}", gvariant_string(session_handle)));
    args.push(format!(
        "[({}, {{'description': <{}>, 'preferred_trigger': <{}>}})]",
        gvariant_string(shortcut_id),
        gvariant_string(description),
        gvariant_string(trigger_description)
    ));
    args.push("''".to_string());
    args.push("{}".to_string());
    Ok(args)
}

/// Inhibit portal flags.
pub const INHIBIT_LOGOUT: u32 = 1;
pub const INHIBIT_USER_SWITCH: u32 = 2;
pub const INHIBIT_SUSPEND: u32 = 4;
pub const INHIBIT_IDLE: u32 = 8;

/// Builds `gdbus call` args for `Inhibit.Inhibit`.
pub fn inhibit_args(
    window_identifier: &str,
    reason: &str,
    flags: u32,
) -> Result<Vec<String>, PortalAdapterError> {
    if window_identifier.trim().is_empty() || window_identifier.chars().any(char::is_control) {
        return Err(PortalAdapterError::Invalid(
            "window identifier is required".to_string(),
        ));
    }
    if reason.trim().is_empty() || reason.len() > 256 || reason.chars().any(char::is_control) {
        return Err(PortalAdapterError::Invalid(
            "inhibit reason must be 1-256 non-control characters".to_string(),
        ));
    }
    let mut args = gdbus_call_args(
        PortalAdapterKind::Inhibit.dbus_name(),
        PortalAdapterKind::Inhibit.object_path(),
        "org.freedesktop.portal.Inhibit.Inhibit",
    );
    args.push(gvariant_string(window_identifier));
    args.push(format!("uint32 {flags}"));
    args.push(format!("{{'reason': <{}>}}", gvariant_string(reason)));
    Ok(args)
}

/// ScreenCast source types.
pub const SCREENCAST_MONITOR: u32 = 1;
pub const SCREENCAST_WINDOW: u32 = 2;
pub const SCREENCAST_VIRTUAL: u32 = 4;

/// Builds `gdbus call` args for `ScreenCast.CreateSession`.
pub fn screencast_create_session_args() -> Vec<String> {
    let mut args = gdbus_call_args(
        PortalAdapterKind::ScreenCast.dbus_name(),
        PortalAdapterKind::ScreenCast.object_path(),
        "org.freedesktop.portal.ScreenCast.CreateSession",
    );
    args.push("{'handle_token': <'ameui'>}".to_string());
    args
}

/// Builds `gdbus call` args for `ScreenCast.SelectSources`.
pub fn screencast_select_sources_args(
    session_handle: &str,
    source_types: u32,
) -> Result<Vec<String>, PortalAdapterError> {
    validate_handle(session_handle)?;
    if source_types == 0
        || source_types & !(SCREENCAST_MONITOR | SCREENCAST_WINDOW | SCREENCAST_VIRTUAL) != 0
    {
        return Err(PortalAdapterError::Invalid(
            "source_types must be a non-empty combination of monitor/window/virtual".to_string(),
        ));
    }
    let mut args = gdbus_call_args(
        PortalAdapterKind::ScreenCast.dbus_name(),
        PortalAdapterKind::ScreenCast.object_path(),
        "org.freedesktop.portal.ScreenCast.SelectSources",
    );
    args.push(format!("@o {}", gvariant_string(session_handle)));
    args.push(format!(
        "{{'types': <uint32 {source_types}>, 'multiple': <false>}}"
    ));
    Ok(args)
}

/// Parses `(node_id, ...)` stream tuples returned by `ScreenCast.Start`.
/// Extracts the numeric PipeWire node ids from a response string.
pub fn parse_screencast_stream_nodes(response: &str) -> Vec<u32> {
    let mut nodes = Vec::new();
    let tokens: Vec<&str> = response.split_whitespace().collect();
    for pair in tokens.windows(2) {
        if pair[0].trim_matches(|c: char| !c.is_ascii_alphanumeric()) == "uint32" {
            let digits: String = pair[1].chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(node) = digits.parse::<u32>() {
                nodes.push(node);
            }
        }
    }
    nodes
}

/// Inhibit portal keep-awake adapter.
#[derive(Clone, Copy, Debug, Default)]
pub struct PortalInhibitKeepAwake {
    window_identifier: &'static str,
}

impl PortalInhibitKeepAwake {
    #[must_use]
    pub const fn new(window_identifier: &'static str) -> Self {
        Self { window_identifier }
    }
}

impl KeepAwakeBackend for PortalInhibitKeepAwake {
    fn set_keep_screen_on(&self, enabled: bool) -> Result<(), String> {
        if !enabled {
            return Ok(());
        }
        if !portal_session_bus_available() {
            return Err("XDG portal session bus is unavailable".to_string());
        }
        let args = inhibit_args(
            self.window_identifier,
            "AmeUI is keeping the display awake",
            INHIBIT_SUSPEND | INHIBIT_IDLE,
        )
        .map_err(|e| e.to_string())?;
        run_portal_dbus(&args).map_err(|error| error.to_string())
    }
}

/// One entry of the StatusNotifierItem context menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub id: i32,
    pub label: String,
    pub enabled: bool,
}

/// Declarative StatusNotifierItem / AppIndicator model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusNotifierItem {
    pub id: String,
    pub title: String,
    pub icon_name: String,
    pub menu: Vec<TrayMenuItem>,
}

impl StatusNotifierItem {
    /// Validates the item and menu identifiers.
    pub fn validate(&self) -> Result<(), PortalAdapterError> {
        if self.id.trim().is_empty()
            || self.id.len() > 128
            || !self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(PortalAdapterError::Invalid(
                "invalid tray item id".to_string(),
            ));
        }
        if self.title.trim().is_empty() || self.title.chars().any(char::is_control) {
            return Err(PortalAdapterError::Invalid(
                "invalid tray title".to_string(),
            ));
        }
        if self.icon_name.trim().is_empty() || self.icon_name.chars().any(char::is_control) {
            return Err(PortalAdapterError::Invalid(
                "invalid tray icon name".to_string(),
            ));
        }
        for item in &self.menu {
            if item.id < 0
                || item.label.trim().is_empty()
                || item.label.chars().any(char::is_control)
            {
                return Err(PortalAdapterError::Invalid(
                    "invalid tray menu entry".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Builds the `dbus-send` method args registering this item.
    ///
    /// The StatusNotifierItem protocol registers the item with the
    /// `org.kde.StatusNotifierWatcher` service at `/StatusNotifierWatcher` via
    /// `RegisterStatusNotifierItem(service: string)`. The host must separately
    /// export this item's `org.kde.StatusNotifierItem` object on the returned
    /// service name.
    pub fn register_args(&self) -> Result<Vec<String>, PortalAdapterError> {
        self.validate()?;
        Ok(vec![
            "--session".to_string(),
            "--dest=org.kde.StatusNotifierWatcher".to_string(),
            "/StatusNotifierWatcher".to_string(),
            "org.kde.StatusNotifierWatcher.RegisterStatusNotifierItem".to_string(),
            format!("string:org.kde.StatusNotifierItem-{}-1", self.id),
        ])
    }
}

/// Host contract for the portal adapters.
pub trait PortalAdapterBackend {
    fn register_global_shortcut(
        &self,
        shortcut_id: &str,
        trigger: &str,
        description: &str,
    ) -> Result<(), PortalAdapterError>;
    fn start_screencast(&self, source_types: u32) -> Result<Vec<u32>, PortalAdapterError>;
    fn set_tray_item(&self, item: &StatusNotifierItem) -> Result<(), PortalAdapterError>;
}

/// No-op adapter backend returning explicit unsupported errors.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopPortalAdapters;

impl PortalAdapterBackend for NoopPortalAdapters {
    fn register_global_shortcut(
        &self,
        _shortcut_id: &str,
        _trigger: &str,
        _description: &str,
    ) -> Result<(), PortalAdapterError> {
        Err(PortalAdapterError::Unsupported(
            "GlobalShortcuts portal is not connected".to_string(),
        ))
    }
    fn start_screencast(&self, _source_types: u32) -> Result<Vec<u32>, PortalAdapterError> {
        Err(PortalAdapterError::Unsupported(
            "ScreenCast portal is not connected".to_string(),
        ))
    }
    fn set_tray_item(&self, _item: &StatusNotifierItem) -> Result<(), PortalAdapterError> {
        Err(PortalAdapterError::Unsupported(
            "StatusNotifierItem host is not connected".to_string(),
        ))
    }
}

/// Native portal adapter that dispatches requests through `gdbus`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativePortalAdapters;

fn run_portal_dbus(args: &[String]) -> Result<(), PortalAdapterError> {
    if !portal_session_bus_available() {
        return Err(PortalAdapterError::Unsupported(
            "D-Bus session bus is unavailable".to_string(),
        ));
    }
    let output = super::cli_runner::CliCommand::new("gdbus")
        .args(args.to_vec())
        .timeout(std::time::Duration::from_secs(10))
        .run()
        .map_err(|e| PortalAdapterError::Backend(format!("gdbus failed: {e}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(PortalAdapterError::Backend("gdbus failed".to_string()))
    }
}

fn run_dbus_send(args: &[String]) -> Result<(), PortalAdapterError> {
    if !portal_session_bus_available() {
        return Err(PortalAdapterError::Unsupported(
            "D-Bus session bus is unavailable".to_string(),
        ));
    }
    let output = super::cli_runner::CliCommand::new("dbus-send")
        .args(args.to_vec())
        .timeout(std::time::Duration::from_secs(10))
        .run()
        .map_err(|e| PortalAdapterError::Backend(format!("dbus-send failed: {e}")))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(PortalAdapterError::Backend("dbus-send failed".to_string()))
    }
}

impl PortalAdapterBackend for NativePortalAdapters {
    fn register_global_shortcut(
        &self,
        shortcut_id: &str,
        trigger: &str,
        description: &str,
    ) -> Result<(), PortalAdapterError> {
        let _ = (shortcut_id, trigger, description);
        Err(PortalAdapterError::Unsupported(
            "GlobalShortcuts requires a portal Request listener to obtain the real session handle"
                .to_string(),
        ))
    }

    fn start_screencast(&self, source_types: u32) -> Result<Vec<u32>, PortalAdapterError> {
        let _ = source_types;
        Err(PortalAdapterError::Unsupported(
            "ScreenCast requires a portal Request listener to obtain the real session handle"
                .to_string(),
        ))
    }

    fn set_tray_item(&self, item: &StatusNotifierItem) -> Result<(), PortalAdapterError> {
        let args = item.register_args()?;
        run_dbus_send(&args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_global_shortcut_and_inhibit_args() {
        let create = global_shortcuts_create_session_args("com.example.App").unwrap();
        assert_eq!(create.first().map(String::as_str), Some("call"));
        assert!(
            create
                .iter()
                .any(|a| a == "org.freedesktop.portal.GlobalShortcuts")
        );
        assert!(global_shortcuts_create_session_args("").is_err());
        let bind =
            global_shortcuts_bind_args("/session/1", "toggle", "<Ctrl><Alt>K", "Toggle window")
                .unwrap();
        assert!(bind.iter().any(|a| a.contains("BindShortcuts")));
        assert!(global_shortcuts_bind_args("/session/1", "", "x", "y").is_err());

        let inhibit = inhibit_args("window-1", "Playing", INHIBIT_SUSPEND | INHIBIT_IDLE).unwrap();
        assert!(inhibit.iter().any(|a| a == "uint32 12"));
        assert!(inhibit_args("window-1", "bad\nreason", 0).is_err());
        assert_eq!(
            PortalAdapterKind::Inhibit.dbus_name(),
            "org.freedesktop.portal.Inhibit"
        );
        assert_eq!(
            PortalAdapterKind::StatusNotifierItem.object_path(),
            "/StatusNotifierItem"
        );
    }

    #[test]
    fn builds_screencast_and_sni_models() {
        let create = screencast_create_session_args();
        assert!(
            create
                .iter()
                .any(|a| a.contains("ScreenCast.CreateSession"))
        );
        let select =
            screencast_select_sources_args("/session/1", SCREENCAST_MONITOR | SCREENCAST_WINDOW)
                .unwrap();
        assert_eq!(select.len(), 10, "SelectSources takes (session, options)");
        assert_eq!(select[8], "@o '/session/1'");
        assert_eq!(select[9], "{'types': <uint32 3>, 'multiple': <false>}");
        assert!(!select.iter().any(|a| a == "uint32 3"));
        assert!(screencast_select_sources_args("/session/1", 0).is_err());
        assert!(screencast_select_sources_args("/session/1", 99).is_err());
        assert_eq!(
            parse_screencast_stream_nodes("[(uint32 42, dict)]"),
            vec![42]
        );

        let item = StatusNotifierItem {
            id: "ameui".into(),
            title: "AmeUI".into(),
            icon_name: "ameui".into(),
            menu: vec![TrayMenuItem {
                id: 1,
                label: "Open".into(),
                enabled: true,
            }],
        };
        item.validate().unwrap();
        let args = item.register_args().unwrap();
        assert!(args.iter().any(|a| a.contains("StatusNotifierItem")));
        assert!(args.iter().any(|a| a == "--dest=org.kde.StatusNotifierWatcher"));
        assert!(args.iter().any(|a| a == "/StatusNotifierWatcher"));
        assert!(
            args.iter()
                .any(|a| a == "org.kde.StatusNotifierWatcher.RegisterStatusNotifierItem")
        );
        assert_eq!(
            args.last().map(String::as_str),
            Some("string:org.kde.StatusNotifierItem-ameui-1")
        );
        assert_eq!(args.len(), 5, "RegisterStatusNotifierItem takes the item service");
        let mut bad = item.clone();
        bad.id = "bad id".into();
        assert!(bad.validate().is_err());

        assert!(
            NoopPortalAdapters
                .register_global_shortcut("a", "b", "c")
                .is_err()
        );
        assert!(NoopPortalAdapters.start_screencast(1).is_err());
    }

    #[test]
    fn inhibit_keep_awake_is_noop_when_disabling() {
        let adapter = PortalInhibitKeepAwake::new("win-1");
        assert!(adapter.set_keep_screen_on(false).is_ok());
    }
}
