//! Expression and literal parsing for the Ame language.

use super::*;

impl Parser {
    pub(super) fn parse_expression(&mut self) -> Result<Expr, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_expression_inner();
        self.recursion_depth -= 1;
        result
    }

    pub(super) fn parse_expression_inner(&mut self) -> Result<Expr, Diagnostic> {
        let left = self.parse_or()?;
        let left = if self.current().kind == TokenKind::Coalesce {
            self.advance();
            Expr::Coalesce {
                left: Box::new(left),
                right: Box::new(self.parse_expression()?),
            }
        } else {
            left
        };
        if self.at_symbol('?') {
            self.advance();
            let mut when_true = self.parse_expression()?;
            self.expect_symbol(':')?;
            let mut when_false = self.parse_expression()?;
            let true_is_null = is_null_literal(&when_true);
            let false_is_null = is_null_literal(&when_false);
            if true_is_null ^ false_is_null {
                let value_branch = if true_is_null {
                    &when_false
                } else {
                    &when_true
                };
                if let Ok(value_type) = check_expression(value_branch, &self.visible_types) {
                    let optional_type = match value_type {
                        AmeType::Optional(_) => Some(value_type),
                        AmeType::Int => Some(AmeType::Optional(ScalarType::Int)),
                        AmeType::Float => Some(AmeType::Optional(ScalarType::Float)),
                        AmeType::Bool => Some(AmeType::Optional(ScalarType::Bool)),
                        AmeType::String => Some(AmeType::Optional(ScalarType::String)),
                        _ => None,
                    };
                    if let Some(optional_type) = optional_type {
                        if true_is_null {
                            when_true = Expr::TypedNull(optional_type);
                            if !matches!(value_type, AmeType::Optional(_)) {
                                when_false = Expr::Optionalize(Box::new(when_false));
                            }
                        } else {
                            when_false = Expr::TypedNull(optional_type);
                            if !matches!(value_type, AmeType::Optional(_)) {
                                when_true = Expr::Optionalize(Box::new(when_true));
                            }
                        }
                    }
                }
            }
            return Ok(Expr::Conditional {
                condition: Box::new(left),
                when_true: Box::new(when_true),
                when_false: Box::new(when_false),
            });
        }
        Ok(left)
    }

    pub(super) fn parse_or(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_and()?;
        while self.current().kind == TokenKind::Logical(LogicalOp::Or) {
            self.advance();
            expression = Expr::Logical {
                op: LogicalOp::Or,
                left: Box::new(expression),
                right: Box::new(self.parse_and()?),
            };
        }
        Ok(expression)
    }

    pub(super) fn parse_and(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_comparison()?;
        while self.current().kind == TokenKind::Logical(LogicalOp::And) {
            self.advance();
            expression = Expr::Logical {
                op: LogicalOp::And,
                left: Box::new(expression),
                right: Box::new(self.parse_comparison()?),
            };
        }
        Ok(expression)
    }

    pub(super) fn parse_comparison(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_sum()?;
        if let TokenKind::Compare(op) = self.current().kind {
            self.advance();
            let mut right = self.parse_sum()?;
            let left_is_null = is_null_literal(&expression);
            let right_is_null = is_null_literal(&right);
            if left_is_null ^ right_is_null {
                let value_branch = if left_is_null { &right } else { &expression };
                if let Ok(AmeType::Optional(inner)) =
                    check_expression(value_branch, &self.visible_types)
                {
                    let null_type = AmeType::Optional(inner);
                    if left_is_null {
                        expression = Expr::TypedNull(null_type);
                    } else {
                        right = Expr::TypedNull(null_type);
                    }
                }
            }
            if matches!(self.current().kind, TokenKind::Compare(_)) {
                return Err(self.error_here("comparison operators cannot be chained"));
            }
            expression = Expr::Compare {
                op,
                left: Box::new(expression),
                right: Box::new(right),
            };
        }
        Ok(expression)
    }

    pub(super) fn parse_sum(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_product()?;
        while self.at_symbol('+') || self.at_symbol('-') {
            let op = if self.at_symbol('+') {
                ArithmeticOp::Add
            } else {
                ArithmeticOp::Subtract
            };
            self.advance();
            expression = Expr::Arithmetic {
                op,
                left: Box::new(expression),
                right: Box::new(self.parse_product()?),
            };
        }
        Ok(expression)
    }

    pub(super) fn parse_product(&mut self) -> Result<Expr, Diagnostic> {
        let mut expression = self.parse_unary()?;
        while self.at_symbol('*') || self.at_symbol('/') || self.at_symbol('%') {
            let op = match self.current().kind {
                TokenKind::Symbol('*') => ArithmeticOp::Multiply,
                TokenKind::Symbol('/') => ArithmeticOp::Divide,
                _ => ArithmeticOp::Remainder,
            };
            self.advance();
            expression = Expr::Arithmetic {
                op,
                left: Box::new(expression),
                right: Box::new(self.parse_unary()?),
            };
        }
        Ok(expression)
    }

    pub(super) fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_unary_inner();
        self.recursion_depth -= 1;
        result
    }

    pub(super) fn parse_unary_inner(&mut self) -> Result<Expr, Diagnostic> {
        if self.at_symbol('-') {
            self.advance();
            return Ok(Expr::Negate(Box::new(self.parse_unary()?)));
        }
        if self.current().kind == TokenKind::Not {
            self.advance();
            return Ok(Expr::Not(Box::new(self.parse_unary()?)));
        }
        self.parse_atom()
    }

    pub(super) fn parse_atom(&mut self) -> Result<Expr, Diagnostic> {
        match self.current().kind.clone() {
            TokenKind::Symbol('(') => {
                self.advance();
                let expression = self.parse_expression()?;
                self.expect_symbol(')')?;
                Ok(expression)
            }
            TokenKind::Int(value) => {
                self.advance();
                Ok(Expr::Literal(Value::Int(value)))
            }
            TokenKind::Float(value) => {
                self.advance();
                Ok(Expr::Literal(Value::Float(value)))
            }
            TokenKind::Symbol('-') => {
                self.advance();
                match self.current().kind.clone() {
                    TokenKind::Int(value) => {
                        self.advance();
                        Ok(Expr::Literal(Value::Int(-value)))
                    }
                    TokenKind::Float(value) => {
                        self.advance();
                        Ok(Expr::Literal(Value::Float(-value)))
                    }
                    _ => Err(self.error_here("`-` must precede a numeric literal")),
                }
            }
            TokenKind::String(value) => {
                self.advance();
                Ok(Expr::Literal(Value::String(value)))
            }
            TokenKind::Ident(name) if name == "true" || name == "false" => {
                self.advance();
                Ok(Expr::Literal(Value::Bool(name == "true")))
            }
            TokenKind::Ident(name) if name == "null" => {
                self.advance();
                Ok(Expr::Literal(Value::Optional(None)))
            }
            TokenKind::Ident(name) => {
                let (line, column) = self.location();
                self.advance();
                let modifier = match name.as_str() {
                    "ShiftPressed" => Some(ModifierKey::Shift),
                    "ControlPressed" => Some(ModifierKey::Control),
                    "AltPressed" => Some(ModifierKey::Alt),
                    "SuperPressed" => Some(ModifierKey::Super),
                    _ => None,
                };
                if let Some(key) = modifier {
                    if !self.allow_modifier_expressions {
                        return Err(self.error_at(
                            line,
                            column,
                            "modifier state is only available inside action blocks".to_owned(),
                        ));
                    }
                    return Ok(Expr::Modifier(key));
                }
                if let Some(enum_id) = self.enum_ids.get(&name).copied() {
                    self.expect_symbol('.')?;
                    let (line, column) = self.location();
                    let case = self.take_ident("enum case")?;
                    if !self
                        .enum_variants
                        .get(&enum_id)
                        .is_some_and(|cases| cases.contains(&case))
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("unknown case `{case}` for enum `{name}`"),
                        ));
                    }
                    return Ok(Expr::EnumCase {
                        enum_id,
                        value: case,
                    });
                }
                if matches!(name.as_str(), "Length" | "Count") && self.at_symbol('(') {
                    self.advance();
                    let value = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(if name == "Count" {
                        Expr::Count(Box::new(value))
                    } else {
                        Expr::Length(Box::new(value))
                    });
                }
                if name == "ViewportWidth" && self.at_symbol('(') {
                    self.advance();
                    self.expect_symbol(')')?;
                    return Ok(Expr::ViewportWidth);
                }
                if name == "ViewportHeight" && self.at_symbol('(') {
                    self.advance();
                    self.expect_symbol(')')?;
                    return Ok(Expr::ViewportHeight);
                }
                if name == "Spacing" && self.at_symbol('(') {
                    self.advance();
                    let token = self.take_ident("spacing token")?;
                    self.expect_symbol(')')?;
                    return Ok(Expr::Spacing(match token.as_str() {
                        "xsmall" => super::SpacingToken::Xsmall,
                        "small" => super::SpacingToken::Small,
                        "medium" => super::SpacingToken::Medium,
                        "large" => super::SpacingToken::Large,
                        "xlarge" => super::SpacingToken::Xlarge,
                        "xxlarge" => super::SpacingToken::Xxlarge,
                        _ => {
                            return Err(self.error_here(format!(
                                "unknown spacing token `{token}`; expected xsmall, small, medium, large, xlarge, or xxlarge"
                            )));
                        }
                    }));
                }
                if name == "Clamp" && self.at_symbol('(') {
                    self.advance();
                    let value = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let min = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let max = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Expr::Clamp([Box::new(value), Box::new(min), Box::new(max)]));
                }
                if name == "ResponsiveLength" && self.at_symbol('(') {
                    self.advance();
                    let reference_value = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let reference_extent = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let min = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let max = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Expr::ResponsiveLength([
                        Box::new(reference_value),
                        Box::new(reference_extent),
                        Box::new(min),
                        Box::new(max),
                    ]));
                }
                if name == "ResponsiveHeight" && self.at_symbol('(') {
                    self.advance();
                    let reference_value = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let reference_extent = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let min = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let max = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    return Ok(Expr::ResponsiveHeight([
                        Box::new(reference_value),
                        Box::new(reference_extent),
                        Box::new(min),
                        Box::new(max),
                    ]));
                }
                if self.at_symbol('(') {
                    return self.parse_function_call(&name);
                }
                let mut path = name;
                while self.at_symbol('.') {
                    self.advance();
                    path.push('.');
                    path.push_str(&self.take_ident("field name after `.`")?);
                }
                Ok(Expr::Variable(path))
            }
            _ => Err(self.error_here("expected a literal or state reference")),
        }
    }

    pub(super) fn parse_function_call(&mut self, name: &str) -> Result<Expr, Diagnostic> {
        let (line, column) = self.location();
        self.expect_symbol('(')?;
        let mut arguments = Vec::new();
        if !self.at_symbol(')') {
            loop {
                arguments.push(self.parse_expression()?);
                if !self.at_symbol(',') {
                    break;
                }
                self.advance();
            }
        }
        self.expect_symbol(')')?;
        let function = self.functions.get(name).cloned().ok_or_else(|| {
            let message = if self.has_later_function(name) {
                format!(
                    "function `{name}` is declared later; move its `fn` declaration before this use"
                )
            } else if let Some(suggestion) =
                closest_suggestion(name, self.functions.keys().map(String::as_str))
            {
                format!("unknown function `{name}`; did you mean `{suggestion}`?")
            } else {
                format!("unknown function `{name}`")
            };
            self.error_at(line, column, message)
        })?;
        if arguments.len() != function.parameters.len() {
            return Err(self.error_at(
                line,
                column,
                format!(
                    "function `{name}` expects {} arguments, got {}",
                    function.parameters.len(),
                    arguments.len()
                ),
            ));
        }
        let mut normalized_arguments = arguments;
        for (argument, parameter) in normalized_arguments.iter_mut().zip(&function.parameters) {
            if is_null_literal(argument) && matches!(parameter.ty, AmeType::Optional(_)) {
                *argument = Expr::TypedNull(parameter.ty);
                continue;
            }
            let actual = check_expression(argument, &self.visible_types).map_err(|message| {
                self.error_at(
                    line,
                    column,
                    format!(
                        "invalid argument for function `{name}` parameter `{}`: {message}",
                        parameter.name
                    ),
                )
            })?;
            if actual == parameter.ty {
                continue;
            }
            if let (AmeType::Optional(inner), actual_scalar) = (parameter.ty, actual) {
                let matches_inner = matches!(
                    (inner, actual_scalar),
                    (ScalarType::Int, AmeType::Int)
                        | (ScalarType::Float, AmeType::Float)
                        | (ScalarType::Bool, AmeType::Bool)
                        | (ScalarType::String, AmeType::String)
                );
                if matches_inner {
                    *argument = Expr::Optionalize(Box::new(argument.clone()));
                    continue;
                }
            }
            return Err(self.error_at(
                line,
                column,
                format!(
                    "function `{name}` parameter `{}` expects {}, got {}",
                    parameter.name,
                    parameter.ty.name(),
                    actual.name()
                ),
            ));
        }
        const MAX_FUNCTION_EXPANSION_NODES: usize = 32_768;
        let argument_sizes = function
            .parameters
            .iter()
            .zip(&normalized_arguments)
            .map(|(parameter, argument)| {
                let size = expanded_expression_size(
                    argument,
                    &HashMap::new(),
                    0,
                    MAX_FUNCTION_EXPANSION_NODES,
                )
                .unwrap_or(MAX_FUNCTION_EXPANSION_NODES + 1);
                (parameter.name.as_str(), size)
            })
            .collect::<HashMap<_, _>>();
        if expanded_expression_size(
            &function.body,
            &argument_sizes,
            0,
            MAX_FUNCTION_EXPANSION_NODES,
        )
        .is_none()
        {
            return Err(self.error_at(
                line,
                column,
                format!(
                    "expanding function `{name}` exceeds the {}-node expression limit",
                    MAX_FUNCTION_EXPANSION_NODES
                ),
            ));
        }
        let substitutions = function
            .parameters
            .iter()
            .map(|parameter| parameter.name.as_str())
            .zip(normalized_arguments.iter())
            .collect::<HashMap<_, _>>();
        let expanded = substitute_expression(&function.body, &substitutions);
        Ok(expanded)
    }

    pub(super) fn parse_literal(&mut self) -> Result<Value, Diagnostic> {
        if matches!(&self.current().kind, TokenKind::Ident(name) if name == "null") {
            self.advance();
            return Ok(Value::Optional(None));
        }
        if self.at_symbol('[') {
            self.advance();
            let mut items = Vec::new();
            if !self.at_symbol(']') {
                loop {
                    items.push(self.parse_literal()?);
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.advance();
                }
            }
            self.expect_symbol(']')?;
            return Ok(Value::List(items));
        }
        if self.at_symbol('{') {
            self.advance();
            let mut fields = BTreeMap::new();
            if !self.at_symbol('}') {
                loop {
                    let key = self.take_ident("record literal field")?;
                    self.expect_symbol(':')?;
                    let value = self.parse_literal()?;
                    if fields.insert(key.clone(), value).is_some() {
                        return Err(
                            self.error_here(format!("duplicate record literal field `{key}`"))
                        );
                    }
                    if !self.at_symbol(',') {
                        break;
                    }
                    self.advance();
                }
            }
            self.expect_symbol('}')?;
            return Ok(Value::Record(fields));
        }
        match self.parse_atom()? {
            Expr::Literal(value) => Ok(value),
            _ => Err(self.error_here("state initial value must be a literal")),
        }
    }
}
