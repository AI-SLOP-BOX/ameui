use super::*;

impl Parser {
    /// Parses a surface corner radius. `full` (and any numeric radius above the
    /// legacy 256 cap) maps to a pill sentinel; rendering clamps it to half the
    /// shorter side.
    fn take_surface_radius(&mut self, label: &str) -> Result<f32, Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(name) if name == "full") {
            self.advance();
            return Ok(crate::view::PILL_RADIUS);
        }
        let value = self.take_f64(label)? as f32;
        if !value.is_finite() || value < 0.0 {
            return Err(self.error_here(format!("{label} must be a non-negative number or `full`")));
        }
        Ok(value.min(crate::view::PILL_RADIUS))
    }

    /// Tail of the layout dispatch table (800-line file budget).
    pub(super) fn parse_layout_widget_tail(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
        token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        let _ = (line, column, token);
        let widget = match kind {
            "GridSpan" => {
                self.expect_symbol('(')?;
                let mut column = None;
                let mut row = None;
                let mut columns = None;
                let mut rows = None;
                loop {
                    let property = self.take_ident("GridSpan property")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("GridSpan value")?;
                    let slot = match property.as_str() {
                        "column" => &mut column,
                        "row" => &mut row,
                        "columns" => &mut columns,
                        "rows" => &mut rows,
                        _ => {
                            return Err(
                                self.error_here(format!("unknown GridSpan property `{property}`"))
                            );
                        }
                    };
                    if slot.replace(value).is_some() {
                        return Err(
                            self.error_here(format!("GridSpan property `{property}` is repeated"))
                        );
                    }
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.expect_symbol(',')?;
                }
                self.expect_symbol(')')?;
                let columns =
                    columns.ok_or_else(|| self.error_here("GridSpan requires `columns`"))?;
                let rows = rows.ok_or_else(|| self.error_here("GridSpan requires `rows`"))?;
                let child = self.parse_widget_block()?;
                Ok(Widget::GridSpan {
                    column,
                    row,
                    columns,
                    rows,
                    child: Box::new(child),
                })
            }
            "Center" => Ok(Widget::Center(self.parse_widget_block_children()?)),
            "Card" | "Surface" => {
                // Static panels must not opt the entire surface into hover/glow behavior;
                // `.ame` `Surface` is the documented non-interactive container marker (REQ-376).
                let is_surface = kind == "Surface";
                let (
                    padding,
                    spacing,
                    hover_color,
                    hover_border_color,
                    hover_duration_ms,
                    hover_easing,
                    hover_elevation,
                    hover_strength,
                    hover_scale,
                    background_color,
                    border_color,
                    radius,
                    corner_radii,
                    border,
                    border_width,
                    backdrop_blur,
                    on_swipe_down,
                    on_tap,
                ) = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    let mut padding = None;
                    let mut spacing = None;
                    let mut hover_color = None;
                    let mut hover_border_color = None;
                    let mut hover_duration_ms = None;
                    let mut hover_easing = None;
                    let mut hover_elevation = None;
                    let mut hover_strength = None;
                    let mut hover_scale = None;
                    let mut background_color = None;
                    let mut border_color = None;
                    let mut radius = None;
                    let mut corner_radii: Option<[f32; 4]> = None;
                    let mut corner_radii_seen = 0u8;
                    let mut border = None;
                    let mut border_width = None;
                    let mut backdrop_blur = None;
                    let mut on_swipe_down = None;
                    let mut on_tap = None;
                    while !self.at_symbol(')') {
                        let property = self.take_ident("Card property")?;
                        self.expect_symbol(':')?;
                        match property.as_str() {
                            "padding" | "spacing" => {
                                let value = self.take_u32("Card dimension")?;
                                if value > 256 {
                                    return Err(self.error_here(
                                        "Card padding and spacing must be between 0 and 256",
                                    ));
                                }
                                let slot = if property == "padding" {
                                    &mut padding
                                } else {
                                    &mut spacing
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "hover_color" => {
                                let value = self.take_string("#RRGGBB hover color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self
                                        .error_here("Card hover_color must be a #RRGGBB string"));
                                }
                                if hover_color.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_color` is repeated")
                                    );
                                }
                            }
                            "hover_border_color" => {
                                let value = self.take_string("#RRGGBB hover border color")?;
                                if parse_theme_color(&value).is_none() {
                                    return Err(self.error_here(
                                        "Card hover_border_color must be a #RRGGBB string",
                                    ));
                                }
                                if hover_border_color.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_border_color` is repeated",
                                    ));
                                }
                            }
                            "hover_duration_ms" => {
                                let value = self.take_u32("Card hover duration")?;
                                if !(1..=10_000).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_duration_ms must be between 1 and 10000",
                                    ));
                                }
                                if hover_duration_ms.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_duration_ms` is repeated",
                                    ));
                                }
                            }
                            "hover_easing" => {
                                let (line, column) = self.location();
                                let easing = match self.take_ident("Card hover easing")?.as_str() {
                                    "linear" => Easing::Linear,
                                    "ease_in" => Easing::EaseIn,
                                    "ease_out" => Easing::EaseOut,
                                    "ease_in_out" => Easing::EaseInOut,
                                    "ease_in_out_cubic" => Easing::EaseInOutCubic,
                                    "ease_out_cubic" => Easing::EaseOutCubic,
                                    "ease_out_back" => Easing::EaseOutBack,
                                    _ => {
                                        return Err(self.error_at(
                                            line,
                                            column,
                                            "hover_easing must be linear, ease_in, ease_out, ease_in_out, ease_in_out_cubic, ease_out_cubic, or ease_out_back",
                                        ));
                                    }
                                };
                                if hover_easing.replace(easing).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_easing` is repeated")
                                    );
                                }
                            }
                            "hover_elevation" => {
                                let value = self.take_f64("Card hover elevation")? as f32;
                                if !value.is_finite() || !(0.0..=64.0).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_elevation must be between 0 and 64",
                                    ));
                                }
                                if hover_elevation.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `hover_elevation` is repeated",
                                    ));
                                }
                            }
                            "background" | "border_color" => {
                                let value = self.take_string("#RRGGBB surface color")?;
                                if !(value.contains('{') && value.contains('}'))
                                    && parse_theme_color(&value).is_none()
                                    && !(property == "background"
                                        && crate::view::parse_background_gradient_css(&value)
                                            .is_some())
                                {
                                    return Err(self.error_here(format!(
                                        "Card {property} must be a #RRGGBB string or gradient"
                                    )));
                                }
                                let slot = if property == "background" {
                                    &mut background_color
                                } else {
                                    &mut border_color
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "radius" => {
                                let value = self.take_surface_radius("Card radius")?;
                                if radius.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `radius` is repeated")
                                    );
                                }
                            }
                            "radius_top_left"
                            | "radius_top_right"
                            | "radius_bottom_left"
                            | "radius_bottom_right" => {
                                let value = self.take_surface_radius("Card corner radius")?;
                                let mut radii = corner_radii.unwrap_or([0.0; 4]);
                                let index = match property.as_str() {
                                    "radius_top_left" => 0,
                                    "radius_top_right" => 1,
                                    "radius_bottom_right" => 2,
                                    _ => 3,
                                };
                                let bit = 1u8 << index;
                                if corner_radii_seen & bit != 0 {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                                corner_radii_seen |= bit;
                                radii[index] = value;
                                corner_radii = Some(radii);
                            }
                            "on_tap" | "on_click" => {
                                let action = self.take_ident("surface tap action")?;
                                if action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                    return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                                }
                                if on_tap.replace(action).is_some() {
                                    return Err(self.error_here(format!(
                                        "Card property `{property}` is repeated"
                                    )));
                                }
                            }
                            "backdrop_blur" => {
                                let value = self.take_u32("surface backdrop blur")?;
                                if value == 0 || value > 128 {
                                    return Err(self.error_here(
                                        "Card backdrop_blur must be in 1..=128 pixels",
                                    ));
                                }
                                if backdrop_blur.replace(value).is_some() {
                                    return Err(self.error_here(
                                        "Card property `backdrop_blur` is repeated",
                                    ));
                                }
                            }
                            "on_swipe_down" => {
                                let action = self.take_ident("surface swipe-down action")?;
                                if action.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                    return Err(self.error_here(
                                        "action IDs with the `__ame_binding_update_` prefix are reserved",
                                    ));
                                }
                                if on_swipe_down.replace(action).is_some() {
                                    return Err(self.error_here(
                                        "Card property `on_swipe_down` is repeated",
                                    ));
                                }
                            }
                            "border" => {
                                let value = self.take_bool("surface border flag")?;
                                if border.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `border` is repeated")
                                    );
                                }
                            }
                            "border_width" => {
                                let value = self.take_f64("surface border width")? as f32;
                                if !value.is_finite() || !(0.0..=32.0).contains(&value) {
                                    return Err(self
                                        .error_here("Card border_width must be between 0 and 32"));
                                }
                                if border_width.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `border_width` is repeated")
                                    );
                                }
                            }
                            "hover_strength" => {
                                let value = self.take_f64("Card hover strength")? as f32;
                                if !value.is_finite() || !(0.0..=1.0).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_strength must be between 0.0 and 1.0",
                                    ));
                                }
                                if hover_strength.replace(value).is_some() {
                                    return Err(self
                                        .error_here("Card property `hover_strength` is repeated"));
                                }
                            }
                            "hover_scale" => {
                                let value = self.take_f64("Card hover scale")? as f32;
                                if !value.is_finite() || !(0.8..=1.2).contains(&value) {
                                    return Err(self.error_here(
                                        "Card hover_scale must be between 0.8 and 1.2",
                                    ));
                                }
                                if hover_scale.replace(value).is_some() {
                                    return Err(
                                        self.error_here("Card property `hover_scale` is repeated")
                                    );
                                }
                            }
                            _ => {
                                return Err(
                                    self.error_here(format!("unknown Card property `{property}`"))
                                );
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    (
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        corner_radii,
                        border,
                        border_width,
                        backdrop_blur,
                        on_swipe_down,
                        on_tap,
                    )
                } else {
                    (
                        None, None, None, None, None, None, None, None, None, None, None, None,
                        None, None, None, None, None, None,
                    )
                };
                let children = self.parse_widget_block_children()?;
                if is_surface {
                    // Static surface default: explicit hover cues are skipped entirely
                    // (the shell layer skips the whole hover/focus halo when both are 0).
                    let hover_strength = hover_strength.or(Some(0.0));
                    let hover_elevation = hover_elevation.or(Some(0.0));
                    Ok(Widget::CardStyled {
                        children,
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        corner_radii,
                        border,
                        border_width,
                        on_tap,
                        backdrop_blur,
                        on_swipe_down,
                    })
                } else if padding.is_some()
                    || spacing.is_some()
                    || hover_color.is_some()
                    || hover_border_color.is_some()
                    || hover_duration_ms.is_some()
                    || hover_easing.is_some()
                    || hover_elevation.is_some()
                    || hover_strength.is_some()
                    || hover_scale.is_some()
                    || background_color.is_some()
                    || border_color.is_some()
                    || radius.is_some()
                    || border.is_some()
                    || border_width.is_some()
                {
                    Ok(Widget::CardStyled {
                        children,
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        corner_radii,
                        border,
                        border_width,
                        on_tap,
                        backdrop_blur,
                        on_swipe_down,
                    })
                } else if backdrop_blur.is_some() || on_swipe_down.is_some() {
                    Ok(Widget::CardStyled {
                        children,
                        padding,
                        spacing,
                        hover_color,
                        hover_border_color,
                        hover_duration_ms,
                        hover_easing,
                        hover_elevation,
                        hover_strength,
                        hover_scale,
                        background_color,
                        border_color,
                        radius,
                        corner_radii,
                        border,
                        border_width,
                        on_tap,
                        backdrop_blur,
                        on_swipe_down,
                    })
                } else {
                    Ok(Widget::Card(children))
                }
            }
            "Overlay" => {
                let dismiss_action = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("overlay dismissal action")?;
                    self.expect_symbol(')')?;
                    Some(action)
                } else {
                    None
                };
                Ok(Widget::Overlay {
                    children: self.parse_widget_block_children()?,
                    dismiss_action,
                })
            }
            "HitArea" => {
                self.expect_symbol('(')?;
                let name = self.take_string("HitArea accessible name")?;
                if name.is_empty() {
                    return Err(self.error_here("HitArea accessible name cannot be empty"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action_id = self.take_ident("HitArea action name")?;
                if action_id.is_empty() {
                    return Err(self.error_here("HitArea action must be a non-empty action name"));
                }
                let mut role = crate::view::AccessibilityRole::Button;
                while self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("role")?;
                    self.expect_symbol(':')?;
                    let role_ident = self.take_ident("HitArea role")?;
                    role = match role_ident.as_str() {
                        "group" => crate::view::AccessibilityRole::Group,
                        "heading" => crate::view::AccessibilityRole::Heading,
                        "button" => crate::view::AccessibilityRole::Button,
                        "checkbox" => crate::view::AccessibilityRole::Checkbox,
                        "radio_group" => crate::view::AccessibilityRole::RadioGroup,
                        "radio_button" => crate::view::AccessibilityRole::RadioButton,
                        "textfield" => crate::view::AccessibilityRole::TextField,
                        "textarea" => crate::view::AccessibilityRole::TextArea,
                        "slider" => crate::view::AccessibilityRole::Slider,
                        "select" => crate::view::AccessibilityRole::Select,
                        "image" => crate::view::AccessibilityRole::Image,
                        "status" => crate::view::AccessibilityRole::Status,
                        "table" => crate::view::AccessibilityRole::Table,
                        "row" => crate::view::AccessibilityRole::Row,
                        "cell" => crate::view::AccessibilityRole::Cell,
                        "column_header" => crate::view::AccessibilityRole::ColumnHeader,
                        "tree" => crate::view::AccessibilityRole::Tree,
                        "tree_item" => crate::view::AccessibilityRole::TreeItem,
                        "dialog" => crate::view::AccessibilityRole::Dialog,
                        "alert_dialog" => crate::view::AccessibilityRole::AlertDialog,
                        "alert" => crate::view::AccessibilityRole::Alert,
                        "tab_list" => crate::view::AccessibilityRole::TabList,
                        "tab" => crate::view::AccessibilityRole::Tab,
                        "tab_panel" => crate::view::AccessibilityRole::TabPanel,
                        "menu" => crate::view::AccessibilityRole::Menu,
                        "menu_item" => crate::view::AccessibilityRole::MenuItem,
                        "tooltip" => crate::view::AccessibilityRole::Tooltip,
                        "link" => crate::view::AccessibilityRole::Link,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown HitArea role `{other}`; use group, heading, button, checkbox, radio_group, radio_button, textfield, textarea, slider, select, image, status, table, row, cell, column_header, tree, tree_item, dialog, alert_dialog, alert, tab_list, tab, tab_panel, menu, menu_item, tooltip, or link"
                            )));
                        }
                    };
                }
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Misc(Box::new(WidgetMisc::AccessibleHitArea {
                    role,
                    name,
                    action_id,
                    child: Box::new(child),
                })))
            }
            "Padding" => {
                self.expect_symbol('(')?;
                let (horizontal, vertical) = self.parse_padding_values()?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::PaddingXY {
                    horizontal,
                    vertical,
                    child: Box::new(child),
                })
            }
            "Indent" => {
                self.expect_symbol('(')?;
                let depth = self.parse_expression()?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Indent {
                    depth,
                    child: Box::new(child),
                })
            }
            "AnimatedVisibility" => {
                let child = self.parse_widget_block()?;
                Ok(Widget::AnimatedVisibility {
                    child: Box::new(child),
                })
            }
            "static" => {
                // REQ-386: `static { ... }` opts a subtree into retained-scene reuse.
                let child = self.parse_widget_block()?;
                Ok(Widget::Static {
                    child: Box::new(child),
                })
            }
            "MaxWidth" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("maximum width")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::MaxWidth {
                    width,
                    child: Box::new(child),
                })
            }
            "MinWidth" => {
                self.expect_symbol('(')?;
                let width = self.take_u32("minimum width")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::MinWidth {
                    width,
                    child: Box::new(child),
                })
            }
            "Grow" => {
                self.expect_symbol('(')?;
                let weight = self.take_u32("grow weight")?;
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Grow {
                    weight,
                    child: Box::new(child),
                })
            }
            "ZoomLod" => self.parse_zoom_lod_widget(line, column),
            "Align" => {
                self.expect_symbol('(')?;
                let alignment = match self.take_ident("cross-axis alignment")?.as_str() {
                    "start" | "top" | "leading" => CrossAlignment::Start,
                    "center" => CrossAlignment::Center,
                    "end" | "bottom" | "trailing" => CrossAlignment::End,
                    "stretch" => CrossAlignment::Stretch,
                    other => {
                        return Err(self.error_here(format!(
                            "unknown alignment `{other}`; expected start, center, end, or stretch"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                let child = self.parse_widget_block()?;
                Ok(Widget::Align {
                    alignment,
                    child: Box::new(child),
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }

    /// REQ-463: `ZoomLod(min_scale: 0.5, max_scale: 2.0) { detail: ..., simplified: ... }`.
    ///
    /// Branch labels may also be spelled `detailed_child:` / `simple_child:`;
    /// two unlabelled children in the block work too (slot 0 = detailed, slot 1
    /// = simplified). Bounds default to the shared renderer constants and must
    /// be finite with `0 <= min_scale < max_scale`.
    fn parse_zoom_lod_widget(&mut self, line: usize, column: usize) -> Result<Widget, Diagnostic> {
        use crate::widgets::zoom_lod::{DEFAULT_MAX_SCALE, DEFAULT_MIN_SCALE};
        let mut min_scale = f64::from(DEFAULT_MIN_SCALE);
        let mut max_scale = f64::from(DEFAULT_MAX_SCALE);
        let mut seen_min = false;
        let mut seen_max = false;
        if self.at_symbol('(') {
            self.advance();
            while !self.at_symbol(')') {
                let key = self.take_ident("ZoomLod option")?;
                self.expect_symbol(':')?;
                let value = self.take_f64("ZoomLod scale")?;
                match key.as_str() {
                    "min_scale" => {
                        if seen_min {
                            return Err(self.error_here("ZoomLod option `min_scale` is repeated"));
                        }
                        seen_min = true;
                        min_scale = value;
                    }
                    "max_scale" => {
                        if seen_max {
                            return Err(self.error_here("ZoomLod option `max_scale` is repeated"));
                        }
                        seen_max = true;
                        max_scale = value;
                    }
                    other => {
                        return Err(self.error_here(format!(
                            "unknown ZoomLod option `{other}`; expected `min_scale` or `max_scale`"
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
        }
        if !min_scale.is_finite()
            || !max_scale.is_finite()
            || min_scale < 0.0
            || min_scale >= max_scale
        {
            return Err(self.error_at(
                line,
                column,
                format!(
                    "ZoomLod bounds must be finite with 0 <= min_scale < max_scale (got {min_scale}, {max_scale})"
                ),
            ));
        }

        self.expect_symbol('{')?;
        let mut detailed: Option<Widget> = None;
        let mut simple: Option<Widget> = None;
        while !self.at_symbol('}') {
            // A labelled branch looks like `detail: <widget>`; detect the
            // `ident ':'` lookahead before falling back to a positional child.
            let label = match (&self.current().kind, self.tokens.get(self.cursor + 1)) {
                (TokenKind::Ident(name), Some(next)) if next.kind == TokenKind::Symbol(':') => {
                    match name.as_str() {
                        "detail" | "detailed" | "detailed_child" => Some(0),
                        "simple" | "simplified" | "simple_child" => Some(1),
                        _ => None,
                    }
                }
                _ => None,
            };
            if let Some(slot) = label {
                self.advance();
                self.advance();
                let duplicate = if slot == 0 {
                    detailed.is_some()
                } else {
                    simple.is_some()
                };
                if duplicate {
                    let name = if slot == 0 { "detail" } else { "simplified" };
                    return Err(self.error_here(format!("duplicate `{name}` branch in ZoomLod")));
                }
            }
            let child = self.parse_widget()?;
            let slot = match label {
                Some(slot) => slot,
                None if detailed.is_none() => 0,
                None if simple.is_none() => 1,
                None => {
                    return Err(self.error_here("ZoomLod accepts exactly two child widgets"));
                }
            };
            if slot == 0 {
                detailed = Some(child);
            } else {
                simple = Some(child);
            }
            if self.at_symbol(',') {
                self.advance();
            }
        }
        self.expect_symbol('}')?;
        let detailed_child =
            detailed.ok_or_else(|| self.error_here("ZoomLod requires a detailed child"))?;
        let simple_child =
            simple.ok_or_else(|| self.error_here("ZoomLod requires a simplified child"))?;
        Ok(Widget::ZoomLod {
            min_scale,
            max_scale,
            detailed_child: Box::new(detailed_child),
            simple_child: Box::new(simple_child),
        })
    }
}
