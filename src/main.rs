use ame_ui::{
    app::{self, App, State, WindowConfig},
    event::AmeEvent,
    view::View,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    thread::JoinHandle,
};

#[cfg(unix)]
use std::fs::File;

static NEXT_SAVE_TEMP_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Todo {
    id: u64,
    title: String,
    completed: bool,
    #[serde(default)]
    important: bool,
    #[serde(default)]
    due_date: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum TodoFilter {
    #[default]
    All,
    Active,
    Important,
    Completed,
}

impl TodoFilter {
    fn matches(self, todo: &Todo) -> bool {
        match self {
            Self::All => true,
            Self::Active => !todo.completed,
            Self::Important => todo.important && !todo.completed,
            Self::Completed => todo.completed,
        }
    }
}

struct TodoApp {
    draft: State<String>,
    todos: State<Vec<Todo>>,
    next_id: State<u64>,
    filter: State<TodoFilter>,
    search: State<String>,
    undo_history: State<TodoHistory>,
    editing_id: State<Option<u64>>,
    window_width: u32,
    window_height: u32,
    writer: SaveWriter,
}

/// Use the framework's budgeted, transactional history instead of a local
/// reimplementation. `State<T>` stays the reactive handle; the history value
/// is a plain `T` clone inside it.
type TodoHistory = ame_ui::undo::UndoHistory<Vec<Todo>>;

#[derive(Default)]
struct PendingSave {
    todos: Option<Vec<Todo>>,
    shutting_down: bool,
}

#[derive(Clone)]
struct SaveHandle {
    shared: Arc<(Mutex<PendingSave>, Condvar)>,
}

impl SaveHandle {
    fn save(&self, todos: Vec<Todo>) {
        let (lock, ready) = &*self.shared;
        if let Ok(mut pending) = lock.lock()
            && !pending.shutting_down
        {
            // Keep only the newest snapshot while the disk worker is busy.
            pending.todos = Some(todos);
            ready.notify_one();
        }
    }
}

struct SaveWriter {
    handle: SaveHandle,
    worker: Option<JoinHandle<()>>,
}

impl SaveWriter {
    fn new(path: PathBuf) -> Self {
        let shared = Arc::new((Mutex::new(PendingSave::default()), Condvar::new()));
        let worker_shared = Arc::clone(&shared);
        let worker = std::thread::spawn(move || {
            loop {
                let (lock, ready) = &*worker_shared;
                let Ok(mut pending) = lock.lock() else {
                    break;
                };
                while pending.todos.is_none() && !pending.shutting_down {
                    let Ok(next) = ready.wait(pending) else {
                        return;
                    };
                    pending = next;
                }
                let Some(todos) = pending.todos.take() else {
                    break;
                };
                drop(pending);
                save_todos(&path, &todos);
            }
            // Ensure any snapshot queued concurrently with shutdown is flushed
            if let Ok(mut pending) = worker_shared.0.lock()
                && let Some(todos) = pending.todos.take()
            {
                save_todos(&path, &todos);
            }
        });
        Self {
            handle: SaveHandle { shared },
            worker: Some(worker),
        }
    }

    fn handle(&self) -> SaveHandle {
        self.handle.clone()
    }
}

impl Drop for SaveWriter {
    fn drop(&mut self) {
        let (lock, ready) = &*self.handle.shared;
        if let Ok(mut pending) = lock.lock() {
            pending.shutting_down = true;
            ready.notify_one();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl App for TodoApp {
    fn theme(&self) -> ame_ui::Theme {
        use ame_ui::app::peniko::Color;
        let mut theme = ame_ui::Theme::light();
        theme.background = Color::from_rgb8(15, 23, 42);
        theme.surface = Color::from_rgb8(30, 41, 59);
        theme.surface_border = Color::from_rgb8(51, 65, 85);
        theme.text = Color::from_rgb8(248, 250, 252);
        theme.secondary_text = Color::from_rgb8(148, 163, 184);
        theme.placeholder_text = Color::from_rgb8(100, 116, 139);
        theme.accent = Color::from_rgb8(99, 102, 241);
        theme.accent_hover = Color::from_rgb8(79, 70, 229);
        theme.accent_text = Color::from_rgb8(255, 255, 255);
        theme.secondary_button = Color::from_rgb8(51, 65, 85);
        theme.secondary_button_hover = Color::from_rgb8(71, 85, 105);
        theme.secondary_button_text = Color::from_rgb8(226, 232, 240);
        theme.destructive_button = Color::from_rgb8(76, 37, 48);
        theme.destructive_button_hover = Color::from_rgb8(127, 29, 29);
        theme.destructive_text = Color::from_rgb8(253, 164, 175);
        theme.input_background = Color::from_rgb8(15, 23, 42);
        theme.input_border = Color::from_rgb8(51, 65, 85);
        theme.selection = Color::from_rgba8(99, 102, 241, 88);
        theme.focus_ring = Color::from_rgb8(129, 140, 248);
        theme
    }

    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Reminders".to_owned(),
            width: 760.0,
            height: 540.0,
            min_width: 560.0,
            min_height: 500.0,
            ..WindowConfig::default()
        }
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::Resized { width, height } = event {
            self.window_width = *width;
            self.window_height = *height;
        }
    }

    fn view(&mut self) -> View {
        let todos = self.todos.get();
        let active_count = todos.iter().filter(|todo| !todo.completed).count();
        let completed_count = todos.len() - active_count;
        let important_count = todos
            .iter()
            .filter(|todo| todo.important && !todo.completed)
            .count();
        let filter = self.filter.get();
        let content_height = self.window_height.saturating_sub(32).max(240);
        let list_height = content_height.saturating_sub(460).max(96);
        let search_width = self.window_width.saturating_sub(600).clamp(160, 280);
        let search_placeholder = if self.window_width < 800 {
            "検索"
        } else {
            "リマインダーを検索"
        };
        let completion_percent = if todos.is_empty() {
            0
        } else {
            completed_count * 100 / todos.len()
        };
        let search = self.search.get();
        let search_query = search.trim().to_lowercase();
        let mut filtered: Vec<Todo> = todos
            .iter()
            .filter(|todo| {
                filter.matches(todo)
                    && (search_query.is_empty()
                        || todo.title.to_lowercase().contains(&search_query)
                        || todo.due_date.to_lowercase().contains(&search_query))
            })
            .cloned()
            .collect();
        filtered.sort_by(|left, right| {
            left.completed
                .cmp(&right.completed)
                .then_with(|| left.due_date.is_empty().cmp(&right.due_date.is_empty()))
                .then_with(|| left.due_date.cmp(&right.due_date))
                .then_with(|| left.id.cmp(&right.id))
        });

        let filter_all = self.filter.clone();
        let filter_active = self.filter.clone();
        let filter_completed = self.filter.clone();
        let filter_important = self.filter.clone();
        let search_for_field = self.search.clone();
        let draft_for_field = self.draft.clone();
        let draft_for_submit = self.draft.clone();
        let todos_for_submit = self.todos.clone();
        let next_id_for_submit = self.next_id.clone();
        let filter_for_submit = self.filter.clone();
        let search_for_submit = self.search.clone();
        let writer_for_submit = self.writer.handle();
        let undo_for_submit = self.undo_history.clone();
        let draft_for_add = self.draft.clone();
        let todos_for_add = self.todos.clone();
        let writer_for_add = self.writer.handle();
        let undo_for_add = self.undo_history.clone();
        let next_id = self.next_id.clone();
        let filter_for_add = self.filter.clone();
        let search_for_add = self.search.clone();
        let undo_snapshot = self.undo_history.clone();
        let redo_snapshot = self.undo_history.clone();
        let todos_for_undo = self.todos.clone();
        let todos_for_redo = self.todos.clone();
        let writer_for_undo = self.writer.handle();
        let writer_for_redo = self.writer.handle();
        let undo_label_text = self
            .undo_history
            .get()
            .undo_label()
            .map(str::to_owned);
        let can_redo = self.undo_history.get().redo_len() > 0;
        let editing_id = self.editing_id.get();
        let editing_for_rows = self.editing_id.clone();
        let todos_for_clear = self.todos.clone();
        let writer_for_clear = self.writer.handle();
        let undo_for_clear = self.undo_history.clone();
        let empty_title = if !search_query.is_empty() {
            "一致する項目がありません"
        } else {
            match filter {
                TodoFilter::All => "リストはまだ空です",
                TodoFilter::Active => "未完了の項目はありません",
                TodoFilter::Important => "重要な項目はありません",
                TodoFilter::Completed => "完了済みの項目はありません",
            }
        };
        let empty_message = if !search_query.is_empty() {
            "検索語を変えて、もう一度探してみてください。"
        } else if filter == TodoFilter::All {
            "上の入力欄から、最初のリマインダーを追加できます。"
        } else {
            "別の表示を選ぶか、新しいリマインダーを追加してください。"
        };
        let section_title = match filter {
            TodoFilter::All => "すべてのリマインダー",
            TodoFilter::Active => "未完了",
            TodoFilter::Important => "重要",
            TodoFilter::Completed => "完了済み",
        };

        ame_ui::view! {
                ScrollView(content_height) {
                    HStack(spacing: 0) {
                    Spacer()
                    MaxWidth(896) {
                    VStack(spacing: 16) {
                        HStack {
                            HStack {
                                Svg("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><rect x=\"4\" y=\"4\" width=\"56\" height=\"56\" rx=\"15\" fill=\"#4f46e5\"/><path d=\"M20 32l8 8 17-18\" fill=\"none\" stroke=\"#fff\" stroke-width=\"5\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>", 42, 42)
                                VStack {
                                    Text("Smart Todo").font_size(22)
                                    Caption("今日やることを、ひとつずつ。")
                    }
                    Spacer()
                    }
                            Caption("Ame Reminders")
                        }
                        Card {
                            VStack {
                                HStack {
                                    VStack {
                                        Caption("今日の進捗")
                                        Text(format!("{} / {} 件完了", completed_count, todos.len()))
                                    }
                                    Spacer()
                                    VStack {
                                        Caption("完了率")
                                        Title(format!("{completion_percent}%"))
                                    }
                                }
                                ProgressBar(completion_percent as u8)
                            }
                        }
                        Card {
                            HStack {
                                TextField(self.draft.get(), "新しいリマインダーを追加").on_change(move |value| draft_for_field.set(value))
                                    .on_submit(move || add_todo(AddTodoContext {
                                        draft: &draft_for_submit,
                                        todos: &todos_for_submit,
                                        next_id: &next_id_for_submit,
                                        filter: &filter_for_submit,
                                        search: &search_for_submit,
                                        undo_history: &undo_for_submit,
                                        writer: &writer_for_submit,
                                    }))
                                Button("＋ 追加").primary().on_press(move |_| add_todo(AddTodoContext {
                                    draft: &draft_for_add,
                                    todos: &todos_for_add,
                                    next_id: &next_id,
                                    filter: &filter_for_add,
                                    search: &search_for_add,
                                    undo_history: &undo_for_add,
                                    writer: &writer_for_add,
                                }))
                            }
                        }
                        HStack {
                            HStack {
                                Frame(Some(search_width), None) {
                                    TextField(search, search_placeholder).on_change(move |value| search_for_field.set(value))
                                }
                                HStack(spacing: 6) {
                                    Button(format!("{}すべて {}", if filter == TodoFilter::All { "● " } else { "" }, todos.len())).secondary().small().on_press(move |_| filter_all.set(TodoFilter::All))
                                    Button(format!("{}未完了 {}", if filter == TodoFilter::Active { "● " } else { "" }, active_count)).secondary().small().on_press(move |_| filter_active.set(TodoFilter::Active))
                                    Button(format!("{}重要 {}", if filter == TodoFilter::Important { "● " } else { "" }, important_count)).secondary().small().on_press(move |_| filter_important.set(TodoFilter::Important))
                                    Button(format!("{}完了 {}", if filter == TodoFilter::Completed { "● " } else { "" }, completed_count)).secondary().small().on_press(move |_| filter_completed.set(TodoFilter::Completed))
                                }
                            }
                        }
                        HStack {
                            HStack {
                                Text(section_title)
                                Caption(format!("{active_count} 件が未完了"))
                            }
                            Spacer()
                            HStack {
                                If(undo_label_text.is_some()) {
                                    HStack {
                                        Caption(undo_label_text.clone().unwrap_or_default())
                                        Button("元に戻す").secondary().small().on_press(move |_| {
                                            let mut history = undo_snapshot.get();
                                            if history.undo().is_some() {
                                                let restored = history.current().clone();
                                                todos_for_undo.set(restored);
                                                undo_snapshot.set(history);
                                                writer_for_undo.save(todos_for_undo.get());
                                            }
                                        })
                                    }
                                }
                                If(can_redo) {
                                    Button("やり直す").secondary().small().on_press(move |_| {
                                        let mut history = redo_snapshot.get();
                                        if history.redo().is_some() {
                                            let restored = history.current().clone();
                                            todos_for_redo.set(restored);
                                            redo_snapshot.set(history);
                                            writer_for_redo.save(todos_for_redo.get());
                                        }
                                    })
                                }
                                If(completed_count > 0) {
                                    Button("完了済みを消去").secondary().small().on_press(move |_| {
                                        record_undo(&undo_for_clear, todos_for_clear.get(), "完了済み項目を消去しました");
                                        todos_for_clear.update(|items| items.retain(|item| !item.completed));
                                        writer_for_clear.save(todos_for_clear.get());
                                    })
                                }
                            }
                        }
                        If(filtered.is_empty()) {
                            Frame(None, Some(list_height)) {
                                Card {
                                    Center {
                                        VStack {
                                            Svg("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\"><rect x=\"10\" y=\"8\" width=\"44\" height=\"48\" rx=\"8\" fill=\"#312e81\" stroke=\"#6366f1\" stroke-width=\"2\"/><path d=\"M21 23h22M21 32h22M21 41h14\" stroke=\"#a5b4fc\" stroke-width=\"3\" stroke-linecap=\"round\"/></svg>", 52, 52)
                                            Text(empty_title).font_size(22)
                                            Caption(empty_message)
                                        }
                                    }
                    }
                                }
                            }
                        }
                        If(!filtered.is_empty()) {
                            ScrollView(list_height) {
                                ForEach(filtered, |todo| todo.id, |todo| {
                                                let id = todo.id;
                                                let title = todo.title.clone();
                                                let completed = todo.completed;
                                                let important = todo.important;
                                                let due_date = todo.due_date.clone();
                                                let is_editing = editing_id == Some(id);
                                                // One shared Arc handle per row instead of
                                                // cloning each State into every closure.
                                                let handles = Arc::new(RowHandles {
                                                    todos: self.todos.clone(),
                                                    undo: self.undo_history.clone(),
                                                    writer: self.writer.handle(),
                                                    editing: editing_for_rows.clone(),
                                                });
                                                ame_ui::view! {
                                                    Card {
                                                    HStack {
                                                        Button(if completed { "✓" } else { "○" }).secondary().small().on_press(
                                                            {
                                                                let h = Arc::clone(&handles);
                                                                move |_| {
                                                                    record_undo(&h.undo, h.todos.get(), "状態を変更しました");
                                                                    h.todos.update(|items| {
                                                                        if let Some(item) = items.iter_mut().find(|item| item.id == id) {
                                                                            item.completed = !item.completed;
                                                                        }
                                                                    });
                                                                    h.writer.save(h.todos.get());
                                                                }
                                                            }
                                                        )
                                                        If(is_editing) {
                                                            VStack {
                                                                TextField(title.clone(), "リマインダー名").on_change(
                                                                    {
                                                                        let h = Arc::clone(&handles);
                                                                        move |value| {
                                                                            h.todos.update(|items| {
                                                                                if let Some(item) = items.iter_mut().find(|item| item.id == id) { item.title = value; }
                                                                            });
                                                                            h.writer.save(h.todos.get());
                                                                        }
                                                                    }
                                                                )
                                                                TextField(due_date.clone(), "期限 YYYY-MM-DD").on_change(
                                                                    {
                                                                        let h = Arc::clone(&handles);
                                                                        move |value| {
                                                                            h.todos.update(|items| {
                                                                                if let Some(item) = items.iter_mut().find(|item| item.id == id) { item.due_date = value; }
                                                                            });
                                                                            h.writer.save(h.todos.get());
                                                                        }
                                                                    }
                                                                )
                                                            }
                                                        } else {
                                                            VStack {
                                                                Text(title.clone())
                                                                If(!due_date.is_empty()) { Caption(format!("期限  {}", due_date)) }
                                                                else { Caption(if important { "重要なリマインダー" } else { " " }) }
                                                            }
                                                        }
                                                        Spacer()
                                                        HStack {
                                                            Button(if important { "★" } else { "☆" }).secondary().small().on_press(
                                                                {
                                                                    let h = Arc::clone(&handles);
                                                                    move |_| {
                                                                        record_undo(&h.undo, h.todos.get(), "重要度を変更しました");
                                                                        h.todos.update(|items| {
                                                                            if let Some(item) = items.iter_mut().find(|item| item.id == id) { item.important = !item.important; }
                                                                        });
                                                                        h.writer.save(h.todos.get());
                                                                    }
                                                                }
                                                            )
                                                            Button(if is_editing { "完了" } else { "編集" }).secondary().small().on_press({
                                                                let h = Arc::clone(&handles);
                                                                move |_| h.editing.set(if is_editing { None } else { Some(id) })
                                                            })
                                                            Button("×").destructive().small().on_press(
                                                                {
                                                                    let h = Arc::clone(&handles);
                                                                    move |_| {
                                                                        record_undo(&h.undo, h.todos.get(), "項目を削除しました");
                                                                        h.todos.update(|items| items.retain(|item| item.id != id));
                                                                        h.writer.save(h.todos.get());
                                                                    }
                                                                }
                                                            )
                                                        }
                                                    }
                                                    }
                                                }
                                            })
                                    }
                                }
                            }
                        }
                    Spacer()
                    }
        }
    }
}

/// Handles captured by every closure in one todo row. One Arc clone per
/// closure replaces several `State` clones.
#[derive(Clone)]
struct RowHandles {
    todos: State<Vec<Todo>>,
    undo: State<TodoHistory>,
    writer: SaveHandle,
    editing: State<Option<u64>>,
}

struct AddTodoContext<'a> {
    draft: &'a State<String>,
    todos: &'a State<Vec<Todo>>,
    next_id: &'a State<u64>,
    filter: &'a State<TodoFilter>,
    search: &'a State<String>,
    undo_history: &'a State<TodoHistory>,
    writer: &'a SaveHandle,
}

fn record_undo(history: &State<TodoHistory>, todos: Vec<Todo>, label: &str) {
    history.update(|history| {
        history.record(label, todos);
    });
}

fn add_todo(context: AddTodoContext<'_>) {
    let AddTodoContext {
        draft,
        todos,
        next_id,
        filter,
        search,
        undo_history,
        writer,
    } = context;
    let title = draft.get();
    let title = title.trim();
    if title.is_empty() {
        return;
    }
    let id = next_id.get();
    record_undo(undo_history, todos.get(), "追加を取り消せます");
    todos.update(|items| {
        items.push(Todo {
            id,
            title: title.to_owned(),
            completed: false,
            important: false,
            due_date: String::new(),
        })
    });
    next_id.set(id.saturating_add(1));
    draft.set(String::new());
    filter.set(TodoFilter::All);
    search.set(String::new());
    writer.save(todos.get());
}

fn main() -> Result<(), winit::error::EventLoopError> {
    app::run_with(|context| {
        let storage_path = storage_path();
        let todos = load_todos(&storage_path);
        let next_id = todos
            .iter()
            .map(|todo| todo.id)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        TodoApp {
            draft: context.state(String::new()),
            todos: context.state(todos),
            next_id: context.state(next_id),
            filter: context.state(TodoFilter::All),
            search: context.state(String::new()),
            undo_history: context.state(TodoHistory::new(Vec::new(), 100)),
            editing_id: context.state(None),
            window_width: 1080,
            window_height: 900,
            writer: SaveWriter::new(storage_path),
        }
    })
}

fn storage_path() -> PathBuf {
    if cfg!(target_os = "macos") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join("Library/Application Support/Ame UI/todos.json");
        }
    } else if cfg!(target_os = "windows") {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return PathBuf::from(app_data).join("Ame UI/todos.json");
        }
    } else if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(data_home).join("ame-ui/todos.json");
    } else if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/ame-ui/todos.json");
    }
    std::env::current_dir()
        .unwrap_or_default()
        .join(".ame-ui/todos.json")
}

fn quarantine_corrupt_todos(path: &Path) {
    let seq = NEXT_SAVE_TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let backup = path.with_file_name(format!("{name}.corrupt-{}-{seq}", std::process::id()));
    if let Err(err) = fs::rename(path, &backup) {
        eprintln!("Could not quarantine corrupt Ame Todo data: {err}");
    }
}

fn load_todos(path: &Path) -> Vec<Todo> {
    match fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(todos) => todos,
            Err(error) => {
                eprintln!("Could not read saved Ame Todo data: {error}");
                quarantine_corrupt_todos(path);
                Vec::new()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => {
            eprintln!("Could not open saved Ame Todo data: {error}");
            quarantine_corrupt_todos(path);
            Vec::new()
        }
    }
}

fn save_todos(path: &Path, todos: &[Todo]) {
    let Some(directory) = path.parent() else {
        return;
    };
    let result = fs::create_dir_all(directory).and_then(|()| {
        serde_json::to_vec_pretty(todos)
            .map_err(std::io::Error::other)
            .and_then(|data| write_atomically(path, directory, &data))
    });
    if let Err(error) = result {
        eprintln!("Could not save Ame Todo data: {error}");
    }
}

fn write_atomically(path: &Path, directory: &Path, data: &[u8]) -> std::io::Result<()> {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut last_collision = None;
    for _ in 0..16 {
        let id = NEXT_SAVE_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), id));
        let file = match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                last_collision = Some(error);
                continue;
            }
            Err(error) => return Err(error),
        };

        let result = (|| {
            let mut file = file;
            file.write_all(data)?;
            file.sync_all()?;
            replace_file(&temporary, path)?;
            sync_directory(directory);
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        return result;
    }
    Err(last_collision.unwrap_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "could not allocate a temporary save file",
        )
    }))
}

#[cfg(not(windows))]
fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(temporary, destination)
}

#[cfg(windows)]
fn replace_file(temporary: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };

    let source = temporary
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let target = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    // SAFETY: both buffers are NUL-terminated UTF-16 paths alive for this call.
    let succeeded = unsafe {
        MoveFileExW(
            source.as_ptr(),
            target.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if succeeded == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(unix)]
fn sync_directory(directory: &Path) {
    if let Ok(directory) = File::open(directory) {
        let _ = directory.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_directory(_directory: &Path) {}
