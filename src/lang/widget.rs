use super::*;
#[path = "lower/widgets/dock_decl.rs"]
mod dock_decl;
pub(crate) use dock_decl::*;
#[path = "widget_menu_specs.rs"]
mod widget_menu_specs;
pub(crate) use widget_menu_specs::{CommandNodeSpec, ContextMenuNodeSpec, SelectOptionNode};

#[path = "widget_enum_expr.rs"]
mod enum_expr;
pub(crate) use enum_expr::EnumExpr;

#[path = "widget_enum.rs"]
mod widget_enum;
pub(crate) use widget_enum::Widget;
