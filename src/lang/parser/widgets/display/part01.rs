use super::*;

impl Parser {
    /// Shared `tone`/`size`/`disabled`/`loading` option parsing for both
    /// `Button` and `IconButton`, so the two cannot drift apart again.
    /// Plain `Button` additionally accepts `icon: "name"`.
    pub(crate) fn parse_button_options(
        &mut self,
        allow_icon: bool,
    ) -> Result<ButtonOptions, Diagnostic> {
        let mut tone = ButtonTone::Primary;
        let mut size = ButtonSize::Regular;
        let mut disabled = None;
        let mut loading = None;
        let mut icon_name = None;
        let mut seen_options = HashSet::new();
        while self.at_symbol(',') {
            self.advance();
            let (option_line, option_column) = self.location();
            let option = self.take_ident("button option")?;
            self.expect_symbol(':')?;
            if !seen_options.insert(option.clone()) {
                return Err(self.error_at(
                    option_line,
                    option_column,
                    format!("button option `{option}` is repeated"),
                ));
            }
            if option == "disabled" {
                disabled = Some(self.parse_expression()?);
                continue;
            }
            if option == "loading" {
                loading = Some(self.parse_expression()?);
                continue;
            }
            if option == "icon" {
                if !allow_icon {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "`icon` is only valid on `Button`",
                    ));
                }
                let (icon_line, icon_column) = self.location();
                let name = self.take_string("icon name")?;
                if !crate::icons::names().any(|known| known == name) {
                    return Err(self.error_at(
                        icon_line,
                        icon_column,
                        format!("unknown Ame icon `{name}`"),
                    ));
                }
                icon_name = Some(name);
                continue;
            }
            let value = self.take_ident("button option value")?;
            match (option.as_str(), value.as_str()) {
                ("tone", "primary") => tone = ButtonTone::Primary,
                ("tone", "secondary") => tone = ButtonTone::Secondary,
                ("tone", "destructive") => tone = ButtonTone::Destructive,
                ("tone", "ghost") => tone = ButtonTone::Ghost,
                ("tone", "overlay") => tone = ButtonTone::Overlay,
                ("size", "small") => size = ButtonSize::Small,
                ("size", "regular") => size = ButtonSize::Regular,
                ("size", "large") => size = ButtonSize::Large,
                ("tone", _) => {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "button tone must be `primary`, `secondary`, `destructive`, `ghost`, or `overlay`",
                    ));
                }
                ("size", _) => {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "button size must be `small`, `regular`, or `large`",
                    ));
                }
                _ => {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "button options are `tone`, `size`, `disabled`, `loading`, and `icon`",
                    ));
                }
            }
        }
        Ok(ButtonOptions {
            tone,
            size,
            disabled,
            loading,
            icon_name,
        })
    }
}
