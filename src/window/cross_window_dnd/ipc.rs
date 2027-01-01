//! Real local IPC transport for cross-window DnD.
//!
//! On Unix (macOS/Linux) the broker listens on a Unix domain socket in a
//! private per-process directory under the temp/runtime directory; other
//! platforms fall back to a loopback TCP socket. Window processes connect as
//! [`DndIpcClient`]s and exchange newline-delimited JSON [`DndIpcRequest`] /
//! [`DndIpcReply`] messages.

use super::*;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
type RawStream = UnixStream;
#[cfg(not(unix))]
use std::net::{TcpListener, TcpStream};
#[cfg(not(unix))]
type RawStream = TcpStream;

/// Maximum size of one newline-delimited IPC message.
pub const MAX_IPC_LINE_BYTES: usize = 128 * 1024;
/// Maximum concurrent client connections accepted by a server.
pub const MAX_CONNECTIONS: usize = 64;
const CONNECTION_READ_TIMEOUT: Duration = Duration::from_millis(50);
const CONNECTION_WRITE_TIMEOUT: Duration = Duration::from_secs(1);
const CLIENT_IO_TIMEOUT: Duration = Duration::from_secs(5);
const SHUTDOWN_JOIN_TIMEOUT: Duration = Duration::from_secs(2);

/// IPC error (transport or broker failure).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IpcError {
    Io(String),
    Protocol(String),
    Broker(BrokerError),
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) => write!(formatter, "IPC I/O error: {message}"),
            Self::Protocol(message) => write!(formatter, "IPC protocol error: {message}"),
            Self::Broker(error) => write!(formatter, "broker error: {error}"),
        }
    }
}

impl std::error::Error for IpcError {}

impl From<io::Error> for IpcError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// Address of a running [`DndIpcServer`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DndIpcEndpoint {
    #[cfg(unix)]
    Unix(std::path::PathBuf),
    #[cfg(not(unix))]
    Tcp(std::net::SocketAddr),
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IpcBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IpcDelivery {
    pub target: u64,
    pub kind: String,
    pub data: String,
    pub source: u64,
}

/// Requests a window sends to the DnD broker.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DndIpcRequest {
    Register {
        window: u64,
        accepts: Vec<String>,
        bounds: Option<IpcBounds>,
    },
    Unregister {
        window: u64,
    },
    Begin {
        kind: String,
        data: String,
        source: u64,
    },
    Pointer {
        x: f64,
        y: f64,
    },
    HoverWindow {
        window: Option<u64>,
    },
    DropAt {
        x: f64,
        y: f64,
    },
    Release,
    Cancel,
    Status,
}

/// Replies the broker returns for each request.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DndIpcReply {
    Ok,
    Pointer {
        target: Option<u64>,
        accepted: bool,
    },
    Dropped {
        delivery: Option<IpcDelivery>,
    },
    Cancelled {
        cancelled: bool,
    },
    Status {
        active: bool,
        target: Option<u64>,
        accepted: bool,
    },
    Error {
        message: String,
    },
}

struct DropResultReply(DropResult);

impl From<DropResult> for DropResultReply {
    fn from(result: DropResult) -> Self {
        Self(result)
    }
}

impl DropResultReply {
    fn into_reply(self) -> DndIpcReply {
        match self.0 {
            DropResult::Delivered(delivery) => DndIpcReply::Dropped {
                delivery: Some(IpcDelivery {
                    target: delivery.target.0,
                    kind: delivery.payload.kind.key().to_owned(),
                    data: delivery.payload.data,
                    source: delivery.payload.source.0,
                }),
            },
            DropResult::Cancelled => DndIpcReply::Dropped { delivery: None },
            DropResult::NoActiveDrag => DndIpcReply::Error {
                message: BrokerError::NoActiveDrag.to_string(),
            },
        }
    }
}

struct SharedState {
    broker: DndBroker,
    owners: HashMap<u64, u64>,
    drag_owner: Option<u64>,
}

impl SharedState {
    fn new(broker: DndBroker) -> Self {
        Self {
            broker,
            owners: HashMap::new(),
            drag_owner: None,
        }
    }

    fn expire_drag(&mut self) {
        let expired = self.broker.expire_stale_drags();
        if expired || !self.broker.is_active() {
            self.drag_owner = None;
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn process_request(
    state: &mut SharedState,
    connection_id: u64,
    owned_windows: &mut HashSet<u64>,
    request: DndIpcRequest,
) -> DndIpcReply {
    match request {
        DndIpcRequest::Register {
            window,
            accepts,
            bounds,
        } => {
            state.expire_drag();
            if let Some(owner) = state.owners.get(&window)
                && *owner != connection_id
            {
                return DndIpcReply::Error {
                    message: format!("window {window} is registered by another connection"),
                };
            }
            let target =
                DropTarget::new(WindowId(window), accepts.into_iter().map(PayloadType::new));
            let geometry = bounds.map(|b| WindowGeometry::new(b.x, b.y, b.width, b.height));
            match state.broker.register(target, geometry) {
                Ok(()) => {
                    state.owners.insert(window, connection_id);
                    owned_windows.insert(window);
                    DndIpcReply::Ok
                }
                Err(error) => DndIpcReply::Error {
                    message: error.to_string(),
                },
            }
        }
        DndIpcRequest::Unregister { window } => {
            state.expire_drag();
            if state
                .owners
                .get(&window)
                .is_some_and(|owner| *owner != connection_id)
            {
                return DndIpcReply::Error {
                    message: format!("window {window} is registered by another connection"),
                };
            }
            owned_windows.remove(&window);
            state.owners.remove(&window);
            let removed = state.broker.unregister(WindowId(window));
            if !state.broker.is_active() {
                state.drag_owner = None;
            }
            DndIpcReply::Cancelled { cancelled: removed }
        }
        DndIpcRequest::Begin { kind, data, source } => {
            state.expire_drag();
            if state.owners.get(&source).copied() != Some(connection_id) {
                return DndIpcReply::Error {
                    message: format!("source window {source} is not registered by this connection"),
                };
            }
            let payload = TypedPayload::new(PayloadType::new(kind), data, WindowId(source));
            match state.broker.begin(payload) {
                Ok(()) => {
                    state.drag_owner = Some(connection_id);
                    DndIpcReply::Ok
                }
                Err(error) => DndIpcReply::Error {
                    message: error.to_string(),
                },
            }
        }
        DndIpcRequest::Pointer { x, y } => {
            state.expire_drag();
            if let Some(denied) = drag_denied(state, connection_id) {
                return denied;
            }
            match state.broker.pointer_moved(x, y) {
                Ok(update) => DndIpcReply::Pointer {
                    target: update.target.map(|id| id.0),
                    accepted: update.accepted,
                },
                Err(error) => DndIpcReply::Error {
                    message: error.to_string(),
                },
            }
        }
        DndIpcRequest::HoverWindow { window } => {
            state.expire_drag();
            if let Some(denied) = drag_denied(state, connection_id) {
                return denied;
            }
            match state.broker.hover_window(window.map(WindowId)) {
                Ok(update) => DndIpcReply::Pointer {
                    target: update.target.map(|id| id.0),
                    accepted: update.accepted,
                },
                Err(error) => DndIpcReply::Error {
                    message: error.to_string(),
                },
            }
        }
        DndIpcRequest::DropAt { x, y } => {
            state.expire_drag();
            if let Some(denied) = drag_denied(state, connection_id) {
                return denied;
            }
            let reply = DropResultReply::from(state.broker.drop_at(x, y)).into_reply();
            if !state.broker.is_active() {
                state.drag_owner = None;
            }
            reply
        }
        DndIpcRequest::Release => {
            state.expire_drag();
            if let Some(denied) = drag_denied(state, connection_id) {
                return denied;
            }
            let reply = DropResultReply::from(state.broker.release()).into_reply();
            if !state.broker.is_active() {
                state.drag_owner = None;
            }
            reply
        }
        DndIpcRequest::Cancel => {
            state.expire_drag();
            if let Some(denied) = drag_denied(state, connection_id) {
                return denied;
            }
            let cancelled = state.broker.cancel();
            if !state.broker.is_active() {
                state.drag_owner = None;
            }
            DndIpcReply::Cancelled { cancelled }
        }
        DndIpcRequest::Status => {
            state.expire_drag();
            DndIpcReply::Status {
                active: state.broker.is_active(),
                target: state.broker.hovered_window().map(|id| id.0),
                accepted: state.broker.accepted(),
            }
        }
    }
}

fn drag_denied(state: &SharedState, connection_id: u64) -> Option<DndIpcReply> {
    if state.broker.is_active() && state.drag_owner != Some(connection_id) {
        Some(DndIpcReply::Error {
            message: "active drag belongs to another connection".to_owned(),
        })
    } else {
        None
    }
}

fn cleanup_connection(
    state: &mut SharedState,
    connection_id: u64,
    owned_windows: &mut HashSet<u64>,
) {
    for window in owned_windows.drain() {
        if state.owners.get(&window).copied() == Some(connection_id) {
            state.owners.remove(&window);
            state.broker.unregister(WindowId(window));
        }
    }
    if state.drag_owner == Some(connection_id) {
        state.broker.cancel();
        state.drag_owner = None;
    } else if !state.broker.is_active() {
        state.drag_owner = None;
    }
}

enum FrameRead {
    Complete,
    Eof,
    TooLong,
}

fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

fn read_frame<R: BufRead>(
    reader: &mut R,
    pending: &mut Vec<u8>,
    max: usize,
    mut on_timeout: impl FnMut() -> bool,
) -> io::Result<FrameRead> {
    loop {
        match reader.fill_buf() {
            Ok([]) => return Ok(FrameRead::Eof),
            Ok(chunk) => {
                if let Some(newline) = chunk.iter().position(|byte| *byte == b'\n') {
                    if pending.len().saturating_add(newline) > max {
                        return Ok(FrameRead::TooLong);
                    }
                    pending.extend_from_slice(&chunk[..newline]);
                    reader.consume(newline + 1);
                    return Ok(FrameRead::Complete);
                }
                if pending.len().saturating_add(chunk.len()) > max {
                    return Ok(FrameRead::TooLong);
                }
                let consumed = chunk.len();
                pending.extend_from_slice(chunk);
                reader.consume(consumed);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if is_timeout(&error) => {
                if !on_timeout() {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    }
}

fn write_reply(writer: &mut RawStream, reply: &DndIpcReply) -> io::Result<()> {
    let mut encoded = serde_json::to_string(reply)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    encoded.push('\n');
    writer.write_all(encoded.as_bytes())?;
    writer.flush()
}

fn serve_connection(
    stream: RawStream,
    state: Arc<Mutex<SharedState>>,
    shutdown: Arc<AtomicBool>,
    connection_id: u64,
) {
    let _ = stream.set_read_timeout(Some(CONNECTION_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECTION_WRITE_TIMEOUT));
    let mut owned_windows = HashSet::new();
    let Ok(read_stream) = stream.try_clone() else {
        let mut guard = lock(&state);
        cleanup_connection(&mut guard, connection_id, &mut owned_windows);
        return;
    };
    let mut reader = BufReader::new(read_stream);
    let mut writer = stream;
    let mut pending = Vec::new();
    loop {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let frame = match read_frame(&mut reader, &mut pending, MAX_IPC_LINE_BYTES, || {
            !shutdown.load(Ordering::SeqCst)
        }) {
            Ok(frame) => frame,
            Err(_) => break,
        };
        match frame {
            FrameRead::Complete => {}
            FrameRead::Eof => break,
            FrameRead::TooLong => {
                let reply = DndIpcReply::Error {
                    message: format!("request exceeds {MAX_IPC_LINE_BYTES} byte limit"),
                };
                let _ = write_reply(&mut writer, &reply);
                break;
            }
        }
        let line = std::mem::take(&mut pending);
        let reply = match serde_json::from_slice::<DndIpcRequest>(&line) {
            Ok(request) => {
                let mut guard = lock(&state);
                process_request(&mut guard, connection_id, &mut owned_windows, request)
            }
            Err(error) => DndIpcReply::Error {
                message: format!("invalid request: {error}"),
            },
        };
        if write_reply(&mut writer, &reply).is_err() {
            break;
        }
    }
    let mut guard = lock(&state);
    cleanup_connection(&mut guard, connection_id, &mut owned_windows);
}

enum Listener {
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(not(unix))]
    Tcp(TcpListener),
}

impl Listener {
    fn bind(endpoint: &DndIpcEndpoint) -> io::Result<Self> {
        match endpoint {
            #[cfg(unix)]
            DndIpcEndpoint::Unix(path) => UnixListener::bind(path).map(Self::Unix),
            #[cfg(not(unix))]
            DndIpcEndpoint::Tcp(address) => TcpListener::bind(address).map(Self::Tcp),
        }
    }

    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => listener.set_nonblocking(nonblocking),
            #[cfg(not(unix))]
            Self::Tcp(listener) => listener.set_nonblocking(nonblocking),
        }
    }

    fn accept(&self) -> io::Result<RawStream> {
        match self {
            #[cfg(unix)]
            Self::Unix(listener) => listener.accept().map(|(stream, _)| stream),
            #[cfg(not(unix))]
            Self::Tcp(listener) => loop {
                let (stream, peer) = listener.accept()?;
                if peer.ip().is_loopback() {
                    let _ = stream.set_nodelay(true);
                    return Ok(stream);
                }
            },
        }
    }
}

#[cfg(unix)]
fn prepare_socket_path() -> io::Result<(std::path::PathBuf, std::path::PathBuf)> {
    use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(format!("ameui-dnd-{}", std::process::id()));
    let existing = match std::fs::symlink_metadata(&dir) {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    match existing {
        Some(metadata) => {
            if metadata.file_type().is_symlink() || !metadata.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "DnD IPC socket directory is not a regular directory",
                ));
            }
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        }
        None => {
            let mut builder = std::fs::DirBuilder::new();
            builder.mode(0o700);
            match builder.create(&dir) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let metadata = std::fs::symlink_metadata(&dir)?;
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(io::Error::new(
                            io::ErrorKind::AlreadyExists,
                            "DnD IPC socket directory is not a regular directory",
                        ));
                    }
                    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
                }
                Err(error) => return Err(error),
            }
        }
    }
    let unique = SOCKET_COUNTER.fetch_add(1, Ordering::SeqCst);
    let path = dir.join(format!("dnd-{unique}.sock"));
    if let Ok(metadata) = std::fs::symlink_metadata(&path) {
        if metadata.file_type().is_socket() {
            std::fs::remove_file(&path)?;
        } else {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "DnD IPC socket path exists and is not a socket",
            ));
        }
    }
    Ok((dir, path))
}

#[cfg(unix)]
fn bind_unix_listener() -> io::Result<(DndIpcEndpoint, Listener, std::path::PathBuf)> {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = prepare_socket_path()?;
    let endpoint = DndIpcEndpoint::Unix(path.clone());
    let listener = match Listener::bind(&endpoint) {
        Ok(listener) => listener,
        Err(error) => {
            let _ = std::fs::remove_dir(&dir);
            return Err(error);
        }
    };
    if let Err(error) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
        return Err(error);
    }
    if let Err(error) = listener.set_nonblocking(true) {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir(&dir);
        return Err(error);
    }
    Ok((endpoint, listener, dir))
}

#[cfg(not(unix))]
fn bind_tcp_listener() -> io::Result<(DndIpcEndpoint, Listener)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let endpoint = DndIpcEndpoint::Tcp(listener.local_addr()?);
    let listener = Listener::Tcp(listener);
    listener.set_nonblocking(true)?;
    Ok((endpoint, listener))
}

/// Local-IPC DnD broker server.
pub struct DndIpcServer {
    endpoint: DndIpcEndpoint,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    connections: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>>,
    state: Arc<Mutex<SharedState>>,
    #[cfg(unix)]
    socket_dir: Option<std::path::PathBuf>,
}

static SOCKET_COUNTER: AtomicU64 = AtomicU64::new(0);
static CONNECTION_COUNTER: AtomicU64 = AtomicU64::new(0);

fn reap_connections(connections: &Mutex<Vec<std::thread::JoinHandle<()>>>) -> usize {
    let mut handles = lock(connections);
    let mut index = 0;
    while index < handles.len() {
        if handles[index].is_finished() {
            let handle = handles.swap_remove(index);
            let _ = handle.join();
        } else {
            index += 1;
        }
    }
    handles.len()
}

impl DndIpcServer {
    /// Starts a server with an empty broker on a fresh local endpoint.
    pub fn start() -> io::Result<Self> {
        Self::start_with(DndBroker::new())
    }

    /// Starts a server seeded with `broker`.
    pub fn start_with(broker: DndBroker) -> io::Result<Self> {
        #[cfg(unix)]
        let (endpoint, listener, socket_dir) = bind_unix_listener()?;
        #[cfg(not(unix))]
        let (endpoint, listener) = bind_tcp_listener()?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let connections: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let state = Arc::new(Mutex::new(SharedState::new(broker)));
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_state = Arc::clone(&state);
        let accept_connections = Arc::clone(&connections);
        let accept_thread = std::thread::spawn(move || {
            while !accept_shutdown.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok(stream) => {
                        let active = reap_connections(&accept_connections);
                        if active >= MAX_CONNECTIONS {
                            drop(stream);
                            continue;
                        }
                        let _ = stream.set_nonblocking(false);
                        let connection_id = CONNECTION_COUNTER.fetch_add(1, Ordering::Relaxed);
                        let state = Arc::clone(&accept_state);
                        let shutdown = Arc::clone(&accept_shutdown);
                        let handle = std::thread::spawn(move || {
                            serve_connection(stream, state, shutdown, connection_id)
                        });
                        lock(&accept_connections).push(handle);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => {
                        accept_shutdown.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            }
        });
        Ok(Self {
            endpoint,
            shutdown,
            accept_thread: Some(accept_thread),
            connections,
            state,
            #[cfg(unix)]
            socket_dir: Some(socket_dir),
        })
    }

    pub fn endpoint(&self) -> &DndIpcEndpoint {
        &self.endpoint
    }

    /// Snapshot of the broker state (tests/diagnostics).
    pub fn broker_snapshot(&self) -> DndBroker {
        lock(&self.state).broker.clone()
    }
}

impl Drop for DndIpcServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + SHUTDOWN_JOIN_TIMEOUT;
        if let Some(handle) = self.accept_thread.take() {
            while !handle.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(2));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
        let mut handles: Vec<_> = lock(&self.connections).drain(..).collect();
        loop {
            let mut index = 0;
            while index < handles.len() {
                if handles[index].is_finished() {
                    let handle = handles.swap_remove(index);
                    let _ = handle.join();
                } else {
                    index += 1;
                }
            }
            if handles.is_empty() || Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        #[cfg(unix)]
        {
            let DndIpcEndpoint::Unix(path) = &self.endpoint;
            let _ = std::fs::remove_file(path);
            if let Some(dir) = &self.socket_dir {
                let _ = std::fs::remove_dir(dir);
            }
        }
    }
}

/// Client representing one window connected to a [`DndIpcServer`].
pub struct DndIpcClient {
    reader: BufReader<RawStream>,
    writer: RawStream,
}

impl DndIpcClient {
    pub fn connect(endpoint: &DndIpcEndpoint) -> Result<Self, IpcError> {
        let stream = match endpoint {
            #[cfg(unix)]
            DndIpcEndpoint::Unix(path) => {
                use std::os::unix::fs::FileTypeExt;
                let metadata = std::fs::symlink_metadata(path)?;
                if !metadata.file_type().is_socket() {
                    return Err(IpcError::Protocol(
                        "DnD IPC endpoint is not a socket".to_owned(),
                    ));
                }
                UnixStream::connect(path)?
            }
            #[cfg(not(unix))]
            DndIpcEndpoint::Tcp(address) => {
                if !address.ip().is_loopback() {
                    return Err(IpcError::Protocol(
                        "refusing to connect to a non-loopback DnD IPC endpoint".to_owned(),
                    ));
                }
                TcpStream::connect(address)?
            }
        };
        stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT))?;
        stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT))?;
        let reader_stream = stream.try_clone()?;
        Ok(Self {
            reader: BufReader::new(reader_stream),
            writer: stream,
        })
    }

    pub fn request(&mut self, request: &DndIpcRequest) -> Result<DndIpcReply, IpcError> {
        let mut encoded = serde_json::to_string(request)
            .map_err(|error| IpcError::Protocol(error.to_string()))?;
        if encoded.len() > MAX_IPC_LINE_BYTES {
            return Err(IpcError::Protocol(
                "request exceeds the IPC message size limit".to_owned(),
            ));
        }
        encoded.push('\n');
        self.writer.write_all(encoded.as_bytes())?;
        self.writer.flush()?;
        let mut pending = Vec::new();
        match read_frame(&mut self.reader, &mut pending, MAX_IPC_LINE_BYTES, || false)? {
            FrameRead::Complete => {}
            FrameRead::Eof => {
                return Err(IpcError::Protocol(
                    "broker closed the connection".to_owned(),
                ));
            }
            FrameRead::TooLong => {
                return Err(IpcError::Protocol(
                    "broker reply exceeds the IPC message size limit".to_owned(),
                ));
            }
        }
        serde_json::from_slice(&pending).map_err(|error| IpcError::Protocol(error.to_string()))
    }

    pub fn register(
        &mut self,
        window: u64,
        accepts: &[&str],
        bounds: Option<WindowGeometry>,
    ) -> Result<DndIpcReply, IpcError> {
        self.request(&DndIpcRequest::Register {
            window,
            accepts: accepts.iter().map(|key| (*key).to_owned()).collect(),
            bounds: bounds.map(|b| IpcBounds {
                x: b.x,
                y: b.y,
                width: b.width,
                height: b.height,
            }),
        })
    }

    pub fn begin(&mut self, payload: &TypedPayload) -> Result<DndIpcReply, IpcError> {
        self.request(&DndIpcRequest::Begin {
            kind: payload.kind.key().to_owned(),
            data: payload.data.clone(),
            source: payload.source.0,
        })
    }

    pub fn pointer(&mut self, x: f64, y: f64) -> Result<DndIpcReply, IpcError> {
        self.request(&DndIpcRequest::Pointer { x, y })
    }

    pub fn drop_at(&mut self, x: f64, y: f64) -> Result<DndIpcReply, IpcError> {
        self.request(&DndIpcRequest::DropAt { x, y })
    }

    pub fn cancel(&mut self) -> Result<DndIpcReply, IpcError> {
        self.request(&DndIpcRequest::Cancel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn expect_pointer(reply: DndIpcReply, target: Option<u64>, accepted: bool) {
        assert_eq!(
            reply,
            DndIpcReply::Pointer { target, accepted },
            "unexpected pointer reply"
        );
    }

    fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if condition() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        condition()
    }

    // Integration test over a real local socket: two window clients register,
    // negotiate acceptance, deliver, reject and cancel through the broker.
    #[test]
    fn two_window_clients_negotiate_deliver_and_cancel_over_real_ipc() {
        let server = DndIpcServer::start().expect("broker listens");
        let mut window_a = DndIpcClient::connect(server.endpoint()).expect("window A connects");
        let mut window_b = DndIpcClient::connect(server.endpoint()).expect("window B connects");

        assert_eq!(
            window_a
                .register(
                    1,
                    &["text/plain"],
                    Some(WindowGeometry::new(0.0, 0.0, 400.0, 300.0))
                )
                .unwrap(),
            DndIpcReply::Ok
        );
        assert_eq!(
            window_b
                .register(
                    2,
                    &["text/plain"],
                    Some(WindowGeometry::new(500.0, 0.0, 400.0, 300.0))
                )
                .unwrap(),
            DndIpcReply::Ok
        );

        let payload = TypedPayload::text("hello", WindowId(1));
        assert_eq!(window_a.begin(&payload).unwrap(), DndIpcReply::Ok);
        // Still over the source window: rejects its own drag.
        expect_pointer(window_a.pointer(100.0, 100.0).unwrap(), Some(1), false);
        // Moved into window B: accept negotiation succeeds.
        expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), Some(2), true);
        assert_eq!(
            window_a.drop_at(550.0, 100.0).unwrap(),
            DndIpcReply::Dropped {
                delivery: Some(IpcDelivery {
                    target: 2,
                    kind: "text/plain".to_owned(),
                    data: "hello".to_owned(),
                    source: 1,
                }),
            }
        );
        assert_eq!(
            window_b.request(&DndIpcRequest::Status).unwrap(),
            DndIpcReply::Status {
                active: false,
                target: None,
                accepted: false,
            }
        );

        // Rejecting typed key: accepted=false and drop cancels with no delivery.
        let image = TypedPayload::new(PayloadType::new("image/png"), "bytes", WindowId(1));
        window_a.begin(&image).unwrap();
        expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), Some(2), false);
        assert_eq!(
            window_a.drop_at(550.0, 100.0).unwrap(),
            DndIpcReply::Dropped { delivery: None }
        );

        // Explicit cancel leaves no active drag; unregistering mid-drag cancels.
        window_a.begin(&payload).unwrap();
        expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), Some(2), true);
        assert_eq!(
            window_a.cancel().unwrap(),
            DndIpcReply::Cancelled { cancelled: true }
        );
        assert_eq!(
            window_a.cancel().unwrap(),
            DndIpcReply::Cancelled { cancelled: false }
        );
        window_a.begin(&payload).unwrap();
        window_b
            .request(&DndIpcRequest::Unregister { window: 2 })
            .unwrap();
        expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), None, false);
        assert_eq!(
            window_a.request(&DndIpcRequest::Status).unwrap(),
            DndIpcReply::Status {
                active: true,
                target: None,
                accepted: false,
            }
        );
        window_a.cancel().unwrap();
    }

    #[test]
    fn disconnected_client_windows_are_unregistered_and_drag_cancelled() {
        let server = DndIpcServer::start().expect("broker listens");
        let mut window_a = DndIpcClient::connect(server.endpoint()).expect("A connects");
        let mut window_b = DndIpcClient::connect(server.endpoint()).expect("B connects");
        window_a
            .register(
                1,
                &["text/plain"],
                Some(WindowGeometry::new(0.0, 0.0, 300.0, 200.0)),
            )
            .unwrap();
        window_b
            .register(
                2,
                &["text/plain"],
                Some(WindowGeometry::new(400.0, 0.0, 300.0, 200.0)),
            )
            .unwrap();
        window_a
            .begin(&TypedPayload::text("bye", WindowId(1)))
            .unwrap();
        expect_pointer(window_a.pointer(450.0, 50.0).unwrap(), Some(2), true);

        drop(window_b);
        assert!(wait_until(|| {
            server.broker_snapshot().window(WindowId(2)).is_none()
        }));
        assert!(wait_until(|| !server.broker_snapshot().is_active()));
        assert!(server.broker_snapshot().window(WindowId(1)).is_some());

        drop(window_a);
        assert!(wait_until(|| {
            server.broker_snapshot().window(WindowId(1)).is_none()
        }));
    }

    #[test]
    fn connections_only_control_windows_they_own() {
        let server = DndIpcServer::start().expect("broker listens");
        let mut window_a = DndIpcClient::connect(server.endpoint()).expect("A connects");
        let mut window_b = DndIpcClient::connect(server.endpoint()).expect("B connects");
        window_a.register(1, &["text/plain"], None).unwrap();
        window_b
            .register(
                2,
                &["text/plain"],
                Some(WindowGeometry::new(400.0, 0.0, 300.0, 200.0)),
            )
            .unwrap();

        assert!(matches!(
            window_b
                .request(&DndIpcRequest::Unregister { window: 1 })
                .unwrap(),
            DndIpcReply::Error { .. }
        ));
        assert!(matches!(
            window_b.register(1, &["text/plain"], None).unwrap(),
            DndIpcReply::Error { .. }
        ));
        assert!(matches!(
            window_b
                .request(&DndIpcRequest::Begin {
                    kind: "text/plain".to_owned(),
                    data: "hijack".to_owned(),
                    source: 1,
                })
                .unwrap(),
            DndIpcReply::Error { .. }
        ));
        assert!(server.broker_snapshot().window(WindowId(1)).is_some());

        window_a
            .begin(&TypedPayload::text("mine", WindowId(1)))
            .unwrap();
        assert!(matches!(
            window_b.pointer(450.0, 50.0).unwrap(),
            DndIpcReply::Error { .. }
        ));
        assert!(server.broker_snapshot().is_active());
        window_a.cancel().unwrap();
    }

    #[test]
    fn oversized_request_line_is_rejected_and_connection_closed() {
        let server = DndIpcServer::start().expect("broker listens");
        let mut stream = match server.endpoint() {
            #[cfg(unix)]
            DndIpcEndpoint::Unix(path) => RawStream::connect(path).unwrap(),
            #[cfg(not(unix))]
            DndIpcEndpoint::Tcp(address) => RawStream::connect(address).unwrap(),
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let oversized = vec![b'a'; MAX_IPC_LINE_BYTES + 1];
        let _ = stream.write_all(&oversized);
        let _ = stream.write_all(b"\n");
        let mut reader = BufReader::new(stream);
        let mut response = String::new();
        reader.read_line(&mut response).unwrap();
        assert!(
            response.contains("exceeds") && response.contains("limit"),
            "unexpected oversized response: {response}"
        );
        let mut next = String::new();
        assert_eq!(
            reader.read_line(&mut next).unwrap(),
            0,
            "server closes connection"
        );

        let mut healthy = DndIpcClient::connect(server.endpoint()).expect("server still accepts");
        assert_eq!(
            healthy.request(&DndIpcRequest::Status).unwrap(),
            DndIpcReply::Status {
                active: false,
                target: None,
                accepted: false,
            }
        );
    }

    #[test]
    fn connection_cap_is_enforced_and_slots_are_reaped() {
        let server = DndIpcServer::start().expect("broker listens");
        let mut clients = Vec::new();
        for _ in 0..MAX_CONNECTIONS {
            clients.push(DndIpcClient::connect(server.endpoint()).expect("within cap"));
        }
        let mut extra = DndIpcClient::connect(server.endpoint()).expect("socket connects");
        assert!(
            extra.request(&DndIpcRequest::Status).is_err(),
            "connection beyond the cap is closed"
        );
        drop(clients.pop().expect("one client"));

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut replacement = None;
        while Instant::now() < deadline && replacement.is_none() {
            if let Ok(mut client) = DndIpcClient::connect(server.endpoint())
                && client.request(&DndIpcRequest::Status).is_ok()
            {
                replacement = Some(client);
            }
            if replacement.is_none() {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(
            replacement.is_some(),
            "reaped slot accepts a new connection"
        );
    }

    #[test]
    fn server_drop_is_bounded_with_idle_client_connected() {
        let server = DndIpcServer::start().expect("broker listens");
        let _client = DndIpcClient::connect(server.endpoint()).expect("client connects");
        let started = Instant::now();
        drop(server);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[cfg(unix)]
    #[test]
    fn unix_socket_is_private_to_the_owner() {
        use std::os::unix::fs::PermissionsExt;
        let server = DndIpcServer::start().expect("broker listens");
        let DndIpcEndpoint::Unix(path) = server.endpoint();
        let file_metadata = std::fs::symlink_metadata(path).unwrap();
        assert_eq!(file_metadata.permissions().mode() & 0o777, 0o600);
        let dir = path.parent().expect("socket directory");
        let dir_metadata = std::fs::symlink_metadata(dir).unwrap();
        assert_eq!(dir_metadata.permissions().mode() & 0o777, 0o700);
        let path = path.clone();
        drop(server);
        assert!(!path.exists());
    }
}
