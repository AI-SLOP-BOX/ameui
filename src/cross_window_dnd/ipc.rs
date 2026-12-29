//! Real local IPC transport for cross-window DnD.
//!
//! On Unix (macOS/Linux) the broker listens on a Unix domain socket in the
//! temp directory; other platforms fall back to a loopback TCP socket. Window
//! processes connect as [`DndIpcClient`]s and exchange newline-delimited JSON
//! [`DndIpcRequest`] / [`DndIpcReply`] messages.

use super::*;
use std::io::{self, BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(unix)]
type RawStream = UnixStream;
#[cfg(not(unix))]
use std::net::{TcpListener, TcpStream};
#[cfg(not(unix))]
type RawStream = TcpStream;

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

fn process_request(broker: &mut DndBroker, request: DndIpcRequest) -> DndIpcReply {
    match request {
        DndIpcRequest::Register {
            window,
            accepts,
            bounds,
        } => {
            let target = DropTarget::new(
                WindowId(window),
                accepts.into_iter().map(PayloadType::new),
            );
            let geometry = bounds.map(|b| WindowGeometry::new(b.x, b.y, b.width, b.height));
            match broker.register(target, geometry) {
                Ok(()) => DndIpcReply::Ok,
                Err(error) => DndIpcReply::Error {
                    message: error.to_string(),
                },
            }
        }
        DndIpcRequest::Unregister { window } => {
            let removed = broker.unregister(WindowId(window));
            DndIpcReply::Cancelled { cancelled: removed }
        }
        DndIpcRequest::Begin { kind, data, source } => {
            let payload = TypedPayload::new(PayloadType::new(kind), data, WindowId(source));
            match broker.begin(payload) {
                Ok(()) => DndIpcReply::Ok,
                Err(error) => DndIpcReply::Error { message: error.to_string() },
            }
        }
        DndIpcRequest::Pointer { x, y } => match broker.pointer_moved(x, y) {
            Ok(update) => DndIpcReply::Pointer {
                target: update.target.map(|id| id.0),
                accepted: update.accepted,
            },
            Err(error) => DndIpcReply::Error { message: error.to_string() },
        },
        DndIpcRequest::HoverWindow { window } => {
            match broker.hover_window(window.map(WindowId)) {
                Ok(update) => DndIpcReply::Pointer {
                    target: update.target.map(|id| id.0),
                    accepted: update.accepted,
                },
                Err(error) => DndIpcReply::Error { message: error.to_string() },
            }
        }
        DndIpcRequest::DropAt { x, y } => DropResultReply::from(broker.drop_at(x, y)).into_reply(),
        DndIpcRequest::Release => DropResultReply::from(broker.release()).into_reply(),
        DndIpcRequest::Cancel => DndIpcReply::Cancelled {
            cancelled: broker.cancel(),
        },
        DndIpcRequest::Status => DndIpcReply::Status {
            active: broker.is_active(),
            target: broker.hovered_window().map(|id| id.0),
            accepted: broker.accepted(),
        },
    }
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
            Self::Tcp(listener) => listener.accept().map(|(stream, _)| stream),
        }
    }
}

fn serve_connection(
    stream: RawStream,
    broker: Arc<Mutex<DndBroker>>,
    shutdown: Arc<AtomicBool>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(50)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_stream);
    let mut writer = stream;
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }
                continue;
            }
            Err(_) => break,
        }
        let reply = match serde_json::from_str::<DndIpcRequest>(&line) {
            Ok(request) => {
                let mut guard = broker
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                process_request(&mut guard, request)
            }
            Err(error) => DndIpcReply::Error {
                message: format!("invalid request: {error}"),
            },
        };
        let Ok(mut encoded) = serde_json::to_string(&reply) else {
            break;
        };
        encoded.push('\n');
        if writer.write_all(encoded.as_bytes()).is_err() || writer.flush().is_err() {
            break;
        }
    }
}

/// Local-IPC DnD broker server.
pub struct DndIpcServer {
    endpoint: DndIpcEndpoint,
    shutdown: Arc<AtomicBool>,
    accept_thread: Option<std::thread::JoinHandle<()>>,
    connections: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>>,
    broker: Arc<Mutex<DndBroker>>,
}

static SOCKET_COUNTER: AtomicU64 = AtomicU64::new(0);

impl DndIpcServer {
    /// Starts a server with an empty broker on a fresh local endpoint.
    pub fn start() -> io::Result<Self> {
        Self::start_with(DndBroker::new())
    }

    /// Starts a server seeded with `broker`.
    pub fn start_with(broker: DndBroker) -> io::Result<Self> {
        #[cfg(unix)]
        let endpoint = {
            let unique = SOCKET_COUNTER.fetch_add(1, Ordering::SeqCst);
            DndIpcEndpoint::Unix(std::env::temp_dir().join(format!(
                "ameui-dnd-{}-{unique}.sock",
                std::process::id()
            )))
        };
        #[cfg(not(unix))]
        let endpoint = DndIpcEndpoint::Tcp(
            std::net::TcpListener::bind("127.0.0.1:0")?
                .local_addr()?,
        );
        #[cfg(unix)]
        {
            let DndIpcEndpoint::Unix(path) = &endpoint;
            let _ = std::fs::remove_file(path);
        }
        let listener = Listener::bind(&endpoint)?;
        listener.set_nonblocking(true)?;
        let shutdown = Arc::new(AtomicBool::new(false));
        let connections: Arc<Mutex<Vec<std::thread::JoinHandle<()>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let broker = Arc::new(Mutex::new(broker));
        let accept_shutdown = Arc::clone(&shutdown);
        let accept_broker = Arc::clone(&broker);
        let accept_connections = Arc::clone(&connections);
        let accept_thread = std::thread::spawn(move || {
            while !accept_shutdown.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok(stream) => {
                        let _ = stream.set_nonblocking(false);
                        let broker = Arc::clone(&accept_broker);
                        let shutdown = Arc::clone(&accept_shutdown);
                        let handle =
                            std::thread::spawn(move || serve_connection(stream, broker, shutdown));
                        accept_connections
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push(handle);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            endpoint,
            shutdown,
            accept_thread: Some(accept_thread),
            connections,
            broker,
        })
    }

    pub fn endpoint(&self) -> &DndIpcEndpoint {
        &self.endpoint
    }

    /// Snapshot of the broker state (tests/diagnostics).
    pub fn broker_snapshot(&self) -> DndBroker {
        self.broker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Drop for DndIpcServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
        let handles: Vec<_> = self
            .connections
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .drain(..)
            .collect();
        for handle in handles {
            let _ = handle.join();
        }
        #[cfg(unix)]
        {
            let DndIpcEndpoint::Unix(path) = &self.endpoint;
            let _ = std::fs::remove_file(path);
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
            DndIpcEndpoint::Unix(path) => UnixStream::connect(path)?,
            #[cfg(not(unix))]
            DndIpcEndpoint::Tcp(address) => TcpStream::connect(address)?,
        };
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let reader_stream = stream.try_clone()?;
        Ok(Self {
            reader: BufReader::new(reader_stream),
            writer: stream,
        })
    }

    pub fn request(&mut self, request: &DndIpcRequest) -> Result<DndIpcReply, IpcError> {
        let mut encoded =
            serde_json::to_string(request).map_err(|error| IpcError::Protocol(error.to_string()))?;
        encoded.push('\n');
        self.writer.write_all(encoded.as_bytes())?;
        self.writer.flush()?;
        let mut line = String::new();
        let read = self.reader.read_line(&mut line)?;
        if read == 0 {
            return Err(IpcError::Protocol("broker closed the connection".to_owned()));
        }
        serde_json::from_str(&line).map_err(|error| IpcError::Protocol(error.to_string()))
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

    fn expect_pointer(reply: DndIpcReply, target: Option<u64>, accepted: bool) {
        assert_eq!(
            reply,
            DndIpcReply::Pointer { target, accepted },
            "unexpected pointer reply"
        );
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
}
