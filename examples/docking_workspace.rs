//! A docking workspace demo: tabs, drag-to-dock with edge zones, resizable
//! splits, and persisted layout state. The docking subsystem keeps the
//! topology in state; the app only supplies panel content.

use ame_ui::{
    app::{App, StateContext, WindowConfig},
    docking::{DockLayout, DockPanel, DockWorkspace},
    event::AmeEvent,
    theme::Theme,
    view::View,
};

#[allow(dead_code)]
struct DockDemo {
    workspace: DockWorkspace,
}

impl DockDemo {
    fn new(context: &StateContext) -> Self {
        let layout = DockLayout::split(
            "root-split",
            ame_ui::view::StackAxis::Horizontal,
            0.55,
            DockLayout::tabs(
                "editor-tabs",
                ["scene", "inspector"],
                Some("scene".to_owned()),
            )
            .expect("editor tabs"),
            DockLayout::single("timeline", "bottom-tabs").expect("bottom panel"),
        )
        .expect("docked layout");
        Self {
            workspace: DockWorkspace::new(context, layout),
        }
    }

    fn panel(id: &str) -> DockPanel {
        let content = match id {
            "scene" => View::Text("Scene hierarchy — drag the tab header onto an edge zone".into()),
            "inspector" => View::Text("Inspector — properties for the active tab".into()),
            "timeline" => View::Text("Timeline — drop a panel here or beside it".into()),
            other => View::Text(format!("{other} panel")),
        };
        DockPanel::new(id, content)
    }

    fn panels(
        &self,
        layout: &ame_ui::docking::DockLayout,
    ) -> std::collections::HashMap<String, DockPanel> {
        layout
            .panel_ids()
            .into_iter()
            .map(|id| (id.clone(), Self::panel(&id)))
            .collect()
    }
}

impl App for DockDemo {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Docking Workspace".to_owned(),
            width: 1180.0,
            height: 760.0,
            min_width: 860.0,
            min_height: 560.0,
            ..WindowConfig::default()
        }
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        let error = self.workspace.take_error();
        let panels = self.workspace.with_layout(|layout| self.panels(layout));
        let dock_view = self.workspace.to_view(panels).expect("dock view");
        match error {
            None => dock_view,
            Some(error) => {
                View::VStack(vec![View::Text(format!("Dock error: {error}")), dock_view])
            }
        }
    }

    fn on_event(&mut self, _event: &AmeEvent) {
        // Dock drop actions are consumed inside DockWorkspace::to_view's
        // state callback; nothing else needs app-level routing here.
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run_with(DockDemo::new)
}
