use super::*;

impl Parser {
    pub(super) fn parse_layout_widget(
        &mut self,
        kind: &str,
        line: usize,
        column: usize,
    ) -> Option<Result<Widget, Diagnostic>> {
        match kind {
            "Canvas" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let canvas_id = self.take_string("canvas slot ID")?;
                    self.expect_symbol(')')?;
                    if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 {
                        return Err(self.error_at(
                            line,
                            column,
                            "canvas ID must contain 1–128 characters",
                        ));
                    }
                    Ok(Widget::Canvas(canvas_id))
                }
            })()),
            "VStack" | "HStack" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    self.expect_keyword("spacing")?;
                    self.expect_symbol(':')?;
                    let spacing = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        children.push(self.parse_widget()?);
                    }
                    self.expect_symbol('}')?;
                    Ok(Widget::Stack {
                        axis: if kind == "VStack" {
                            StackAxis::Vertical
                        } else {
                            StackAxis::Horizontal
                        },
                        spacing,
                        children,
                    })
                }
            })()),
            "Wrap" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    self.expect_keyword("item_spacing")?;
                    self.expect_symbol(':')?;
                    let item_spacing = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("line_spacing")?;
                    self.expect_symbol(':')?;
                    let line_spacing = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    let children = self.parse_widget_block_children()?;
                    Ok(Widget::Wrap {
                        item_spacing,
                        line_spacing,
                        children,
                    })
                }
            })()),
            "ZStack" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    let children = self.parse_widget_block_children()?;
                    if children.is_empty() {
                        return Err(self.error_here("ZStack requires at least one child widget"));
                    }
                    Ok(Widget::ZStack(children))
                }
            })()),
            "Positioned" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let (mut top, mut right, mut bottom, mut left) = (None, None, None, None);
                    let (mut width, mut height) = (None, None);
                    while !self.at_symbol(')') {
                        let (edge_line, edge_column) = self.location();
                        let edge = self.take_ident(
                            "position option (top, right, bottom, left, width, or height)",
                        )?;
                        self.expect_symbol(':')?;
                        let offset = self.parse_expression()?;
                        let target = match edge.as_str() {
                            "top" => &mut top,
                            "right" => &mut right,
                            "bottom" => &mut bottom,
                            "left" => &mut left,
                            "width" => &mut width,
                            "height" => &mut height,
                            _ => {
                                return Err(self.error_at(
                                    edge_line,
                                    edge_column,
                                    "unknown position option; expected an edge or width/height",
                                ));
                            }
                        };
                        if target.replace(offset).is_some() {
                            return Err(self.error_at(
                                edge_line,
                                edge_column,
                                format!("position edge `{edge}` is repeated"),
                            ));
                        }
                        if self.at_symbol(',') {
                            self.expect_symbol(',')?;
                        } else if !self.at_symbol(')') {
                            return Err(
                                self.error_here("expected `,` or `)` after position offset")
                            );
                        }
                    }
                    self.expect_symbol(')')?;
                    if top.is_none() && right.is_none() && bottom.is_none() && left.is_none() {
                        return Err(self.error_here("Positioned requires at least one edge offset"));
                    }
                    let mut children = self.parse_widget_block_children()?;
                    if children.len() != 1 {
                        return Err(self.error_here("Positioned requires exactly one child widget"));
                    }
                    Ok(Widget::Positioned {
                        top,
                        right,
                        bottom,
                        left,
                        width,
                        height,
                        animation: None,
                        child: Box::new(
                            children
                                .pop()
                                .ok_or_else(|| self.error_here("missing Positioned child"))?,
                        ),
                    })
                }
            })()),
            "Offset" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    self.expect_keyword("x")?;
                    self.expect_symbol(':')?;
                    let x = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("y")?;
                    self.expect_symbol(':')?;
                    let y = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    let mut children = self.parse_widget_block_children()?;
                    if children.len() != 1 {
                        return Err(self.error_here("Offset requires exactly one child widget"));
                    }
                    Ok(Widget::Offset {
                        x,
                        y,
                        animation: None,
                        child: Box::new(
                            children
                                .pop()
                                .ok_or_else(|| self.error_here("missing Offset child"))?,
                        ),
                    })
                }
            })()),
            "SplitPane" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let axis_name = self.take_ident("split axis (Horizontal or Vertical)")?;
                    let axis = match axis_name.as_str() {
                        "Horizontal" => StackAxis::Horizontal,
                        "Vertical" => StackAxis::Vertical,
                        _ => {
                            return Err(
                                self.error_here("split axis must be Horizontal or Vertical")
                            );
                        }
                    };
                    self.expect_symbol(',')?;
                    let binding = self.take_ident("Float ratio binding")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("split ratio change action")?;
                    self.expect_symbol(')')?;
                    let mut children = self.parse_widget_block_children()?;
                    if children.len() != 2 {
                        return Err(self.error_here("SplitPane requires exactly two child widgets"));
                    }
                    let second = children
                        .pop()
                        .ok_or_else(|| self.error_here("missing second SplitPane child"))?;
                    let first = children
                        .pop()
                        .ok_or_else(|| self.error_here("missing first SplitPane child"))?;
                    Ok(Widget::SplitPane {
                        axis,
                        binding,
                        action,
                        animation: None,
                        first: Box::new(first),
                        second: Box::new(second),
                    })
                }
            })()),
            "Grid" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let mut columns = None;
                let mut min_item_width = None;
                let mut max_item_width = None;
                let mut max_columns = None;
                let mut spacing = None;
                let mut seen = Vec::new();
                while !self.at_symbol(')') {
                    let property = self.take_ident("Grid property")?;
                    if seen.iter().any(|previous| previous == &property) {
                        return Err(
                            self.error_here(format!("duplicate Grid property `{property}`"))
                        );
                    }
                    seen.push(property.clone());
                    self.expect_symbol(':')?;
                    match property.as_str() {
                        "columns" => columns = Some(self.take_u32("grid column count")?),
                        "min_item_width" => {
                            min_item_width = Some(self.take_u32("minimum Grid item width")?)
                        }
                        "max_item_width" => {
                            max_item_width = Some(self.take_u32("maximum Grid item width")?)
                        }
                        "max_columns" => {
                            max_columns = Some(self.take_u32("maximum Grid column count")?)
                        }
                        "spacing" => spacing = Some(self.parse_expression()?),
                        _ => {
                            return Err(
                                self.error_here(format!("unknown Grid property `{property}`"))
                            );
                        }
                    }
                    if !self.at_symbol(')') {
                        self.expect_symbol(',')?;
                    }
                }
                self.expect_symbol(')')?;
                let spacing =
                    spacing.ok_or_else(|| self.error_here("Grid requires a `spacing` property"))?;
                let mut children = Vec::new();
                self.expect_symbol('{')?;
                while !self.at_symbol('}') {
                    children.push(self.parse_widget()?);
                }
                self.expect_symbol('}')?;
                if let Some(min_item_width) = min_item_width {
                    if columns.is_some() {
                        return Err(
                            self.error_here("Grid cannot combine `columns` with `min_item_width`")
                        );
                    }
                    let max_columns = max_columns.unwrap_or(12);
                    if min_item_width == 0
                        || min_item_width > 16_384
                        || max_columns == 0
                        || max_columns > 64
                        || max_item_width
                            .is_some_and(|width| width < min_item_width || width > 16_384)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "responsive Grid requires min_item_width 1–16384, max_columns 1–64, and max_item_width >= min_item_width",
                        ));
                    }
                    if let [
                        Widget::ForEach {
                            adaptive_grid,
                            height,
                            ..
                        },
                    ] = children.as_mut_slice()
                        && height.is_some()
                    {
                        *adaptive_grid = Some(super::AdaptiveGridDecl {
                            min_item_width,
                            max_item_width,
                            max_columns,
                            spacing: spacing.clone(),
                        });
                    }
                    // Keep responsive Grid on the AdaptiveGrid AST/runtime path
                    // so direct children and virtualized ForEach share sizing.
                    Ok(Widget::AdaptiveGrid {
                        min_item_width,
                        max_item_width,
                        max_columns,
                        spacing,
                        children,
                    })
                } else {
                    let Some(columns) = columns else {
                        return Err(
                            self.error_here("Grid requires either `columns` or `min_item_width`")
                        );
                    };
                    if max_item_width.is_some() || max_columns.is_some() {
                        return Err(self.error_here(
                            "`max_item_width` and `max_columns` require responsive `min_item_width`",
                        ));
                    }
                    Ok(Widget::Grid {
                        columns,
                        spacing,
                        children,
                    })
                }
            })()),
            "AdaptiveGrid" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    self.expect_keyword("min_item_width")?;
                    self.expect_symbol(':')?;
                    let min_item_width = self.take_u32("minimum adaptive-grid item width")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("max_columns")?;
                    self.expect_symbol(':')?;
                    let max_columns = self.take_u32("maximum adaptive-grid column count")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("spacing")?;
                    self.expect_symbol(':')?;
                    let spacing = self.parse_expression()?;
                    let max_item_width = if self.at_symbol(',') {
                        self.expect_symbol(',')?;
                        self.expect_keyword("max_item_width")?;
                        self.expect_symbol(':')?;
                        Some(self.take_u32("maximum adaptive-grid item width")?)
                    } else {
                        None
                    };
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        children.push(self.parse_widget()?);
                    }
                    self.expect_symbol('}')?;
                    if let [
                        Widget::ForEach {
                            adaptive_grid,
                            height,
                            ..
                        },
                    ] = children.as_mut_slice()
                        && height.is_some()
                    {
                        *adaptive_grid = Some(super::AdaptiveGridDecl {
                            min_item_width,
                            max_item_width,
                            max_columns,
                            spacing: spacing.clone(),
                        });
                    }
                    Ok(Widget::AdaptiveGrid {
                        min_item_width,
                        max_item_width,
                        max_columns,
                        spacing,
                        children,
                    })
                }
            })()),
            "GridSpan" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
                                return Err(self.error_here(format!(
                                    "unknown GridSpan property `{property}`"
                                )));
                            }
                        };
                        if slot.replace(value).is_some() {
                            return Err(self.error_here(format!(
                                "GridSpan property `{property}` is repeated"
                            )));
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
            })()),
            "Center" => Some((|| -> Result<Widget, Diagnostic> {
                Ok(Widget::Center(self.parse_widget_block_children()?))
            })()),
            "PortalAnchor" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let anchor_id = self.take_string("portal anchor ID")?;
                    self.expect_symbol(')')?;
                    let mut children = self.parse_widget_block_children()?;
                    if children.len() != 1 {
                        return Err(
                            self.error_here("PortalAnchor requires exactly one child widget")
                        );
                    }
                    Ok(Widget::PortalAnchor {
                        anchor_id,
                        child: Box::new(children.remove(0)),
                    })
                }
            })()),
            "Portal" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let anchor_id = self.take_string("portal anchor ID")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("placement")?;
                    self.expect_symbol(':')?;
                    let (placement_line, placement_column) = self.location();
                    let placement = match self.take_ident("portal placement")?.as_str() {
                        "below" => crate::view::PortalPlacement::Below,
                        "above" => crate::view::PortalPlacement::Above,
                        "start" => crate::view::PortalPlacement::Start,
                        "end" => crate::view::PortalPlacement::End,
                        _ => {
                            return Err(self.error_at(
                                placement_line,
                                placement_column,
                                "portal placement must be below, above, start, or end",
                            ));
                        }
                    };
                    self.expect_symbol(')')?;
                    let mut children = self.parse_widget_block_children()?;
                    if children.len() != 1 {
                        return Err(self.error_here("Portal requires exactly one child widget"));
                    }
                    Ok(Widget::Portal {
                        anchor_id,
                        placement,
                        child: Box::new(children.remove(0)),
                    })
                }
            })()),
            "Card" => {
                Some((|| -> Result<Widget, Diagnostic> {
                    if !self.at_symbol('(') {
                        return Ok(Widget::Card(self.parse_widget_block_children()?));
                    }
                    self.expect_symbol('(')?;
                    let (
                        mut surface,
                        mut border,
                        mut radius,
                        mut radius_left,
                        mut radius_right,
                        mut border_style,
                        mut elevation,
                        mut padding,
                        mut spacing,
                    ) = (None, None, None, None, None, None, None, None, None);
                    let mut seen = std::collections::HashSet::new();
                    while !self.at_symbol(')') {
                        let (line, column) = self.location();
                        let property = self.take_ident(
                            "Card property (surface, border, radius, radius_left, radius_right, border_style, elevation, padding, spacing)",
                        )?;
                        if !seen.insert(property.clone()) {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("duplicate Card property `{property}`"),
                            ));
                        }
                        self.expect_symbol(':')?;
                        match property.as_str() {
                            "surface" => surface = Some(self.take_bool("Card surface flag")?),
                            "border" => border = Some(self.take_bool("Card border flag")?),
                            "radius" => radius = Some(self.parse_expression()?),
                            "radius_left" => radius_left = Some(self.parse_expression()?),
                            "radius_right" => radius_right = Some(self.parse_expression()?),
                            "elevation" => elevation = Some(self.parse_expression()?),
                            "padding" => padding = Some(self.parse_expression()?),
                            "spacing" => spacing = Some(self.parse_expression()?),
                            "border_style" => {
                                border_style =
                                    Some(match self.take_ident("Card border style")?.as_str() {
                                        "solid" => crate::view::BorderStyle::Solid,
                                        "dashed" => {
                                            self.expect_symbol('(')?;
                                            let dash = self.take_u32("border dash length")? as f32;
                                            self.expect_symbol(',')?;
                                            let gap = self.take_u32("border dash gap")? as f32;
                                            self.expect_symbol(')')?;
                                            crate::view::BorderStyle::Dashed { dash, gap }
                                        }
                                        _ => return Err(self.error_here(
                                            "Card border_style must be solid or dashed(dash, gap)",
                                        )),
                                    });
                            }
                            _ => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    format!("unknown Card property `{property}`"),
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    Ok(Widget::StyledCard {
                        children: self.parse_widget_block_children()?,
                        surface,
                        border,
                        radius,
                        radius_left,
                        radius_right,
                        border_style,
                        elevation,
                        padding,
                        spacing,
                    })
                })())
            }
            "ActionCard" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let mut action = None;
                    let mut label = None;
                    while !self.at_symbol(')') {
                        let property = self.take_ident("ActionCard property (action, label)")?;
                        self.expect_symbol(':')?;
                        match property.as_str() {
                            "action" => action = Some(self.take_ident("action name")?),
                            "label" => label = Some(self.take_string("accessible label")?),
                            _ => {
                                return Err(self.error_here(format!(
                                    "unknown ActionCard property `{property}`"
                                )));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                    let action =
                        action.ok_or_else(|| self.error_here("ActionCard requires `action`"))?;
                    let label = label.ok_or_else(|| {
                        self.error_here("ActionCard requires an accessible `label`")
                    })?;
                    Ok(Widget::ActionCard {
                        action,
                        label,
                        children: self.parse_widget_block_children()?,
                    })
                }
            })()),
            "ActionArea" => Some((|| -> Result<Widget, Diagnostic> {
                self.expect_symbol('(')?;
                let mut action = None;
                let mut label = None;
                while !self.at_symbol(')') {
                    let property = self.take_ident("ActionArea property (action, label)")?;
                    self.expect_symbol(':')?;
                    match property.as_str() {
                        "action" => action = Some(self.take_ident("action name")?),
                        "label" => label = Some(self.take_string("accessible label")?),
                        _ => {
                            return Err(self
                                .error_here(format!("unknown ActionArea property `{property}`")));
                        }
                    }
                    if !self.at_symbol(')') {
                        self.expect_symbol(',')?;
                    }
                }
                self.expect_symbol(')')?;
                let action =
                    action.ok_or_else(|| self.error_here("ActionArea requires `action`"))?;
                let label = label
                    .ok_or_else(|| self.error_here("ActionArea requires an accessible `label`"))?;
                let mut children = self.parse_widget_block_children()?;
                if children.len() != 1 {
                    return Err(self.error_here("ActionArea requires exactly one child widget"));
                }
                Ok(Widget::ActionArea {
                    action,
                    label,
                    child: Box::new(children.remove(0)),
                })
            })()),
            "Overlay" => Some((|| -> Result<Widget, Diagnostic> {
                {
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
            })()),
            "Padding" => {
                Some((|| -> Result<Widget, Diagnostic> {
                    self.expect_symbol('(')?;
                    // Keep the compact single-value form, while accepting the
                    // asymmetric forms needed for real menu, row, and card insets.
                    let first = self.current().clone();
                    let named = matches!(first.kind, TokenKind::Ident(_))
                        && self
                            .tokens
                            .get(self.cursor + 1)
                            .is_some_and(|token| token.kind == TokenKind::Symbol(':'));
                    let (form, values) = if named {
                        let first_name = self.take_ident("padding direction")?;
                        self.expect_symbol(':')?;
                        let first_value = self.parse_expression()?;
                        self.expect_symbol(',')?;
                        let second_name = self.take_ident("padding direction")?;
                        self.expect_symbol(':')?;
                        let second_value = self.parse_expression()?;
                        if matches!(first_name.as_str(), "horizontal" | "vertical")
                            && matches!(second_name.as_str(), "horizontal" | "vertical")
                            && first_name != second_name
                        {
                            let (horizontal, vertical) = if first_name == "horizontal" {
                                (first_value, second_value)
                            } else {
                                (second_value, first_value)
                            };
                            (2, vec![horizontal, vertical])
                        } else {
                            let edge_index = |name: &str| match name {
                                "top" => Some(0),
                                "right" => Some(1),
                                "bottom" => Some(2),
                                "left" => Some(3),
                                _ => None,
                            };
                            let mut edges: [Option<Expr>; 4] = [None, None, None, None];
                            for (name, value) in
                                [(first_name, first_value), (second_name, second_value)]
                            {
                                let Some(index) = edge_index(&name) else {
                                    return Err(self.error_here(
                                    "named Padding expects horizontal/vertical or top/right/bottom/left",
                                ));
                                };
                                if edges[index].replace(value).is_some() {
                                    return Err(
                                        self.error_here(format!("duplicate Padding edge `{name}`"))
                                    );
                                }
                            }
                            while self.at_symbol(',') {
                                self.expect_symbol(',')?;
                                let name = self.take_ident("padding edge")?;
                                self.expect_symbol(':')?;
                                let value = self.parse_expression()?;
                                let Some(index) = edge_index(&name) else {
                                    return Err(
                                        self.error_here(format!("unknown Padding edge `{name}`"))
                                    );
                                };
                                if edges[index].replace(value).is_some() {
                                    return Err(
                                        self.error_here(format!("duplicate Padding edge `{name}`"))
                                    );
                                }
                            }
                            let [Some(top), Some(right), Some(bottom), Some(left)] = edges else {
                                return Err(self.error_here(
                                    "four-edge Padding requires top, right, bottom, and left",
                                ));
                            };
                            (4, vec![top, right, bottom, left])
                        }
                    } else {
                        let mut values = vec![self.parse_expression()?];
                        while self.at_symbol(',') {
                            self.expect_symbol(',')?;
                            values.push(self.parse_expression()?);
                        }
                        (values.len(), values)
                    };
                    self.expect_symbol(')')?;
                    let child = Box::new(self.parse_widget_block()?);
                    match form {
                        1 => {
                            let [amount] = values.as_slice() else {
                                return Err(self.error_here("Padding requires one value"));
                            };
                            Ok(Widget::Padding {
                                amount: amount.clone(),
                                animation: None,
                                child,
                            })
                        }
                        2 => {
                            let [horizontal, vertical] = values.as_slice() else {
                                return Err(self.error_here("Padding requires two values"));
                            };
                            Ok(Widget::PaddingXY {
                                horizontal: horizontal.clone(),
                                vertical: vertical.clone(),
                                animation: None,
                                child,
                            })
                        }
                        4 => {
                            let [top, right, bottom, left] = values.as_slice() else {
                                return Err(self.error_here("Padding requires four edge values"));
                            };
                            Ok(Widget::PaddingEdges {
                                top: top.clone(),
                                right: right.clone(),
                                bottom: bottom.clone(),
                                left: left.clone(),
                                animation: None,
                                child,
                            })
                        }
                        count => Err(self
                            .error_here(format!("Padding expects 1, 2, or 4 values, got {count}"))),
                    }
                })())
            }
            "Indent" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let depth = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    let child = self.parse_widget_block()?;
                    Ok(Widget::Indent {
                        depth,
                        child: Box::new(child),
                    })
                }
            })()),
            "MaxWidth" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let width = self.take_u32("maximum width")?;
                    self.expect_symbol(')')?;
                    let child = self.parse_widget_block()?;
                    Ok(Widget::MaxWidth {
                        width,
                        child: Box::new(child),
                    })
                }
            })()),
            "MinWidth" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let width = self.take_u32("minimum width")?;
                    self.expect_symbol(')')?;
                    let child = self.parse_widget_block()?;
                    Ok(Widget::MinWidth {
                        width,
                        child: Box::new(child),
                    })
                }
            })()),
            "Grow" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let weight = self.take_u32("grow weight")?;
                    self.expect_symbol(')')?;
                    let child = self.parse_widget_block()?;
                    Ok(Widget::Grow {
                        weight,
                        child: Box::new(child),
                    })
                }
            })()),
            "Align" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let alignment = match self.take_ident("cross-axis alignment")?.as_str() {
                        "start" | "top" | "leading" => CrossAlignment::Start,
                        "center" => CrossAlignment::Center,
                        "end" | "bottom" | "trailing" => CrossAlignment::End,
                        "stretch" => CrossAlignment::Stretch,
                        "baseline" => CrossAlignment::Baseline,
                        other => {
                            return Err(self.error_here(format!(
                            "unknown alignment `{other}`; expected start, center, end, stretch, or baseline"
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
            })()),
            "ScrollView" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let height = self.parse_expression()?;
                    let mut follow_binding = None;
                    let mut scroll_binding = None;
                    let mut id = None;
                    while self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("ScrollView option")?;
                        self.expect_symbol(':')?;
                        let binding = self.take_ident("ScrollView binding")?;
                        if option == "id" {
                            if id.replace(binding).is_some() {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    "duplicate ScrollView option `id`",
                                ));
                            }
                            continue;
                        }
                        let target = match option.as_str() {
                            "follow_bottom" => &mut follow_binding,
                            "scroll_to" => &mut scroll_binding,
                            _ => {
                                return Err(self.error_at(
                                    option_line,
                                    option_column,
                                    format!("unknown ScrollView option `{option}`"),
                                ));
                            }
                        };
                        if target.replace(binding).is_some() {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("duplicate ScrollView option `{option}`"),
                            ));
                        }
                    }
                    self.expect_symbol(')')?;
                    self.expect_symbol('{')?;
                    let mut children = Vec::new();
                    while !self.at_symbol('}') {
                        children.push(self.parse_widget()?);
                    }
                    self.expect_symbol('}')?;
                    Ok(Widget::ScrollView {
                        height,
                        follow_binding,
                        scroll_binding,
                        id,
                        children,
                    })
                }
            })()),
            "HorizontalScrollView" => Some((|| -> Result<Widget, Diagnostic> {
                {
                    self.expect_symbol('(')?;
                    let width = self.parse_expression()?;
                    let mut id = None;
                    if self.at_symbol(',') {
                        self.advance();
                        let (option_line, option_column) = self.location();
                        let option = self.take_ident("HorizontalScrollView option")?;
                        if option != "id" {
                            return Err(self.error_at(
                                option_line,
                                option_column,
                                format!("unknown HorizontalScrollView option `{option}`"),
                            ));
                        }
                        self.expect_symbol(':')?;
                        id = Some(self.take_ident("HorizontalScrollView id")?);
                    }
                    self.expect_symbol(')')?;
                    let children = self.parse_widget_block_children()?;
                    Ok(Widget::HorizontalScrollView {
                        width,
                        id,
                        children,
                    })
                }
            })()),
            _ => None,
        }
    }
}
