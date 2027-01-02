pub use super::*;

#[cfg(any(target_os = "macos", test))]
fn osascript_dialog_confirmed(stdout: &str) -> bool {
    stdout.lines().any(|line| {
        let Some(rest) = line.trim().strip_prefix("button returned:") else {
            return false;
        };
        let button = rest.split(',').next().unwrap_or(rest).trim();
        button.eq_ignore_ascii_case("OK") || button.eq_ignore_ascii_case("Yes")
    })
}

impl NativeMessageDialog {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            title: None,
            message: message.into(),
            level: MessageDialogLevel::Info,
            buttons: MessageDialogButtons::Ok,
        }
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn set_level(mut self, level: MessageDialogLevel) -> Self {
        self.level = level;
        self
    }

    pub fn set_buttons(mut self, buttons: MessageDialogButtons) -> Self {
        self.buttons = buttons;
        self
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn level(&self) -> MessageDialogLevel {
        self.level
    }

    pub fn buttons(&self) -> MessageDialogButtons {
        self.buttons
    }

    /// Spawns the dialog asynchronously on a background thread and invokes `on_complete` with true if confirmed (Ok/Yes) or false (Cancel/No/Dismissed).
    pub fn show_async<F>(self, on_complete: F)
    where
        F: FnOnce(bool) + Send + 'static,
    {
        #[cfg(target_arch = "wasm32")]
        {
            on_complete(self.show());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(move || {
                let result = self.show();
                on_complete(result);
            });
        }
    }

    /// Synchronously prompts the user with the message box. Returns true if confirmed (Ok/Yes), false otherwise.
    pub fn show(&self) -> bool {
        if let Some(handled) =
            super::mobile_and_wasm_dialogs::with_platform_dialog_handler(|h| h.show_message(self))
        {
            return handled;
        }
        #[cfg(target_os = "macos")]
        {
            let title = self.title.as_deref().unwrap_or("Alert");
            let icon_str = match self.level {
                MessageDialogLevel::Info => "note",
                MessageDialogLevel::Warning => "caution",
                MessageDialogLevel::Error => "stop",
            };
            let buttons_str = match self.buttons {
                MessageDialogButtons::Ok => "buttons {\"OK\"} default button \"OK\"",
                MessageDialogButtons::OkCancel => {
                    "buttons {\"Cancel\", \"OK\"} default button \"OK\" cancel button \"Cancel\""
                }
                MessageDialogButtons::YesNo => {
                    "buttons {\"No\", \"Yes\"} default button \"Yes\" cancel button \"No\""
                }
            };
            let script = format!(
                "display dialog \"{}\" with title \"{}\" with icon {} {}",
                super::escape_applescript_string(&self.message),
                super::escape_applescript_string(title),
                icon_str,
                buttons_str,
            );
            let output = super::cli_runner::osascript_command(&script)
                .no_timeout()
                .run()
                .ok();
            if let Some(output) = output
                && output.status.success()
            {
                let out = String::from_utf8_lossy(&output.stdout);
                return osascript_dialog_confirmed(&out);
            }
            false
        }
        #[cfg(target_os = "windows")]
        {
            let title = self.title.as_deref().unwrap_or("Alert");
            let icon = match self.level {
                MessageDialogLevel::Info => "[System.Windows.Forms.MessageBoxIcon]::Information",
                MessageDialogLevel::Warning => "[System.Windows.Forms.MessageBoxIcon]::Warning",
                MessageDialogLevel::Error => "[System.Windows.Forms.MessageBoxIcon]::Error",
            };
            let buttons = match self.buttons {
                MessageDialogButtons::Ok => "[System.Windows.Forms.MessageBoxButtons]::OK",
                MessageDialogButtons::OkCancel => {
                    "[System.Windows.Forms.MessageBoxButtons]::OKCancel"
                }
                MessageDialogButtons::YesNo => "[System.Windows.Forms.MessageBoxButtons]::YesNo",
            };
            let script = format!(
                "Add-Type -AssemblyName System.Windows.Forms; [System.Windows.Forms.MessageBox]::Show('{}', '{}', {}, {})",
                super::escape_powershell_single_quoted(&self.message),
                super::escape_powershell_single_quoted(title),
                buttons,
                icon
            );
            let output = super::cli_runner::powershell_command(&script)
                .no_timeout()
                .run()
                .ok();
            if let Some(output) = output
                && output.status.success()
            {
                let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return out == "OK" || out == "Yes";
            }
            false
        }
        #[cfg(target_os = "linux")]
        {
            let mut cmd = super::cli_runner::CliCommand::new("zenity");
            match self.buttons {
                MessageDialogButtons::Ok => {
                    cmd.arg(match self.level {
                        MessageDialogLevel::Info => "--info",
                        MessageDialogLevel::Warning => "--warning",
                        MessageDialogLevel::Error => "--error",
                    });
                }
                MessageDialogButtons::OkCancel => {
                    cmd.arg("--question")
                        .arg("--ok-label=OK")
                        .arg("--cancel-label=Cancel");
                }
                MessageDialogButtons::YesNo => {
                    cmd.arg("--question")
                        .arg("--ok-label=Yes")
                        .arg("--cancel-label=No");
                }
            }
            cmd.arg("--no-markup")
                .arg(format!("--text={}", self.message));
            if let Some(title) = &self.title {
                cmd.arg(format!("--title={title}"));
            }
            cmd.no_timeout();
            let output = match cmd.run() {
                Ok(out) => Some(out),
                Err(_) => {
                    let mut kcmd = super::cli_runner::CliCommand::new("kdialog");
                    if let Some(title) = &self.title {
                        kcmd.arg("--title").arg(title);
                    }
                    match self.buttons {
                        MessageDialogButtons::Ok => {
                            kcmd.arg(match self.level {
                                MessageDialogLevel::Error => "--error",
                                MessageDialogLevel::Warning => "--sorry",
                                MessageDialogLevel::Info => "--msgbox",
                            });
                        }
                        MessageDialogButtons::OkCancel | MessageDialogButtons::YesNo => {
                            kcmd.arg("--yesno");
                        }
                    }
                    kcmd.arg(&self.message);
                    kcmd.no_timeout();
                    kcmd.run().ok()
                }
            };
            if let Some(output) = output {
                return output.status.success();
            }
            false
        }
        #[cfg(target_arch = "wasm32")]
        {
            super::mobile_and_wasm_dialogs::wasm::show_message_dialog(self)
        }
        #[cfg(not(any(
            target_os = "macos",
            target_os = "windows",
            target_os = "linux",
            target_arch = "wasm32"
        )))]
        {
            false
        }
    }
}

#[path = "native_dialogs_and_safe_area_safe_area.rs"]
mod safe_area;
pub use safe_area::*;
