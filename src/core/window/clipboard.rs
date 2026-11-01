use super::*;

pub(super) trait ClipboardAccess {
    fn get_text(&mut self) -> Result<Option<String>, String>;
    fn set_text(&mut self, text: String) -> Result<(), String>;
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub(super) struct SystemClipboard(arboard::Clipboard);

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl SystemClipboard {
    pub(super) fn new() -> Result<Self, String> {
        arboard::Clipboard::new()
            .map(Self)
            .map_err(|error| error.to_string())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        match self.0.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_text(&mut self, text: String) -> Result<(), String> {
        self.0.set_text(text).map_err(|error| error.to_string())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub(super) struct SystemClipboard;

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl SystemClipboard {
    pub(super) fn new() -> Result<Self, String> {
        Ok(Self)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
impl ClipboardAccess for SystemClipboard {
    fn get_text(&mut self) -> Result<Option<String>, String> {
        Err("system clipboard is not available on this platform".to_owned())
    }

    fn set_text(&mut self, _text: String) -> Result<(), String> {
        Err("system clipboard is not available on this platform".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClipboardCommand {
    Copy,
    Cut,
    Paste,
    SelectAll,
}

impl<A: App> AmeApplication<A> {
    pub(super) fn handle_text_context_action(&mut self, action_id: &str) -> bool {
        let command = match action_id {
            "__ame_text_edit.cut" => ClipboardCommand::Cut,
            "__ame_text_edit.copy" => ClipboardCommand::Copy,
            "__ame_text_edit.paste" => ClipboardCommand::Paste,
            "__ame_text_edit.select_all" => ClipboardCommand::SelectAll,
            _ => return false,
        };
        if !self.runtime.widgets.focused_text_editable() {
            return true;
        }
        match command {
            ClipboardCommand::SelectAll => {
                self.runtime.widgets.select_all_focused_text();
            }
            ClipboardCommand::Copy | ClipboardCommand::Cut => {
                let Some(text) = self.runtime.widgets.selected_text() else {
                    return true;
                };
                if let Err(message) = self.clipboard_set_text(text) {
                    self.app.on_event(&AmeEvent::ClipboardFailed {
                        operation: if command == ClipboardCommand::Copy {
                            ClipboardOperation::Copy
                        } else {
                            ClipboardOperation::Cut
                        },
                        message,
                    });
                    return true;
                }
                if command == ClipboardCommand::Cut
                    && let Some((id, value)) = self.runtime.widgets.delete_selection()
                {
                    self.notify_text_change(id, value);
                }
            }
            ClipboardCommand::Paste => match self.clipboard_get_text() {
                Ok(Some(text)) => {
                    if let Some((id, value)) = self.runtime.widgets.insert_text(&text) {
                        self.notify_text_change(id, value);
                    }
                }
                Ok(None) => {}
                Err(message) => self.app.on_event(&AmeEvent::ClipboardFailed {
                    operation: ClipboardOperation::Paste,
                    message,
                }),
            },
        }
        true
    }

    pub(super) fn handle_clipboard_event(&mut self, event: &AmeEvent) -> bool {
        if self.runtime.ime_composing {
            return false;
        }
        let AmeEvent::Key {
            key,
            pressed: true,
            repeat: false,
            modifiers,
        } = event
        else {
            return false;
        };
        self.handle_clipboard_shortcut(key, *modifiers)
    }

    pub(super) fn handle_clipboard_shortcut(&mut self, key: &str, modifiers: KeyModifiers) -> bool {
        let Some(command) =
            clipboard_command(key, modifiers, crate::platform::DesktopPlatform::current())
        else {
            return false;
        };
        if !self.runtime.widgets.has_text_focus() {
            if command == ClipboardCommand::Copy
                && let Some(text) = self
                    .runtime
                    .last_view_tree
                    .as_ref()
                    .and_then(|tree| self.runtime.widgets.focused_table_row_text(tree))
            {
                if let Err(message) = self.clipboard_set_text(text) {
                    self.app.on_event(&AmeEvent::ClipboardFailed {
                        operation: ClipboardOperation::Copy,
                        message,
                    });
                }
                return true;
            }
            return false;
        }
        match command {
            ClipboardCommand::Copy | ClipboardCommand::Cut => {
                let Some(text) = self.runtime.widgets.selected_text() else {
                    return true;
                };
                if let Err(message) = self.clipboard_set_text(text) {
                    self.app.on_event(&AmeEvent::ClipboardFailed {
                        operation: if command == ClipboardCommand::Copy {
                            ClipboardOperation::Copy
                        } else {
                            ClipboardOperation::Cut
                        },
                        message,
                    });
                    return true;
                }
                if command == ClipboardCommand::Cut
                    && let Some((id, value)) = self.runtime.widgets.delete_selection()
                {
                    self.notify_text_change(id, value);
                }
            }
            ClipboardCommand::Paste => match self.clipboard_get_text() {
                Ok(Some(text)) => {
                    if let Some((id, value)) = self.runtime.widgets.insert_text(&text) {
                        self.notify_text_change(id, value);
                    }
                }
                Ok(None) => {}
                Err(message) => self.app.on_event(&AmeEvent::ClipboardFailed {
                    operation: ClipboardOperation::Paste,
                    message,
                }),
            },
            ClipboardCommand::SelectAll => return false,
        }
        true
    }

    fn clipboard_set_text(&mut self, text: String) -> Result<(), String> {
        if self.runtime.clipboard.is_none() {
            self.runtime.clipboard = Some(Box::new(SystemClipboard::new()?));
        }
        self.runtime
            .clipboard
            .as_mut()
            .expect("clipboard was initialized")
            .set_text(text)
    }

    fn clipboard_get_text(&mut self) -> Result<Option<String>, String> {
        if self.runtime.clipboard.is_none() {
            self.runtime.clipboard = Some(Box::new(SystemClipboard::new()?));
        }
        self.runtime
            .clipboard
            .as_mut()
            .expect("clipboard was initialized")
            .get_text()
    }
}
