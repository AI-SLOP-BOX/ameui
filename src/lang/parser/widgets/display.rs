//! display widget parser.

use super::*;

pub(crate) struct ButtonOptions {
    pub tone: EnumExpr<ButtonTone>,
    pub size: EnumExpr<ButtonSize>,
    pub disabled: Option<Expr>,
    pub loading: Option<Expr>,
    pub icon_name: Option<Expr>,
    pub radius: Option<Expr>,
    pub padding: Option<Expr>,
    pub background: Option<Expr>,
    pub border: Option<Expr>,
    pub text_color: Option<Expr>,
}

#[path = "display/palette_nodes.rs"]
mod palette_nodes;
#[path = "display/part01.rs"]
mod part01;
#[path = "display/part02.rs"]
mod part02;
#[path = "display/part03.rs"]
mod part03;
#[path = "display/part04.rs"]
mod part04;
