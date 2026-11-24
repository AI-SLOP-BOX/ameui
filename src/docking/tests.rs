use super::*;

fn layout() -> DockLayout {
    DockLayout::from_root(DockNode::Split {
        id: "root_split".into(),
        axis: StackAxis::Horizontal,
        ratio: 0.4,
        first: Box::new(DockNode::Tabs {
            id: "left_tabs".into(),
            panels: vec!["scene".into(), "assets".into()],
            active: "scene".into(),
        }),
        second: Box::new(DockNode::Tabs {
            id: "right_tabs".into(),
            panels: vec!["inspector".into()],
            active: "inspector".into(),
        }),
    })
    .unwrap()
}

#[path = "tests/grp01.rs"]
mod grp01;
#[path = "tests/grp02.rs"]
mod grp02;
#[path = "tests/grp03.rs"]
mod grp03;
#[path = "tests/grp04.rs"]
mod grp04;
