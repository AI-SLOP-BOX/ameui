/// Button shown on an interactive Windows toast notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastButton {
    pub id: String,
    pub label: String,
    /// Optional protocol URI launched when the button is pressed.
    pub activation_uri: Option<String>,
}

/// Inline text input (for example, an inline reply box) on a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastInput {
    pub id: String,
    pub placeholder: String,
}

/// Interactive toast actions attached to a Windows toast payload.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ToastActions {
    pub buttons: Vec<ToastButton>,
    pub input: Option<ToastInput>,
}

/// Action Center history management operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToastHistoryOp {
    RemoveTag { tag: String, group: String },
    RemoveGroup { group: String },
    Clear,
}

pub(crate) fn xml_escape_toast(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub(crate) fn validate_toast_id(id: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 16
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("toast action id must be 1-16 ASCII letters, digits, '_' or '-'".to_string());
    }
    Ok(())
}

pub(crate) fn validate_toast_text(label: &str, what: &str) -> Result<(), String> {
    if label.trim().is_empty() || label.len() > 256 {
        return Err(format!("toast {what} must be 1-256 bytes"));
    }
    if label.chars().any(char::is_control) {
        return Err(format!("toast {what} must not contain control characters"));
    }
    Ok(())
}

/// Builds the Windows toast XML payload with optional action buttons and an
/// inline reply input. All text is XML-escaped before interpolation.
pub fn windows_toast_xml(
    title: &str,
    body: &str,
    actions: Option<&ToastActions>,
) -> Result<String, String> {
    validate_toast_text(title, "title")?;
    validate_toast_text(body, "body")?;
    let mut xml = String::from(
        "<toast activationType=\"foreground\"><visual><binding template=\"ToastGeneric\"><text>",
    );
    xml.push_str(&xml_escape_toast(title));
    xml.push_str("</text><text>");
    xml.push_str(&xml_escape_toast(body));
    xml.push_str("</text></binding></visual>");
    if let Some(actions) = actions {
        if actions.buttons.len() > 5 {
            return Err("at most 5 toast buttons are supported".to_string());
        }
        if actions.buttons.is_empty() && actions.input.is_none() {
            return Err("toast actions must contain a button or an input".to_string());
        }
        xml.push_str("<actions>");
        if let Some(input) = &actions.input {
            validate_toast_id(&input.id)?;
            validate_toast_text(&input.placeholder, "input placeholder")?;
            xml.push_str(&format!(
                "<input id=\"{}\" type=\"text\" placeHolderContent=\"{}\"/>",
                input.id,
                xml_escape_toast(&input.placeholder)
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        for button in &actions.buttons {
            validate_toast_id(&button.id)?;
            validate_toast_text(&button.label, "button label")?;
            if !seen.insert(button.id.as_str()) {
                return Err("duplicate toast action id".to_string());
            }
            let mut attrs = format!(
                "content=\"{}\" arguments=\"{}\"",
                xml_escape_toast(&button.label),
                button.id
            );
            if let Some(uri) = &button.activation_uri {
                crate::platform::external_url::validate_external_url(uri)?;
                attrs.push_str(" activationType=\"protocol\"");
            }
            xml.push_str(&format!("<action {attrs}/>"));
        }
        xml.push_str("</actions>");
    }
    xml.push_str("</toast>");
    Ok(xml)
}

/// Builds the PowerShell script manipulating Action Center toast history.
pub fn windows_toast_history_script(op: &ToastHistoryOp) -> Result<String, String> {
    let validate_token = |value: &str, what: &str| -> Result<(), String> {
        if value.is_empty()
            || value.len() > 64
            || value.chars().any(|c| c.is_control() || c == '\'')
        {
            return Err(format!("toast {what} contains unsupported characters"));
        }
        Ok(())
    };
    let action = match op {
        ToastHistoryOp::RemoveTag { tag, group } => {
            validate_token(tag, "tag")?;
            validate_token(group, "group")?;
            format!(
                "History.Remove('{}', '{}')",
                crate::platform::cli_runner::escape_powershell_single_quoted(tag),
                crate::platform::cli_runner::escape_powershell_single_quoted(group)
            )
        }
        ToastHistoryOp::RemoveGroup { group } => {
            validate_token(group, "group")?;
            format!(
                "History.RemoveGroup('{}')",
                crate::platform::cli_runner::escape_powershell_single_quoted(group)
            )
        }
        ToastHistoryOp::Clear => "History.Clear()".to_string(),
    };
    Ok(format!(
        "$ErrorActionPreference = 'Stop'; [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] | Out-Null; [Windows.UI.Notifications.ToastNotificationManager]::History.{action}; 'OK'"
    ))
}
