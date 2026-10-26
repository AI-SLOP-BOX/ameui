//! Integrated desktop proof: `.ame` owns the screen; Rust owns catalog rules.

use std::collections::BTreeMap;

use ame_ui::{
    app::{self, App, WindowConfig},
    event::{ActionValue, AmeEvent},
    lang::{AmeRuntime, HostAction, Value, compile},
    theme::Theme,
    view::{NodePathSegment, StableKey, ViewTree},
};

#[derive(Clone)]
struct CatalogItem {
    id: i64,
    name: String,
    group: String,
    summary: String,
    enabled: bool,
}

pub struct WorkspaceCatalog {
    ui: AmeRuntime,
    catalog: Vec<CatalogItem>,
    query: String,
    group_filter: Option<&'static str>,
    selected: Option<i64>,
    dark: bool,
}

impl WorkspaceCatalog {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut app = Self {
            ui: compile(
                "workspace_catalog.ame",
                include_str!("workspace_catalog.ame"),
            )?,
            catalog: demo_catalog(),
            query: String::new(),
            group_filter: None,
            selected: Some(1),
            dark: false,
        };
        app.refresh_bindings()?;
        Ok(app)
    }

    fn refresh_bindings(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let query = self.query.trim().to_lowercase();
        let visible = self
            .catalog
            .iter()
            .filter(|item| self.group_filter.is_none_or(|group| item.group == group))
            .filter(|item| {
                query.is_empty()
                    || item.name.to_lowercase().contains(&query)
                    || item.summary.to_lowercase().contains(&query)
            })
            .map(|item| {
                let mut fields = BTreeMap::new();
                fields.insert("id".to_owned(), Value::Int(item.id));
                fields.insert("name".to_owned(), Value::String(item.name.clone()));
                fields.insert("group".to_owned(), Value::String(item.group.clone()));
                fields.insert("summary".to_owned(), Value::String(item.summary.clone()));
                fields.insert("enabled".to_owned(), Value::Bool(item.enabled));
                fields.insert(
                    "selected".to_owned(),
                    Value::Bool(self.selected == Some(item.id)),
                );
                Value::Record(fields)
            })
            .collect();
        self.ui.set_binding("items", Value::List(visible))?;

        let selected = self
            .selected
            .and_then(|id| self.catalog.iter().find(|item| item.id == id));
        self.ui.set_binding(
            "selected_name",
            Value::String(
                selected
                    .map_or("Choose an item", |item| &item.name)
                    .to_owned(),
            ),
        )?;
        self.ui.set_binding(
            "selected_group",
            Value::String(
                selected
                    .map_or("WORKSPACE", |item| &item.group)
                    .to_uppercase(),
            ),
        )?;
        self.ui.set_binding(
            "selected_summary",
            Value::String(
                selected
                    .map_or(
                        "Select an item to inspect its details and settings.",
                        |item| &item.summary,
                    )
                    .to_owned(),
            ),
        )?;
        self.ui.set_binding(
            "summary_edit",
            Value::String(selected.map_or("", |item| item.summary.as_str()).to_owned()),
        )?;
        self.ui.set_binding(
            "selected_enabled",
            Value::Bool(selected.is_some_and(|item| item.enabled)),
        )?;
        Ok(())
    }

    fn handle_action(&mut self, action: HostAction) -> Result<(), Box<dyn std::error::Error>> {
        let target_id = integer_key(&action);
        match (action.name.as_str(), action.value) {
            ("search_changed", Some(ActionValue::Text(query))) => self.query = query,
            ("show_all", _) => self.group_filter = None,
            ("show_design", _) => self.group_filter = Some("Design"),
            ("show_development", _) => self.group_filter = Some("Development"),
            ("choose_item", _) => {
                if let Some(id) = target_id {
                    self.selected = Some(id);
                }
            }
            ("enabled_changed", Some(ActionValue::Checked(enabled))) => {
                if let Some(id) = self.selected
                    && let Some(item) = self.catalog.iter_mut().find(|item| item.id == id)
                {
                    item.enabled = enabled;
                }
            }
            ("summary_changed", Some(ActionValue::Text(summary))) => {
                if let Some(id) = self.selected
                    && let Some(item) = self.catalog.iter_mut().find(|item| item.id == id)
                {
                    item.summary = summary;
                }
            }
            ("refresh", _) => {}
            _ => {}
        }
        self.refresh_bindings()
    }
}

impl App for WorkspaceCatalog {
    fn theme(&self) -> Theme {
        if self.dark {
            Theme::dark()
        } else {
            Theme::light()
        }
    }

    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(
            self.ui
                .view_tree()
                .expect("checked Ame source remains valid"),
        )
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::Resized { width, .. } = event
            && let Err(error) = self.ui.set_binding("compact", Value::Bool(*width < 760))
        {
            eprintln!("catalog responsive layout failed: {error}");
        }
        if let AmeEvent::ActionInvoked { action_id, .. } = event
            && action_id == "toggle_theme"
        {
            self.dark = !self.dark;
            return;
        }
        App::on_event(&mut self.ui, event);
        while let Some(action) = self.ui.take_pending_event() {
            if let Err(error) = self.handle_action(action) {
                eprintln!("catalog action failed: {error}");
            }
        }
    }
}

fn integer_key(action: &HostAction) -> Option<i64> {
    action.target.as_ref()?.segments.iter().find_map(|segment| {
        if let NodePathSegment::Key(StableKey::Integer(id)) = segment {
            Some(*id)
        } else {
            None
        }
    })
}

fn demo_catalog() -> Vec<CatalogItem> {
    (1..=600)
        .map(|id| {
            let (group, topic) = if id % 2 == 0 {
                (
                    "Design",
                    ["Color", "Typography", "Spacing", "Components"][id as usize % 4],
                )
            } else {
                (
                    "Development",
                    ["Build", "Editor", "Runtime", "Integration"][id as usize % 4],
                )
            };
            CatalogItem {
                id,
                name: format!("{topic} workspace {id:03}"),
                group: group.to_owned(),
                summary: format!("{topic} preferences and shared workspace behavior."),
                enabled: id % 5 != 0,
            }
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(WorkspaceCatalog::new()?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ame_screen_and_host_model_work_as_one_large_catalog() {
        let mut app = WorkspaceCatalog::new().unwrap();
        assert_eq!(app.catalog.len(), 600);
        assert!(app.ui.view_tree().unwrap().root.children.len() > 0);

        app.handle_action(HostAction {
            name: "show_design".to_owned(),
            value: None,
            target: None,
        })
        .unwrap();
        let Value::List(visible) = app.ui.state("items").unwrap() else {
            panic!("the .ame catalog binding remains a typed list")
        };
        assert_eq!(visible.len(), 300);

        app.handle_action(HostAction {
            name: "search_changed".to_owned(),
            value: Some(ActionValue::Text("Typography".to_owned())),
            target: None,
        })
        .unwrap();
        let Value::List(visible) = app.ui.state("items").unwrap() else {
            panic!("the .ame catalog binding remains a typed list")
        };
        assert!(visible.iter().all(|item| {
            matches!(item, Value::Record(fields) if matches!(fields.get("name"), Some(Value::String(name)) if name.contains("Typography")))
        }));
    }

    #[test]
    fn keyed_row_action_selects_the_host_record_by_stable_identity() {
        let mut app = WorkspaceCatalog::new().unwrap();
        app.handle_action(HostAction {
            name: "choose_item".to_owned(),
            value: None,
            target: Some(ame_ui::view::NodePath {
                segments: vec![NodePathSegment::Key(StableKey::Integer(137))],
            }),
        })
        .unwrap();
        assert_eq!(app.selected, Some(137));
        assert!(
            matches!(app.ui.state("selected_name"), Some(Value::String(name)) if name.contains("137"))
        );
        let Value::List(visible) = app.ui.state("items").unwrap() else {
            panic!("the list row selection is represented by typed records")
        };
        assert!(visible.iter().any(|item| {
            matches!(item, Value::Record(fields)
                if fields.get("id") == Some(&Value::Int(137))
                    && fields.get("selected") == Some(&Value::Bool(true)))
        }));
        assert!(visible.iter().any(|item| {
            matches!(item, Value::Record(fields)
                if fields.get("id") == Some(&Value::Int(1))
                    && fields.get("selected") == Some(&Value::Bool(false)))
        }));

        app.handle_action(HostAction {
            name: "summary_changed".to_owned(),
            value: Some(ActionValue::Text("Updated from the shared UI".to_owned())),
            target: None,
        })
        .unwrap();
        assert_eq!(
            app.catalog
                .iter()
                .find(|item| item.id == 137)
                .unwrap()
                .summary,
            "Updated from the shared UI"
        );

        app.handle_action(HostAction {
            name: "enabled_changed".to_owned(),
            value: Some(ActionValue::Checked(false)),
            target: None,
        })
        .unwrap();
        assert!(
            !app.catalog
                .iter()
                .find(|item| item.id == 137)
                .unwrap()
                .enabled
        );
    }

    #[test]
    fn narrow_window_selects_the_stacked_ame_composition() {
        let mut app = WorkspaceCatalog::new().unwrap();
        app.on_event(&AmeEvent::Resized {
            width: 600,
            height: 440,
        });
        assert_eq!(app.ui.state("compact"), Some(&Value::Bool(true)));

        app.on_event(&AmeEvent::Resized {
            width: 980,
            height: 680,
        });
        assert_eq!(app.ui.state("compact"), Some(&Value::Bool(false)));
    }
}
