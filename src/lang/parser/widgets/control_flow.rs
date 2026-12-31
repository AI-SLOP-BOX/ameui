//! control_flow widget parser.

use super::*;

impl Parser {
    pub(super) fn parse_control_flow_widget(
        &mut self,
        kind: &str,
        _line: usize,
        _column: usize,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let widget = match kind {
            "If" => {
                self.expect_symbol('(')?;
                let condition = self.parse_expression()?;
                self.expect_symbol(')')?;
                let then_widget = self.parse_widget_block()?;
                let else_widget = if matches!(&self.current().kind, TokenKind::Ident(word) if word == "else")
                {
                    self.advance();
                    Some(Box::new(self.parse_widget_block()?))
                } else {
                    None
                };
                Ok(Widget::If {
                    condition,
                    then_widget: Box::new(then_widget),
                    else_widget,
                })
            }
            "Responsive" | "Adaptive" => {
                self.expect_symbol('(')?;
                let mut breakpoint = 640;
                let mut regular_breakpoint = None;
                while !self.at_symbol(')') {
                    let key = self.take_ident("breakpoint option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "breakpoint" | "width" | "compact_breakpoint" => {
                            breakpoint = self.take_breakpoint("breakpoint width")?;
                        }
                        "regular_breakpoint" => {
                            regular_breakpoint =
                                Some(self.take_breakpoint("regular breakpoint width")?);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Responsive option `{other}`; expected `breakpoint` or `regular_breakpoint`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut narrow = None;
                let mut regular = None;
                let mut wide = None;
                while !self.at_symbol('}') {
                    let branch =
                        self.take_ident("Responsive branch (compact/narrow, regular, or wide)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "narrow" | "compact" => {
                            if narrow.is_some() {
                                return Err(self.error_here(
                                    "duplicate `compact:`/`narrow:` branch in Responsive",
                                ));
                            }
                            narrow = Some(widget);
                        }
                        "regular" => {
                            if regular.is_some() {
                                return Err(
                                    self.error_here("duplicate `regular:` branch in Responsive")
                                );
                            }
                            regular = Some(widget);
                        }
                        "wide" => {
                            if wide.is_some() {
                                return Err(
                                    self.error_here("duplicate `wide:` branch in Responsive")
                                );
                            }
                            wide = Some(widget);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Responsive branch `{other}`; expected `compact`/`narrow`, `regular`, or `wide`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let narrow = narrow.ok_or_else(|| {
                    self.error_here("Responsive requires `compact:`/`narrow: <Widget>`")
                })?;
                let wide =
                    wide.ok_or_else(|| self.error_here("Responsive requires `wide: <Widget>`"))?;
                if let Some(reg_bp) = regular_breakpoint {
                    if reg_bp <= breakpoint {
                        return Err(self.error_here(format!(
                            "Responsive `regular_breakpoint` ({reg_bp}) must be greater than `breakpoint` ({breakpoint})"
                        )));
                    }
                    if regular.is_none() {
                        return Err(self.error_here(
                            "Responsive with `regular_breakpoint` requires a `regular: <Widget>` branch",
                        ));
                    }
                } else if regular.is_some() {
                    return Err(self.error_here(
                        "Responsive with `regular:` branch requires `regular_breakpoint`",
                    ));
                }
                Ok(Widget::Responsive {
                    breakpoint,
                    regular_breakpoint,
                    narrow: Box::new(narrow),
                    regular: regular.map(Box::new),
                    wide: Box::new(wide),
                })
            }
            "Async" | "AsyncBoundary" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("async binding identifier")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut loading = None;
                let mut error = None;
                let mut cancelled = None;
                let mut timeout = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self
                        .take_ident("async branch (loading, error, cancelled, timeout, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "loading" => {
                            if loading.is_some() {
                                return Err(self.error_here("duplicate `loading:` branch in Async"));
                            }
                            loading = Some(widget);
                        }
                        "error" => {
                            if error.is_some() {
                                return Err(self.error_here("duplicate `error:` branch in Async"));
                            }
                            error = Some(widget);
                        }
                        "cancelled" => {
                            if cancelled.is_some() {
                                return Err(
                                    self.error_here("duplicate `cancelled:` branch in Async")
                                );
                            }
                            cancelled = Some(widget);
                        }
                        "timeout" => {
                            if timeout.is_some() {
                                return Err(self.error_here("duplicate `timeout:` branch in Async"));
                            }
                            timeout = Some(widget);
                        }
                        "content" | "ready" => {
                            if content.is_some() {
                                return Err(self.error_here("duplicate `content:` branch in Async"));
                            }
                            content = Some(widget);
                        }
                        other => {
                            return Err(self.error_here(format!("unknown Async branch `{other}`; expected `loading`, `error`, `cancelled`, `timeout`, or `content`")));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let loading =
                    loading.ok_or_else(|| self.error_here("Async requires `loading: <Widget>`"))?;
                let content =
                    content.ok_or_else(|| self.error_here("Async requires `content: <Widget>`"))?;
                Ok(Widget::AsyncBoundary {
                    binding,
                    loading: Box::new(loading),
                    error: error.map(Box::new),
                    cancelled: cancelled.map(Box::new),
                    timeout: timeout.map(Box::new),
                    content: Box::new(content),
                })
            }
            "EditableText" => {
                self.expect_symbol('(')?;
                let binding = self.take_ident("editable text binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("commit action")?;
                let mut cancel_action = None;
                let mut non_empty = true;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident("editable text option (cancel_action, non_empty)")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "cancel" | "cancel_action" => {
                            cancel_action = Some(self.take_ident("cancel action")?);
                        }
                        "non_empty" => {
                            non_empty = self.take_bool("non_empty boolean")?;
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown EditableText option `{other}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                Ok(Widget::EditableText {
                    binding,
                    action,
                    cancel_action,
                    non_empty,
                })
            }
            "SyncScroll" => {
                self.expect_symbol('(')?;
                self.expect_symbol('[')?;
                let mut views = Vec::new();
                while !self.at_symbol(']') {
                    views.push(self.take_ident("synced view identifier")?);
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(']')?;
                let mut proportional = true;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("mode")?;
                    self.expect_symbol(':')?;
                    let mode = self.take_ident("scroll sync mode")?;
                    proportional = mode == "proportional";
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::SyncScroll {
                    views,
                    proportional,
                    child: Box::new(child),
                })
            }
            "BottomSheet" => {
                self.expect_symbol('(')?;
                self.expect_keyword("is_open")?;
                self.expect_symbol(':')?;
                let id = self.take_ident("bottom sheet Bool binding")?;
                self.expect_symbol(',')?;
                let close_option = self.take_ident("bottom sheet close option")?;
                if close_option != "on_close" && close_option != "on_swipe_down" {
                    return Err(self.error_here(
                        "BottomSheet requires `on_close` or `on_swipe_down` action",
                    ));
                }
                self.expect_symbol(':')?;
                let dismiss_action = self.take_ident("bottom sheet close action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("BottomSheet branch (base, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(widget),
                        "content" | "sheet" => content = Some(widget),
                        other => {
                            return Err(self.error_here(format!(
                                "unknown BottomSheet branch `{other}`; expected `base` or `content`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base =
                    base.ok_or_else(|| self.error_here("BottomSheet requires `base: <Widget>`"))?;
                let content = content
                    .ok_or_else(|| self.error_here("BottomSheet requires `content: <Widget>`"))?;
                Ok(Widget::BottomSheet {
                    id,
                    dismiss_action,
                    base: Box::new(base),
                    content: Box::new(content),
                })
            }
            "Modal" => {
                self.expect_symbol('(')?;
                self.expect_keyword("is_open")?;
                self.expect_symbol(':')?;
                let id = self.take_ident("modal Bool binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("on_close")?;
                self.expect_symbol(':')?;
                let dismiss_action = self.take_ident("modal close action")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut overlay = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("Modal branch (base, content)")?;
                    self.expect_symbol(':')?;
                    let widget = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(widget),
                        "content" | "overlay" => overlay = Some(widget),
                        other => {
                            return Err(self.error_here(format!(
                                "unknown Modal branch `{other}`; expected `base` or `content`"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base =
                    base.ok_or_else(|| self.error_here("Modal requires `base: <Widget>`"))?;
                let overlay =
                    overlay.ok_or_else(|| self.error_here("Modal requires `content: <Widget>`"))?;
                // Keep modal rendering, focus restoration, and dismissal on the
                // established ManagedOverlay path; this syntax only packages
                // its common always-modal settings and explicit close action.
                Ok(Widget::Misc(Box::new(WidgetMisc::ManagedOverlay {
                    id,
                    modal: true,
                    escape_dismiss: true,
                    focus_return: true,
                    dismiss_action: Some(dismiss_action),
                    base: Box::new(base),
                    overlay: Box::new(overlay),
                })))
            }
            "ManagedOverlay" => {
                self.expect_symbol('(')?;
                let id = self.take_ident("overlay id")?;
                let mut modal = true;
                let mut escape_dismiss = true;
                let mut focus_return = true;
                let mut dismiss_action = None;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident(
                        "overlay option (modal, escape_dismiss, focus_return, dismiss_action)",
                    )?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "modal" | "modality" => modal = self.take_bool("modal boolean")?,
                        "escape" | "escape_dismiss" => {
                            escape_dismiss = self.take_bool("escape_dismiss boolean")?
                        }
                        "focus_return" => focus_return = self.take_bool("focus_return boolean")?,
                        "dismiss" | "dismiss_action" => {
                            dismiss_action = Some(self.take_ident("overlay dismiss action")?)
                        }
                        other => {
                            return Err(
                                self.error_here(format!("unknown ManagedOverlay option `{other}`"))
                            );
                        }
                    }
                }
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut base = None;
                let mut overlay = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("ManagedOverlay branch (base, overlay)")?;
                    self.expect_symbol(':')?;
                    let w = self.parse_widget()?;
                    match branch.as_str() {
                        "base" => base = Some(w),
                        "overlay" => overlay = Some(w),
                        other => {
                            return Err(
                                self.error_here(format!("unknown ManagedOverlay branch `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let base = base
                    .ok_or_else(|| self.error_here("ManagedOverlay requires `base: <Widget>`"))?;
                let overlay = overlay.ok_or_else(|| {
                    self.error_here("ManagedOverlay requires `overlay: <Widget>`")
                })?;
                Ok(Widget::Misc(Box::new(WidgetMisc::ManagedOverlay {
                    id,
                    modal,
                    escape_dismiss,
                    focus_return,
                    dismiss_action,
                    base: Box::new(base),
                    overlay: Box::new(overlay),
                })))
            }
            "CompositeInput" => {
                self.expect_symbol('(')?;
                let label = if self.at_symbol(')') {
                    String::new()
                } else {
                    self.take_string("composite input label")?
                };
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut children = Vec::new();
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                Ok(Widget::CompositeInput { label, children })
            }
            "EmptyState" => {
                self.expect_symbol('(')?;
                let collection = self.take_ident("collection identifier")?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut on_empty = None;
                let mut content = None;
                while !self.at_symbol('}') {
                    let branch = self.take_ident("EmptyState branch (empty, content)")?;
                    self.expect_symbol(':')?;
                    let w = self.parse_widget()?;
                    match branch.as_str() {
                        "empty" | "on_empty" | "onboarding" => on_empty = Some(w),
                        "content" | "items" => content = Some(w),
                        other => {
                            return Err(
                                self.error_here(format!("unknown EmptyState branch `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    }
                }
                self.expect_symbol('}')?;
                let on_empty = on_empty
                    .ok_or_else(|| self.error_here("EmptyState requires `empty: <Widget>`"))?;
                let content = content
                    .ok_or_else(|| self.error_here("EmptyState requires `content: <Widget>`"))?;
                Ok(Widget::EmptyState {
                    collection,
                    on_empty: Box::new(on_empty),
                    content: Box::new(content),
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
