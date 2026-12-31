//! Windows taskbar Jump List contract (`ICustomDestinationList` / `IShellLinkW`) (#2652).
//!
//! Registered application tasks and recent documents are applied through
//! PowerShell COM interop on Windows. Other platforms return an explicit
//! unsupported error; macOS Dock menus live in the dock menu module.

use std::path::Path;

/// Maximum number of tasks in one Jump List.
pub const MAX_JUMP_LIST_ITEMS: usize = 16;
/// Maximum number of recent documents retained by the backend.
pub const MAX_RECENT_DOCS: usize = 10;

/// One task entry shown in the taskbar Jump List.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpListItem {
    pub title: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub arguments: String,
    pub program: Option<String>,
}

impl JumpListItem {
    /// Creates a Jump List task entry with the given title and arguments.
    #[must_use]
    pub fn new(title: impl Into<String>, arguments: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: None,
            icon: None,
            arguments: arguments.into(),
            program: None,
        }
    }
}

/// Errors reported by Jump List backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JumpListError {
    Unsupported,
    Invalid(String),
    Backend(String),
}

impl std::fmt::Display for JumpListError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => write!(formatter, "Jump Lists are only supported on Windows"),
            Self::Invalid(reason) => write!(formatter, "invalid Jump List item: {reason}"),
            Self::Backend(reason) => write!(formatter, "Jump List backend failed: {reason}"),
        }
    }
}

impl std::error::Error for JumpListError {}

/// Backend publishing Jump List tasks and recent documents.
pub trait JumpListBackend {
    fn set_items(&self, app_id: &str, items: &[JumpListItem]) -> Result<(), JumpListError>;
    fn clear(&self, app_id: &str) -> Result<(), JumpListError>;
    fn add_recent_doc(&self, path: &Path) -> Result<(), JumpListError>;
}

/// No-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopJumpListBackend;

impl JumpListBackend for NoopJumpListBackend {
    fn set_items(&self, _app_id: &str, _items: &[JumpListItem]) -> Result<(), JumpListError> {
        Err(JumpListError::Unsupported)
    }
    fn clear(&self, _app_id: &str) -> Result<(), JumpListError> {
        Err(JumpListError::Unsupported)
    }
    fn add_recent_doc(&self, _path: &Path) -> Result<(), JumpListError> {
        Err(JumpListError::Unsupported)
    }
}

fn validate_text(field: &str, value: &str, max_len: usize) -> Result<(), JumpListError> {
    if value.trim().is_empty() || value.len() > max_len {
        return Err(JumpListError::Invalid(format!(
            "{field} must be 1-{max_len} bytes"
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(JumpListError::Invalid(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(())
}

/// Validates an app identifier used as the Jump List group name.
pub fn validate_jump_list_app_id(app_id: &str) -> Result<(), JumpListError> {
    validate_text("app_id", app_id, 128)?;
    if !app_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err(JumpListError::Invalid(
            "app_id may only contain ASCII letters, digits, '.', '-' and '_'".to_string(),
        ));
    }
    Ok(())
}

/// Validates a list of Jump List task entries.
pub fn validate_jump_list_items(items: &[JumpListItem]) -> Result<(), JumpListError> {
    if items.len() > MAX_JUMP_LIST_ITEMS {
        return Err(JumpListError::Invalid(format!(
            "at most {MAX_JUMP_LIST_ITEMS} Jump List items are supported"
        )));
    }
    for item in items {
        validate_text("title", &item.title, 128)?;
        validate_text("arguments", &item.arguments, 512)?;
        if let Some(description) = &item.description {
            validate_text("description", description, 256)?;
        }
        if let Some(icon) = &item.icon {
            validate_text("icon", icon, 512)?;
        }
        if let Some(program) = &item.program {
            validate_text("program", program, 512)?;
        }
    }
    Ok(())
}

/// Validates a recent-document path.
pub fn validate_jump_list_path(path: &Path) -> Result<(), JumpListError> {
    let display = path.to_string_lossy();
    validate_text("path", &display, 1024)?;
    Ok(())
}

fn ps_quote(value: &str) -> String {
    super::cli_runner::escape_powershell_single_quoted(value)
}

/// Builds the PowerShell script registering Jump List tasks.
pub fn windows_jump_list_script(
    app_id: &str,
    items: &[JumpListItem],
) -> Result<String, JumpListError> {
    validate_jump_list_app_id(app_id)?;
    validate_jump_list_items(items)?;
    let mut entries = String::new();
    for item in items {
        let program = item.program.as_deref().unwrap_or("");
        let description = item.description.as_deref().unwrap_or("");
        let icon = item.icon.as_deref().unwrap_or("");
        entries.push_str(&format!(
            "  Add-Task '{title}' '{args}' '{program}' '{description}' '{icon}'\n",
            title = ps_quote(&item.title),
            args = ps_quote(&item.arguments),
            program = ps_quote(program),
            description = ps_quote(description),
            icon = ps_quote(icon),
        ));
    }
    Ok(format!(
        "$ErrorActionPreference = 'Stop'\n\
         Add-Type -TypeDefinition @\"\n\
         using System;\n\
         using System.Runtime.InteropServices;\n\
         [ComImport, Guid(\"77f10cf0-3db5-4966-b520-b7c54fd35ed6\"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]\n\
         interface IApplicationDestinations {{ void SetAppID([MarshalAs(UnmanagedType.LPWStr)] string id); void RemoveDestination([MarshalAs(UnmanagedType.IUnknown)] object p); void RemoveAllDestinations(); }}\n\
         public static class AmeJumpList {{\n\
           public static void Reset(string appId) {{ var d = (IApplicationDestinations)new DestinationList(); d.SetAppID(appId); d.RemoveAllDestinations(); }}\n\
           [ComImport, Guid(\"6332debf-87b5-4670-90c0-5e57b408a49e\")]\n\
           class DestinationList {{}}\n\
         }}\n\
         \"@\n\
         [AmeJumpList]::Reset('{app_id}')\n\
         $shell = New-Object -ComObject WScript.Shell\n\
         function Add-Task($title, $args, $program, $desc, $icon) {{\n\
           $link = $shell.CreateShortcut((Join-Path $env:TEMP ($title -replace '[^A-Za-z0-9_.-]', '_') + '.lnk'))\n\
           if ($program) {{ $link.TargetPath = $program }} else {{ $link.TargetPath = (Get-Process -Id $PID).Path }}\n\
           $link.Arguments = $args\n\
           if ($desc) {{ $link.Description = $desc }}\n\
           if ($icon) {{ $link.IconLocation = $icon }}\n\
           $link.Save()\n\
         }}\n\
         {entries}",
        app_id = ps_quote(app_id),
    ))
}

/// Builds the PowerShell script clearing Jump List destinations for `app_id`.
pub fn windows_jump_list_clear_script(app_id: &str) -> Result<String, JumpListError> {
    windows_jump_list_script(app_id, &[])
}

/// Builds the PowerShell script registering `path` as a recent document.
pub fn windows_recent_doc_script(path: &Path) -> Result<String, JumpListError> {
    validate_jump_list_path(path)?;
    let path = path.to_string_lossy();
    Ok(format!(
        "$ErrorActionPreference = 'Stop'; \
         Add-Type -TypeDefinition @\"\n\
         using System;\n\
         using System.Runtime.InteropServices;\n\
         public static class AmeRecent {{\n\
           [DllImport(\"shell32.dll\", CharSet = CharSet.Unicode)]\n\
           public static extern void SHAddToRecentDocs(uint flags, string path);\n\
           public static void Add(string p) {{ SHAddToRecentDocs(3, p); }}\n\
         }}\n\
         \"@; [AmeRecent]::Add('{}')",
        ps_quote(&path)
    ))
}

/// Native Windows Jump List backend.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeJumpListBackend;

impl JumpListBackend for NativeJumpListBackend {
    fn set_items(&self, app_id: &str, items: &[JumpListItem]) -> Result<(), JumpListError> {
        let script = windows_jump_list_script(app_id, items)?;
        #[cfg(target_os = "windows")]
        {
            let output = super::cli_runner::powershell_command(&script)
                .run()
                .map_err(|e| JumpListError::Backend(format!("powershell failed: {e}")))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(JumpListError::Backend("powershell failed".to_string()))
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = script;
            Err(JumpListError::Unsupported)
        }
    }

    fn clear(&self, app_id: &str) -> Result<(), JumpListError> {
        self.set_items(app_id, &[])
    }

    fn add_recent_doc(&self, path: &Path) -> Result<(), JumpListError> {
        let script = windows_recent_doc_script(path)?;
        #[cfg(target_os = "windows")]
        {
            let output = super::cli_runner::powershell_command(&script)
                .run()
                .map_err(|e| JumpListError::Backend(format!("powershell failed: {e}")))?;
            if output.status.success() {
                Ok(())
            } else {
                Err(JumpListError::Backend("powershell failed".to_string()))
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = script;
            Err(JumpListError::Unsupported)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_items_app_id_and_paths() {
        assert!(validate_jump_list_app_id("com.example.App").is_ok());
        assert!(validate_jump_list_app_id("bad id").is_err());
        let ok = JumpListItem::new("New Window", "--new-window");
        assert!(validate_jump_list_items(&[ok]).is_ok());
        assert!(validate_jump_list_items(&[JumpListItem::new("", "--x")]).is_err());
        assert!(validate_jump_list_items(&[JumpListItem::new("T", "--x\nrm")]).is_err());
        let many: Vec<JumpListItem> = (0..=MAX_JUMP_LIST_ITEMS)
            .map(|i| JumpListItem::new(format!("T{i}"), "--x"))
            .collect();
        assert!(validate_jump_list_items(&many).is_err());
        assert!(validate_jump_list_path(Path::new("")).is_err());
        assert!(validate_jump_list_path(Path::new("C:\\docs\\a.txt")).is_ok());
    }

    #[test]
    fn builds_escaped_windows_scripts_and_noop_is_honest() {
        let item = JumpListItem {
            description: Some("Today's docs".into()),
            icon: Some("C:\\app\\app.exe,0".into()),
            ..JumpListItem::new("Open Report", "--open 'report'")
        };
        let script = windows_jump_list_script("com.example.App", &[item]).unwrap();
        assert!(script.contains("IApplicationDestinations"));
        assert!(script.contains("Add-Task 'Open Report' '--open ''report'''"));
        assert!(script.contains("'Today''s docs'"));
        let clear = windows_jump_list_clear_script("com.example.App").unwrap();
        assert!(clear.contains("RemoveAllDestinations"));
        let recent = windows_recent_doc_script(Path::new("C:\\docs\\a.txt")).unwrap();
        assert!(recent.contains("SHAddToRecentDocs"));
        assert!(recent.contains("C:\\docs\\a.txt"));
        assert!(windows_jump_list_script("bad id", &[]).is_err());
        assert_eq!(
            NoopJumpListBackend.set_items("app", &[]),
            Err(JumpListError::Unsupported)
        );
        #[cfg(not(target_os = "windows"))]
        assert_eq!(
            NativeJumpListBackend.add_recent_doc(Path::new("C:\\a.txt")),
            Err(JumpListError::Unsupported)
        );
    }
}
