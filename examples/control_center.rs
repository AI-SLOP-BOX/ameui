#![allow(clippy::items_after_test_module)]

//! A small, functional settings dashboard built only from public Ame UI APIs.

use ame_ui::{
    app::{App, State, StateContext, WindowConfig},
    event::AmeEvent,
    theme::Theme,
    view::{ButtonView, CheckboxView, StackAxis, TextFieldView, View, for_each},
};

#[derive(Clone)]
struct SettingEntry {
    id: &'static str,
    section: &'static str,
    label: &'static str,
    detail: &'static str,
    enabled: State<bool>,
}

pub struct ControlCenter {
    query: State<String>,
    selected: State<&'static str>,
    saved: State<bool>,
    dark_mode: State<bool>,
    settings: Vec<SettingEntry>,
}

impl App for ControlCenter {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame UI Control Center".to_owned(),
            width: 840.0,
            height: 620.0,
            min_width: 560.0,
            min_height: 420.0,
            ..WindowConfig::default()
        }
    }

    fn theme(&self) -> Theme {
        if self.dark_mode.get() {
            Theme::dark()
        } else {
            Theme::light()
        }
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked { action_id, .. } = event {
            eprintln!("Control center action: {action_id}");
        }
    }

    fn view(&mut self) -> View {
        let query_state = self.query.clone();
        let query = query_state.get().trim().to_lowercase();
        let selected_state = self.selected.clone();
        let selected = selected_state.get();
        let visible_settings = self
            .settings
            .iter()
            .filter(|setting| setting.section == selected)
            .filter(|setting| {
                query.is_empty()
                    || setting.label.to_lowercase().contains(&query)
                    || setting.detail.to_lowercase().contains(&query)
            })
            .cloned()
            .collect::<Vec<_>>();
        let result_count = visible_settings.len();

        let save_state = self.saved.clone();
        let save_button = ButtonView::new(if save_state.get() {
            "Saved"
        } else {
            "Save changes"
        })
        .action_id("settings.save")
        .primary()
        .on_press(move |_| save_state.set(true));

        let query_for_input = query_state.clone();
        let search_field =
            TextFieldView::new(query_state.get(), format!("Search {selected} settings"))
                .change_action_id("settings.search.changed")
                .on_change(move |value| query_for_input.set(value));

        let settings_list = if visible_settings.is_empty() {
            View::Caption(if query.is_empty() {
                "No settings in this section".to_owned()
            } else {
                format!("No settings match ‘{}’", query_state.get().trim())
            })
        } else {
            for_each(
                visible_settings,
                |setting| setting.id,
                |setting| {
                    let enabled = setting.enabled.clone();
                    let action_id = format!("setting.{}.changed", setting.id);
                    View::Card(vec![View::Stack {
                        axis: StackAxis::Vertical,
                        spacing: 5,
                        children: vec![
                            View::Checkbox(
                                CheckboxView::new(setting.label, setting.enabled.get())
                                    .action_id(action_id)
                                    .on_toggle(move |value| enabled.set(value)),
                            ),
                            View::Caption(setting.detail.to_owned()),
                        ],
                    }])
                },
            )
        };

        let selected_general = self.selected.clone();
        let selected_appearance = self.selected.clone();
        let selected_shortcuts = self.selected.clone();
        let section_button =
            |label: &'static str, action_id: &'static str, selected_state: State<&'static str>| {
                let button = ButtonView::new(label)
                    .action_id(action_id)
                    .small()
                    .on_press(move |_| selected_state.set(label));
                if selected == label {
                    button.primary().into()
                } else {
                    button.secondary().into()
                }
            };

        let mut children = vec![
            View::HStack(vec![
                View::Stack {
                    axis: StackAxis::Vertical,
                    spacing: 4,
                    children: vec![
                        View::Title("Control Center".to_owned()),
                        View::Caption("A general-purpose Ame UI example".to_owned()),
                    ],
                },
                View::Spacer,
                save_button.into(),
            ]),
            View::Card(vec![View::Stack {
                axis: StackAxis::Vertical,
                spacing: 12,
                children: vec![
                    View::Text("Workspace settings".to_owned()).font_size(20),
                    View::Caption("Choose a section or search its settings.".to_owned()),
                    search_field.into(),
                    View::HStack(vec![
                        section_button("General", "section.general", selected_general),
                        section_button("Appearance", "section.appearance", selected_appearance),
                        section_button("Shortcuts", "section.shortcuts", selected_shortcuts),
                    ]),
                    View::Text(format!("{selected} · {result_count} settings")),
                    settings_list,
                ],
            }]),
            View::Card(vec![View::Stack {
                axis: StackAxis::Vertical,
                spacing: 10,
                children: vec![
                    View::Text("Recent activity".to_owned()).font_size(18),
                    View::ScrollView {
                        height: 150,
                        follow_bottom: false,
                        scroll_to: None,
                        children: vec![for_each(
                            (1..=8).collect::<Vec<_>>(),
                            |number| *number,
                            |number| {
                                View::Card(vec![View::HStack(vec![
                                    View::Text(format!("Workspace event {number}")),
                                    View::Spacer,
                                    View::Caption("Just now".to_owned()),
                                ])])
                            },
                        )],
                    },
                ],
            }]),
        ];
        if self.saved.get() {
            children.push(View::Caption("Settings saved".to_owned()));
        }

        View::ScrollView {
            height: 720,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::HStack(vec![
                View::Spacer,
                View::MaxWidth {
                    width: 760,
                    child: Box::new(View::Stack {
                        axis: StackAxis::Vertical,
                        spacing: 18,
                        children,
                    }),
                },
                View::Spacer,
            ])],
        }
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run_with(create_app)
}

pub fn create_app(context: &StateContext) -> ControlCenter {
    let dark_mode = context.state(false);
    ControlCenter {
        query: context.state(String::new()),
        selected: context.state("General"),
        saved: context.state(false),
        dark_mode: dark_mode.clone(),
        settings: vec![
            setting(
                context,
                "sync",
                "General",
                "Sync across devices",
                "Keep preferences aligned on your other devices.",
                true,
            ),
            setting(
                context,
                "launch",
                "General",
                "Launch at login",
                "Open Control Center when you sign in.",
                false,
            ),
            setting(
                context,
                "updates",
                "General",
                "Automatic updates",
                "Install stable updates when they are ready.",
                true,
            ),
            SettingEntry {
                id: "dark_mode",
                section: "Appearance",
                label: "Dark appearance",
                detail: "Use Ame UI’s dark semantic color palette.",
                enabled: dark_mode,
            },
            setting(
                context,
                "reduce_motion",
                "Appearance",
                "Reduce motion",
                "Prefer minimal movement in animated controls.",
                false,
            ),
            setting(
                context,
                "key_hints",
                "Shortcuts",
                "Show keyboard hints",
                "Display shortcuts beside common actions.",
                true,
            ),
            setting(
                context,
                "keyboard_navigation",
                "Shortcuts",
                "Keyboard navigation",
                "Move between controls with Tab and arrow keys.",
                true,
            ),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn serialized_view(app: &mut ControlCenter) -> String {
        serde_json::to_string(&app.view().build().expect("example view builds").tree)
            .expect("tree serializes")
    }

    #[test]
    fn search_filters_real_settings_and_section_switch_changes_results() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        app.query.set("login".to_owned());
        let filtered = serialized_view(&mut app);
        assert!(filtered.contains("Launch at login"));
        assert!(!filtered.contains("Sync across devices"));

        app.query.set(String::new());
        app.selected.set("Appearance");
        let appearance = serialized_view(&mut app);
        assert!(appearance.contains("Dark appearance"));
        assert!(!appearance.contains("Launch at login"));
        assert!(appearance.contains("setting.dark_mode.changed"));
    }

    #[test]
    fn appearance_setting_updates_the_app_theme() {
        let context = StateContext::default();
        let app = create_app(&context);
        assert_eq!(app.theme(), Theme::light());
        app.dark_mode.set(true);
        assert_eq!(app.theme(), Theme::dark());
    }
}

fn setting(
    context: &StateContext,
    id: &'static str,
    section: &'static str,
    label: &'static str,
    detail: &'static str,
    enabled: bool,
) -> SettingEntry {
    SettingEntry {
        id,
        section,
        label,
        detail,
        enabled: context.state(enabled),
    }
}
