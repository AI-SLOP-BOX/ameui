use super::*;

fn parse_button_tone_ident(ident: &str) -> Option<ButtonTone> {
    match ident {
        "primary" => Some(ButtonTone::Primary),
        "secondary" => Some(ButtonTone::Secondary),
        "destructive" | "danger" => Some(ButtonTone::Destructive),
        "ghost" => Some(ButtonTone::Ghost),
        "overlay" => Some(ButtonTone::Overlay),
        "outline" => Some(ButtonTone::Secondary),
        _ => None,
    }
}

fn parse_button_size_ident(ident: &str) -> Option<ButtonSize> {
    match ident {
        "small" => Some(ButtonSize::Small),
        "regular" | "medium" => Some(ButtonSize::Regular),
        "large" => Some(ButtonSize::Large),
        _ => None,
    }
}

fn expr_to_enum_expr<T>(expr: Expr, parse_variant: fn(&str) -> Option<T>) -> Option<EnumExpr<T>> {
    match expr {
        Expr::Variable(ident) => parse_variant(&ident).map(EnumExpr::Literal),
        Expr::Conditional {
            condition,
            when_true,
            when_false,
        } => {
            let when_true = expr_to_enum_expr(*when_true, parse_variant)?;
            let when_false = expr_to_enum_expr(*when_false, parse_variant)?;
            Some(EnumExpr::Conditional {
                condition: *condition,
                when_true: Box::new(when_true),
                when_false: Box::new(when_false),
            })
        }
        _ => None,
    }
}

impl Parser {
    /// Shared `tone`/`size`/`disabled`/`loading` option parsing for both
    /// `Button` and `IconButton`, so the two cannot drift apart again.
    /// Plain `Button` additionally accepts `icon: "name"`.
    pub(crate) fn parse_button_options(
        &mut self,
        allow_icon: bool,
    ) -> Result<ButtonOptions, Diagnostic> {
        let mut tone = EnumExpr::Literal(ButtonTone::Primary);
        let mut size = EnumExpr::Literal(ButtonSize::Regular);
        let mut disabled = None;
        let mut loading = None;
        let mut icon_name = None;
        let mut radius = None;
        let mut padding = None;
        let mut background = None;
        let mut border = None;
        let mut text_color = None;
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
            if matches!(
                option.as_str(),
                "radius" | "padding" | "background" | "border" | "text_color"
            ) {
                let expr = self.parse_expression()?;
                match option.as_str() {
                    "radius" => radius = Some(expr),
                    "padding" => padding = Some(expr),
                    "background" => background = Some(expr),
                    "border" => border = Some(expr),
                    "text_color" => text_color = Some(expr),
                    _ => unreachable!(),
                }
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
                let expr = self.parse_expression()?;
                if let Expr::Literal(Value::String(ref name)) = expr
                    && !(name.contains('{') && name.contains('}'))
                    && !crate::icons::names().any(|known| known == name)
                {
                    return Err(self.error_at(
                        icon_line,
                        icon_column,
                        format!("unknown Ame icon `{name}`"),
                    ));
                }
                icon_name = Some(expr);
                continue;
            }
            match option.as_str() {
                "tone" | "variant" => {
                    let expr = self.parse_expression()?;
                    tone = expr_to_enum_expr(expr, parse_button_tone_ident).ok_or_else(|| {
                        self.error_at(
                            option_line,
                            option_column,
                            "button tone/variant must be `primary`, `secondary`, `outline`, `destructive`/`danger`, `ghost`, or `overlay`",
                        )
                    })?;
                }
                "size" => {
                    let expr = self.parse_expression()?;
                    size = expr_to_enum_expr(expr, parse_button_size_ident).ok_or_else(|| {
                        self.error_at(
                            option_line,
                            option_column,
                            "button size must be `small`, `regular` (or `medium`), or `large`",
                        )
                    })?;
                }
                _ => {
                    return Err(self.error_at(
                        option_line,
                        option_column,
                        "button options are `tone`/`variant`, `size`, `disabled`, `loading`, `icon`, `radius`, `padding`, `background`, `border`, and `text_color`",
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
            radius,
            padding,
            background,
            border,
            text_color,
        })
    }
}
