//! A small desktop app demonstrating browser-like navigation history.

use ame_ui::{
    app::{App, State, StateContext, WindowConfig},
    navigation::NavigationStack,
    theme::Theme,
    view::{ButtonView, StableKey, StackAxis, View},
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Route {
    Home,
    Projects,
    Project(String),
    Settings,
}

impl Route {
    fn title(&self) -> String {
        match self {
            Self::Home => "Home".to_owned(),
            Self::Projects => "Projects".to_owned(),
            Self::Project(name) => format!("Project: {name}"),
            Self::Settings => "Settings".to_owned(),
        }
    }
}

impl NavigationDemo {
    fn page_view(&self, history: &NavigationStack<Route>, route_index: usize) -> View {
        let route = &history.routes()[route_index];
        let mut breadcrumbs = Vec::new();
        for (index, route) in history.routes()[..=route_index].iter().enumerate() {
            if index > 0 {
                breadcrumbs.push(View::Caption("/".to_owned()));
            }
            let history = self.history.clone();
            breadcrumbs.push(View::Button(
                ButtonView::new(route.title())
                    .small()
                    .secondary()
                    .action_id(format!("navigation.breadcrumb.{index}"))
                    .on_press(move |_| {
                        history.update(|stack| {
                            stack.pop_to(index);
                        });
                    }),
            ));
        }

        let mut actions = vec![
            View::Button(
                ButtonView::new("Back")
                    .secondary()
                    .disabled(route_index == 0)
                    .action_id("navigation.back")
                    .on_press({
                        let history = self.history.clone();
                        move |_| {
                            history.update(|stack| {
                                stack.back();
                            });
                        }
                    }),
            ),
            View::Button(
                ButtonView::new("Forward")
                    .secondary()
                    .disabled(route_index + 1 >= history.history_len())
                    .action_id("navigation.forward")
                    .on_press({
                        let history = self.history.clone();
                        move |_| {
                            history.update(|stack| {
                                stack.forward();
                            });
                        }
                    }),
            ),
        ];

        match route {
            Route::Home => {
                let history = self.history.clone();
                actions.push(View::Button(
                    ButtonView::new("Browse projects")
                        .action_id("navigation.open_projects")
                        .on_press(move |_| {
                            history.update(|stack| stack.push(Route::Projects));
                        }),
                ));
            }
            Route::Projects => {
                for project in ["AmeUI", "Kagari"] {
                    let history = self.history.clone();
                    let project = project.to_owned();
                    actions.push(View::Button(
                        ButtonView::new(format!("Open {project}"))
                            .action_id(format!("navigation.open_project.{project}"))
                            .on_press(move |_| {
                                history.update(|stack| stack.push(Route::Project(project.clone())));
                            }),
                    ));
                }
                let history = self.history.clone();
                actions.push(View::Button(
                    ButtonView::new("Settings")
                        .secondary()
                        .action_id("navigation.open_settings")
                        .on_press(move |_| history.update(|stack| stack.push(Route::Settings))),
                ));
            }
            Route::Project(_) | Route::Settings => {}
        }

        View::Stack {
            axis: StackAxis::Vertical,
            spacing: 18,
            children: vec![
                View::Title("Navigation history".to_owned()),
                View::Caption(
                    "Pages cross-fade while keeping their keyed layout slots.".to_owned(),
                ),
                View::HStack(breadcrumbs),
                View::Title(route.title()),
                View::Wrap {
                    item_spacing: 8,
                    line_spacing: 8,
                    children: actions,
                },
            ],
        }
    }

    fn transition_view(&mut self) -> View {
        let history = self.history.get();
        let current_index = history.current_index();
        let easing = ame_ui::view::Easing::EaseOut;
        let mut pages = Vec::new();
        if let Some(outgoing_index) = history
            .transition_from_index()
            .filter(|index| *index != current_index)
        {
            pages.push((
                StableKey::from(
                    history
                        .entry_identity(outgoing_index)
                        .expect("outgoing history entry has an identity"),
                ),
                self.page_view(&history, outgoing_index)
                    .navigation_page(false, 0, 240, easing),
            ));
        }
        pages.push((
            StableKey::from(
                history
                    .entry_identity(current_index)
                    .expect("current history entry has an identity"),
            ),
            self.page_view(&history, current_index)
                .navigation_page(true, 0, 240, easing),
        ));
        View::keyed_zstack(pages)
    }
}

struct NavigationDemo {
    history: State<NavigationStack<Route>>,
}

impl App for NavigationDemo {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Navigation Demo".to_owned(),
            width: 760.0,
            height: 520.0,
            min_width: 520.0,
            min_height: 360.0,
            ..WindowConfig::default()
        }
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        self.transition_view()
    }
}

fn create_app(context: &StateContext) -> NavigationDemo {
    NavigationDemo {
        history: context.state(NavigationStack::new(Route::Home)),
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run_with(create_app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::{
        app::Viewport,
        testing::UiTestHarness,
        view::{PressEvent, ViewKind},
    };

    fn find_button_id(
        node: &ame_ui::view::ViewNode,
        action_id: &str,
    ) -> Option<ame_ui::view::ViewId> {
        if let ViewKind::Button {
            action_id: Some(candidate),
            ..
        } = &node.kind
            && candidate == action_id
        {
            return Some(node.id);
        }
        node.children
            .iter()
            .find_map(|child| find_button_id(child, action_id))
    }

    fn invoke_action(app: &mut NavigationDemo, action_id: &str) {
        let mut built = app.view().build().expect("navigation view builds");
        let button_id = find_button_id(&built.tree.root, action_id)
            .unwrap_or_else(|| panic!("button action `{action_id}` exists"));
        assert!(
            built
                .actions
                .invoke(button_id, PressEvent { x: 0.0, y: 0.0 })
        );
    }

    #[test]
    fn example_buttons_drive_routes_and_discard_forward_history() {
        let context = StateContext::default();
        let mut app = create_app(&context);

        invoke_action(&mut app, "navigation.open_projects");
        invoke_action(&mut app, "navigation.open_project.AmeUI");
        assert_eq!(
            app.history.get().current(),
            &Route::Project("AmeUI".to_owned())
        );

        invoke_action(&mut app, "navigation.back");
        assert_eq!(app.history.get().current(), &Route::Projects);
        invoke_action(&mut app, "navigation.open_settings");

        let history = app.history.get();
        assert_eq!(history.current(), &Route::Settings);
        assert!(!history.can_go_forward());
        assert_eq!(
            history.breadcrumbs(),
            &[Route::Home, Route::Projects, Route::Settings]
        );
    }

    #[test]
    fn example_keeps_keyed_outgoing_page_and_fades_in_incoming_page() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let first = app.view().build().expect("initial page builds").tree;
        // keyed_zstack wraps each page in a ForEach slot; the keyed page node
        // inside it carries the stable history identity and the fade wrapper.
        let home_page = &first.root.children[0].children[0];
        let home_identity = home_page.identity.clone();
        assert!(matches!(
            home_page.kind,
            ViewKind::Opacity {
                opacity,
                animation: Some(_),
            } if opacity == 1.0
        ));
        invoke_action(&mut app, "navigation.open_projects");

        let pushed = app.view().build().expect("transition pages build").tree;
        assert_eq!(pushed.root.children.len(), 2);
        let outgoing = &pushed.root.children[0].children[0];
        let incoming = &pushed.root.children[1].children[0];
        assert_eq!(outgoing.identity, home_identity);
        assert!(matches!(
            outgoing.kind,
            ViewKind::Opacity {
                opacity,
                animation: Some(ref spec),
            } if opacity == 0.0 && spec.duration_ms == 240
        ));
        assert!(matches!(
            incoming.kind,
            ViewKind::Opacity {
                opacity,
                animation: Some(_),
            } if opacity == 1.0
        ));

        invoke_action(&mut app, "navigation.back");
        let popped = app.view().build().expect("back transition builds").tree;
        assert_eq!(popped.root.children.len(), 2);
        assert!(matches!(
            popped.root.children[0].children[0].kind,
            ViewKind::Opacity { opacity, .. } if opacity == 0.0
        ));
        assert!(matches!(
            popped.root.children[1].children[0].kind,
            ViewKind::Opacity { opacity, .. } if opacity == 1.0
        ));
    }

    #[test]
    fn example_transition_pages_fade_at_any_viewport_width() {
        let context = StateContext::default();
        let app = create_app(&context);
        app.history.update(|history| history.push(Route::Projects));
        let mut harness = UiTestHarness::new(
            app,
            Viewport {
                width: 520,
                height: 520,
            },
        )
        .expect("viewport-aware app builds in the headless harness");

        for width in [520, 1_280] {
            if width != 520 {
                harness
                    .resize(Viewport { width, height: 520 })
                    .expect("resized navigation transition rebuilds");
            }
            let tree = harness.tree();
            assert_eq!(tree.root.children.len(), 2);
            assert!(matches!(
                tree.root.children[0].children[0].kind,
                ViewKind::Opacity { opacity, .. } if opacity == 0.0
            ));
            assert!(matches!(
                tree.root.children[1].children[0].kind,
                ViewKind::Opacity { opacity, .. } if opacity == 1.0
            ));
        }
    }

    #[test]
    fn repeated_route_values_keep_unique_transition_page_keys() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        app.history.update(|history| history.push(Route::Home));

        let tree = app
            .view()
            .build()
            .expect("equal route values remain separate transition pages")
            .tree;

        assert_eq!(tree.root.children.len(), 2);
        assert_ne!(
            tree.root.children[0].identity,
            tree.root.children[1].identity
        );
        tree.validate()
            .expect("transition tree has unique stable keys");
    }
}
