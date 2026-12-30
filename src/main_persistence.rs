use super::Todo;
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

#[derive(Default)]
struct PendingSave {
    todos: Option<Vec<Todo>>,
    shutting_down: bool,
}

#[derive(Clone)]
pub(super) struct SaveHandle {
    shared: Arc<(Mutex<PendingSave>, Condvar)>,
}

impl SaveHandle {
    pub(super) fn save(&self, todos: Vec<Todo>) {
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

pub(super) struct SaveWriter {
    handle: SaveHandle,
    worker: Option<JoinHandle<()>>,
}

impl SaveWriter {
    pub(super) fn new(path: PathBuf) -> Self {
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

    pub(super) fn handle(&self) -> SaveHandle {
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

pub(super) fn storage_path() -> PathBuf {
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

const MAX_TODOS_BYTES: usize = 4 * 1024 * 1024;

fn read_todos_bounded(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_TODOS_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_TODOS_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "saved Ame Todo data exceeds the 4 MiB limit",
        ));
    }
    Ok(bytes)
}

pub(super) fn load_todos(path: &Path) -> Vec<Todo> {
    match read_todos_bounded(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(todos) => todos,
            Err(error) => {
                eprintln!("Could not read saved Ame Todo data: {error}");
                quarantine_corrupt_todos(path);
                Vec::new()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
            eprintln!("Could not open saved Ame Todo data: {error}");
            quarantine_corrupt_todos(path);
            Vec::new()
        }
        Err(error) => {
            eprintln!("Could not open saved Ame Todo data: {error}");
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
            sync_directory(directory)?;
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
fn sync_directory(directory: &Path) -> std::io::Result<()> {
    File::open(directory)?.sync_all()
}

#[cfg(not(unix))]
fn sync_directory(_directory: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_todos_rejects_oversized_file_and_quarantines_it() {
        let dir =
            std::env::temp_dir().join(format!("ameui_todos_limit_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("todos.json");
        fs::File::create(&path)
            .unwrap()
            .set_len(MAX_TODOS_BYTES as u64 + 1)
            .unwrap();
        assert!(load_todos(&path).is_empty());
        assert!(!path.exists());
        assert!(
            fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().contains("corrupt-"))
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
