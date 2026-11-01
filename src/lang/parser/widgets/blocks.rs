use super::*;

impl Parser {
    pub(super) fn parse_widget_block(&mut self) -> Result<Widget, Diagnostic> {
        self.expect_symbol('{')?;
        let children = self.parse_widget_block_children_after_open()?;
        Ok(Widget::Stack {
            axis: StackAxis::Vertical,
            spacing: Expr::Literal(Value::Int(0)),
            children,
        })
    }

    pub(super) fn parse_widget_block_children(&mut self) -> Result<Vec<Widget>, Diagnostic> {
        self.expect_symbol('{')?;
        self.parse_widget_block_children_after_open()
    }

    pub(in super::super) fn parse_widget_block_children_after_open(
        &mut self,
    ) -> Result<Vec<Widget>, Diagnostic> {
        let mut children = Vec::new();
        while !self.at_symbol('}') {
            children.push(self.parse_widget()?);
        }
        self.expect_symbol('}')?;
        Ok(children)
    }
}
