//! A small notes editor built with Ame UI's public application and view APIs.

use ame_ui::{
    app::{App, State, StateContext, WindowConfig},
    event::AmeEvent,
    theme::Theme,
    view::{ButtonView, CheckboxView, StackAxis, TextAreaView, TextFieldView, View, for_each},
};

#[derive(Clone)]
struct Note {
    id: u64,
    title: State<String>,
    body: State<String>,
}

impl PartialEq for Note {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.title.get() == other.title.get()
            && self.body.get() == other.body.get()
    }
}

pub struct NotesApp {
    notes: State<Vec<Note>>,
    selected: State<Option<u64>>,
    query: State<String>,
    next_id: State<u64>,
    dark_mode: State<bool>,
    saved: State<bool>,
    compact_layout: State<bool>,
    context: StateContext,
}

impl App for NotesApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Notes".to_owned(),
            width: 1040.0,
            height: 720.0,
            min_width: 680.0,
            min_height: 480.0,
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
        if let AmeEvent::Resized { width, .. } = event {
            self.compact_layout.set(*width < 840);
        }
    }

    fn view(&mut self) -> View {
        let compact = self.compact_layout.get();
        let notes = self.notes.get();
        let query = self.query.get().trim().to_lowercase();
        let selected_id = self.selected.get();
        let selected_note = notes
            .iter()
            .find(|note| Some(note.id) == selected_id)
            .cloned();
        let dark_mode = self.dark_mode.clone();
        let appearance = View::Checkbox(
            CheckboxView::new("Dark appearance", self.dark_mode.get())
                .action_id("appearance.dark_mode.changed")
                .on_toggle(move |enabled| dark_mode.set(enabled)),
        );

        let workspace = View::If {
            condition: compact,
            then_view: Box::new(View::Stack {
                axis: StackAxis::Vertical,
                spacing: 14,
                children: vec![
                    build_editor(
                        selected_note.clone(),
                        self.notes.clone(),
                        self.selected.clone(),
                        self.saved.clone(),
                        true,
                    ),
                    build_library(
                        notes.clone(),
                        query.clone(),
                        self.query.clone(),
                        self.notes.clone(),
                        self.selected.clone(),
                        self.next_id.clone(),
                        self.context.clone(),
                        self.saved.clone(),
                        true,
                    ),
                ],
            }),
            else_view: Some(Box::new(View::HStack(vec![
                View::Frame {
                    width: Some(280),
                    height: None,
                    animation: None,
                    child: Box::new(build_library(
                        notes.clone(),
                        query.clone(),
                        self.query.clone(),
                        self.notes.clone(),
                        self.selected.clone(),
                        self.next_id.clone(),
                        self.context.clone(),
                        self.saved.clone(),
                        false,
                    )),
                },
                View::Spacer,
                View::Frame {
                    width: Some(640),
                    height: None,
                    animation: None,
                    child: Box::new(build_editor(
                        selected_note,
                        self.notes.clone(),
                        self.selected.clone(),
                        self.saved.clone(),
                        false,
                    )),
                },
            ]))),
        };

        View::ScrollView {
            height: 900,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::HStack(vec![
                View::Spacer,
                View::MaxWidth {
                    width: 1120,
                    child: Box::new(View::Stack {
                        axis: StackAxis::Vertical,
                        spacing: 16,
                        children: vec![
                            View::HStack(vec![
                                View::Stack {
                                    axis: StackAxis::Vertical,
                                    spacing: 3,
                                    children: vec![
                                        View::Title("Notes".to_owned()),
                                        View::Caption(format!("{} notes", notes.len())),
                                    ],
                                },
                                View::Spacer,
                                appearance,
                            ]),
                            workspace,
                        ],
                    }),
                },
                View::Spacer,
            ])],
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_library(
    notes: Vec<Note>,
    query: String,
    query_state: State<String>,
    notes_state: State<Vec<Note>>,
    selected_state: State<Option<u64>>,
    next_id: State<u64>,
    context: StateContext,
    saved: State<bool>,
    compact: bool,
) -> View {
    let visible_notes = notes
        .iter()
        .filter(|note| {
            query.is_empty()
                || note.title.get().to_lowercase().contains(&query)
                || note.body.get().to_lowercase().contains(&query)
        })
        .cloned()
        .collect::<Vec<_>>();
    let query_text = query_state.get().trim().to_owned();
    let create_selection = selected_state.clone();
    let new_note = ButtonView::new("New note")
        .small()
        .primary()
        .on_press(move |_| {
            let id = next_id.get();
            next_id.set(id + 1);
            let note = Note {
                id,
                title: context.state("Untitled".to_owned()),
                body: context.state(String::new()),
            };
            notes_state.update(|notes| notes.insert(0, note));
            create_selection.set(Some(id));
            saved.set(true);
        });
    let search_state = query_state.clone();
    let search = TextFieldView::new(query_state.get(), "Search notes")
        .change_action_id("notes.search.changed")
        .on_change(move |value| search_state.set(value));
    let row_selection = selected_state.clone();
    let selected_rows = selected_state;
    let rows = if visible_notes.is_empty() {
        View::Caption(if query_text.is_empty() {
            "No notes yet. Create one to get started.".to_owned()
        } else {
            "No notes match your search.".to_owned()
        })
    } else {
        for_each(
            visible_notes,
            |note| note.id,
            move |note| {
                let note_id = note.id;
                let title = note.title.get();
                let preview = note
                    .body
                    .get()
                    .lines()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or("No additional text")
                    .chars()
                    .take(72)
                    .collect::<String>();
                let selected = selected_rows.get() == Some(note_id);
                let selection = row_selection.clone();
                let button = ButtonView::new(title).on_press(move |_| selection.set(Some(note_id)));
                let button = if selected {
                    button.primary()
                } else {
                    button.secondary()
                };
                View::Stack {
                    axis: StackAxis::Vertical,
                    spacing: 4,
                    children: vec![button.into(), View::Caption(preview)],
                }
            },
        )
    };
    let row_content = if compact {
        rows
    } else {
        View::ScrollView {
            height: 520,
            follow_bottom: false,
            scroll_to: None,
            children: vec![rows],
        }
    };
    View::Card(vec![View::Stack {
        axis: StackAxis::Vertical,
        spacing: 10,
        children: vec![
            View::HStack(vec![
                View::Text("Library".to_owned()).font_size(18),
                View::Spacer,
                new_note.into(),
            ]),
            search.into(),
            View::Text(format!("{} results", visible_count(&notes, &query))).font_size(13),
            row_content,
        ],
    }])
}

fn build_editor(
    selected_note: Option<Note>,
    notes: State<Vec<Note>>,
    selected: State<Option<u64>>,
    saved: State<bool>,
    compact: bool,
) -> View {
    let Some(note) = selected_note else {
        return View::Card(vec![View::Stack {
            axis: StackAxis::Vertical,
            spacing: 10,
            children: vec![
                View::Text("Your notes, together".to_owned()).font_size(24),
                View::Caption("Select a note or create a new one.".to_owned()),
            ],
        }]);
    };
    let note_id = note.id;
    let title_state = note.title.clone();
    let title_saved = saved.clone();
    let title = TextFieldView::new(note.title.get(), "Note title")
        .change_action_id("note.title.changed")
        .on_change(move |value| {
            title_state.set(value);
            title_saved.set(false);
        });
    let body_state = note.body.clone();
    let body_saved = saved.clone();
    let body = TextAreaView::new(note.body.get(), "Write a note…")
        .height(if compact { 220 } else { 360 })
        .change_action_id("note.body.changed")
        .submit_action_id("note.body.submit")
        .on_change(move |value| {
            body_state.set(value);
            body_saved.set(false);
        })
        .on_submit({
            let saved = saved.clone();
            move || saved.set(true)
        });
    let delete_saved = saved.clone();
    let delete = ButtonView::new("Delete")
        .small()
        .destructive()
        .on_press(move |_| {
            notes.update(|notes| notes.retain(|item| item.id != note_id));
            selected.set(notes.get().first().map(|item| item.id));
            delete_saved.set(true);
        });
    let title_text = note.title.get();
    View::Card(vec![View::Stack {
        axis: StackAxis::Vertical,
        spacing: 14,
        children: vec![
            View::HStack(vec![
                View::Text(if title_text.is_empty() {
                    "Untitled note".to_owned()
                } else {
                    title_text
                })
                .font_size(22),
                View::Spacer,
                delete.into(),
            ]),
            title.into(),
            body.into(),
            View::Caption(if saved.get() {
                "Changes held in this session".to_owned()
            } else {
                "Editing…  ·  ⌘Z to undo".to_owned()
            }),
        ],
    }])
}

pub fn create_app(context: &StateContext) -> NotesApp {
    let notes = vec![
        Note {
            id: 1,
            title: context.state("Welcome to Ame Notes".to_owned()),
            body: context.state(
                "A focused space for thoughts and plans.\n\nTry searching, editing this note, or creating a new one.\n\nTextArea supports multiline editing, clipboard shortcuts, and undo.".to_owned(),
            ),
        },
        Note {
            id: 2,
            title: context.state("Ideas for later".to_owned()),
            body: context.state("Collect small ideas here before they disappear.".to_owned()),
        },
    ];
    NotesApp {
        notes: context.state(notes),
        selected: context.state(Some(1)),
        query: context.state(String::new()),
        next_id: context.state(3),
        dark_mode: context.state(false),
        saved: context.state(true),
        compact_layout: context.state(false),
        context: context.clone(),
    }
}

fn visible_count(notes: &[Note], query: &str) -> usize {
    notes
        .iter()
        .filter(|note| {
            query.is_empty()
                || note.title.get().to_lowercase().contains(query)
                || note.body.get().to_lowercase().contains(query)
        })
        .count()
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run_with(create_app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::{PressEvent, ViewKind};

    fn collect_nodes<'a>(
        node: &'a ame_ui::view::ViewNode,
        nodes: &mut Vec<&'a ame_ui::view::ViewNode>,
    ) {
        nodes.push(node);
        for child in &node.children {
            collect_nodes(child, nodes);
        }
    }

    #[test]
    fn notes_example_builds_searchable_multiline_editor_tree() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let built = app.view().build().expect("Notes tree builds");
        let mut nodes = Vec::new();
        collect_nodes(&built.tree.root, &mut nodes);
        assert!(
            nodes
                .iter()
                .any(|node| matches!(node.kind, ViewKind::TextArea { .. }))
        );
        assert!(nodes.iter().any(|node| matches!(
            &node.kind,
            ViewKind::TextField { placeholder, .. } if placeholder == "Search notes"
        )));
        assert_eq!(app.window_config().min_width, 680.0);
        assert_eq!(app.theme(), Theme::light());
        app.on_event(&AmeEvent::Resized {
            width: 680,
            height: 480,
        });
        assert!(app.compact_layout.get());
    }

    #[test]
    fn note_search_filters_title_and_body_and_dark_theme_is_app_wide() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        app.query.set("thoughts".to_owned());
        let tree = app.view().build().expect("filtered tree builds").tree;
        let serialized = serde_json::to_string(&tree).unwrap();
        assert!(serialized.contains("Welcome to Ame Notes"));
        assert!(!serialized.contains("Ideas for later"));
        assert!(
            app.notes
                .get()
                .iter()
                .any(|note| note.body.get().contains("thoughts"))
        );
        app.dark_mode.set(true);
        assert_eq!(app.theme(), Theme::dark());
    }

    #[test]
    fn note_actions_create_select_and_delete_notes() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let mut built = app.view().build().expect("initial tree builds");
        let mut nodes = Vec::new();
        collect_nodes(&built.tree.root, &mut nodes);
        let second_note_id = nodes
            .iter()
            .find_map(|node| match &node.kind {
                ViewKind::Button { label, .. } if label == "Ideas for later" => Some(node.id),
                _ => None,
            })
            .expect("second note can be selected");
        assert!(
            built
                .actions
                .invoke(second_note_id, PressEvent { x: 0.0, y: 0.0 })
        );
        assert_eq!(app.selected.get(), Some(2));

        drop(nodes);
        drop(built);
        let mut built = app.view().build().expect("selected note tree builds");
        let mut nodes = Vec::new();
        collect_nodes(&built.tree.root, &mut nodes);
        let create_id = nodes
            .iter()
            .find_map(|node| match &node.kind {
                ViewKind::Button { label, .. } if label == "New note" => Some(node.id),
                _ => None,
            })
            .expect("new note button exists");
        assert!(
            built
                .actions
                .invoke(create_id, PressEvent { x: 0.0, y: 0.0 })
        );
        assert_eq!(app.notes.get().len(), 3);
        assert_eq!(app.selected.get(), Some(3));

        drop(nodes);
        drop(built);
        let mut built = app.view().build().expect("new note tree builds");
        let mut nodes = Vec::new();
        collect_nodes(&built.tree.root, &mut nodes);
        let delete_id = nodes
            .iter()
            .find_map(|node| match &node.kind {
                ViewKind::Button { label, .. } if label == "Delete" => Some(node.id),
                _ => None,
            })
            .expect("delete button exists for selected note");
        assert!(
            built
                .actions
                .invoke(delete_id, PressEvent { x: 0.0, y: 0.0 })
        );
        assert_eq!(app.notes.get().len(), 2);
        assert_eq!(app.selected.get(), Some(1));
    }

    #[test]
    fn note_title_and_body_callbacks_update_the_selected_note() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let note = app.notes.get()[0].clone();
        let mut built = app.view().build().expect("Notes tree builds");
        let mut nodes = Vec::new();
        collect_nodes(&built.tree.root, &mut nodes);
        let title_id = nodes
            .iter()
            .find_map(|node| match &node.kind {
                ViewKind::TextField {
                    change_action_id: Some(action_id),
                    ..
                } if action_id == "note.title.changed" => Some(node.id),
                _ => None,
            })
            .expect("note title input exists");
        let body_id = nodes
            .iter()
            .find_map(|node| match &node.kind {
                ViewKind::TextArea {
                    change_action_id: Some(action_id),
                    ..
                } if action_id == "note.body.changed" => Some(node.id),
                _ => None,
            })
            .expect("note body editor exists");
        assert!(
            built
                .actions
                .invoke_text_change(title_id, "Updated title".to_owned())
        );
        assert!(
            built
                .actions
                .invoke_text_change(body_id, "Updated body\nSecond line".to_owned())
        );
        assert_eq!(note.title.get(), "Updated title");
        assert_eq!(note.body.get(), "Updated body\nSecond line");
    }
}
