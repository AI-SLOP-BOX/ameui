use super::*;
#[path = "lower/widgets/dock_decl.rs"]
mod dock_decl;
pub(crate) use dock_decl::*;
mod widget_menu_specs;
pub(crate) use widget_menu_specs::{CommandNodeSpec, ContextMenuNodeSpec, SelectOptionNode};

mod widget_enum_expr;
use widget_enum_expr as enum_expr;
pub(crate) use enum_expr::EnumExpr;

mod widget_enum;
pub(crate) use widget_enum::Widget;
