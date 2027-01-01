//! Opt-in network-image loader slice (REQ-516).
//!
//! This is the pure, platform-agnostic core behind `Image("https://...")` /
//! `net-image`. It contains no sockets and no decoder: a host supplies a
//! [`NetFetcher`] (the in-process [`MockHttp`] is enough for tests) and drives
//! the load lifecycle explicitly. The module is opt-in in the sense that only a
//! host that constructs a [`NetImageLoader`] pays for it; the renderer core and
//! `.ame` DSL wiring are deliberately untouched here.
//!
//! Lifecycle of one URL slot:
//!
//! 1. [`NetImageLoader::load`] returns a [`RequestId`] and the slot displays a
//!    [`NetImageDisplay::Placeholder`] while the fetch is in flight.
//! 2. [`NetImageLoader::finish`] asks the fetcher for the bytes, populates both
//!    cache tiers and switches the slot to [`NetImageDisplay::Ready`].
//! 3. [`NetImageLoader::cancel`] abandons an in-flight request: the fetcher is
//!    notified, a later `finish` for that id is a no-op and nothing is cached.
//!
//! Both tiers are LRU bounded by entry count and byte count. Eviction reuses the
//! shared [`crate::memory_budget`] policy, so the same rule governs raster/SVG images
//! and network images. A disk hit is promoted into memory on the next `load`,
//! which therefore needs no fetch.
//!
//! Honest scope note: real HTTP, image decoding, and the `net-image` DSL/host
//! feature switch are pending. This module pins the state machine, cancellation
//! and cache-cap policy only; no filesystem I/O or threads are involved.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::{collections::HashMap, hash::Hash};

use crate::memory_budget::{Budget, Usage, evict_until_budget};

/// Splits an `http://` or `https://` URL into its bare host (IPv6 brackets
/// removed) and port. Rejects userinfo, whitespace, control characters,
/// backslashes, malformed IPv6, invalid ports, and numeric host forms that a
/// second URL parser (like curl's) could read as a different IPv4 address.
pub(crate) fn parse_url_authority(url: &str) -> Option<(&str, u16)> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (rest, default_port) = if let Some(rest) = url.strip_prefix("http://") {
        (rest, 80)
    } else if let Some(rest) = url.strip_prefix("https://") {
        (rest, 443)
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, tail) = bracketed.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        let port = match tail {
            "" => default_port,
            suffix => suffix.strip_prefix(':')?.parse::<u16>().ok()?,
        };
        if port == 0 {
            return None;
        }
        return Some((host, port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()?),
        None => (authority, default_port),
    };
    if port == 0 || !is_plain_host(host) {
        return None;
    }
    Some((host, port))
}

/// A host is either a canonical dotted-quad IPv4 literal or a DNS name whose
/// labels are non-empty, valid ASCII hostname characters, and whose final
/// label is not a number. curl accepts legacy numeric forms (`0177.0.0.1`,
/// `0x7f000001`, `127.1`, `2130706433`) as IP literals and bypasses
/// `--resolve` for them, so those must never reach the resolver check.
fn is_plain_host(host: &str) -> bool {
    if host.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    let labels: Vec<&str> = host.split('.').collect();
    let Some(last) = labels.last() else {
        return false;
    };
    !last.is_empty()
        && !is_numeric_label(last)
        && labels.iter().all(|label| {
            !label.is_empty()
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

fn is_numeric_label(label: &str) -> bool {
    if label.is_empty() {
        return false;
    }
    if label.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    let Some(hex) = label
        .strip_prefix("0x")
        .or_else(|| label.strip_prefix("0X"))
    else {
        return false;
    };
    !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A URL accepted by the loader. Only `https://` with a non-empty authority is
/// allowed; `http://`, `data:`, and bare paths are rejected before any fetch.
pub fn validate_net_url(url: &str) -> Result<(), NetImageError> {
    if !url.starts_with("https://") {
        return Err(NetImageError::UnsupportedUrl(url.to_owned()));
    }
    if parse_url_authority(url).is_none() {
        return Err(NetImageError::InvalidUrl(url.to_owned()));
    }
    Ok(())
}

/// Why a URL cannot be loaded at all (independent of fetch success).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetImageError {
    UnsupportedUrl(String),
    InvalidUrl(String),
    /// A cached payload is larger than the configured slot byte budget and
    /// therefore cannot be retained or painted in a slot.
    PayloadTooLarge(usize),
}

impl std::fmt::Display for NetImageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedUrl(url) => write!(formatter, "unsupported image URL: {url}"),
            Self::InvalidUrl(url) => write!(formatter, "invalid image URL: {url}"),
            Self::PayloadTooLarge(bytes) => write!(
                formatter,
                "cached image payload of {bytes} bytes exceeds the slot byte budget"
            ),
        }
    }
}

impl std::error::Error for NetImageError {}

/// Failure reported by a fetcher for a request that was in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetFetchError {
    /// The fetcher had no response for the URL.
    NoResponse,
    /// The fetcher reports a transport-level failure.
    Transport,
}

/// Opaque handle for one in-flight load. Ids are never reused within a loader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RequestId(u64);

impl RequestId {
    fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub fn get(self) -> u64 {
        self.0
    }
}

impl std::fmt::Display for RequestId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "req-{}", self.0)
    }
}

/// What a host should paint for one URL slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetImageDisplay<'a> {
    /// No ready bytes: paint the placeholder.
    Placeholder,
    /// Fetch (or cache hit) completed: paint these bytes now.
    Ready(&'a [u8]),
}

/// Explicit state of one URL slot, retained for host inspection and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetImagePhase {
    Pending(RequestId),
    Ready { id: RequestId, bytes: Vec<u8> },
    Cancelled(RequestId),
    Failed { id: RequestId, error: NetFetchError },
}

/// Result of [`NetImageLoader::load`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    /// Bytes came from memory or disk; the slot is already ready.
    Ready(RequestId),
    /// No cached bytes; the slot shows a placeholder until `finish`.
    Pending(RequestId),
}

/// Result of [`NetImageLoader::finish`] / [`NetImageLoader::fail`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishOutcome {
    /// Ready with `usize` bytes cached.
    Ready(usize),
    /// The request had already been cancelled.
    Cancelled,
    /// The fetch failed with this error.
    Failed(NetFetchError),
    /// No such in-flight request (unknown, superseded, already finished, or twice cancelled).
    Unknown,
}

/// Byte source for in-flight requests. Implement this in a real host; the mock
/// below is deterministic and performs no I/O.
pub trait NetFetcher {
    /// Hand off the response bytes for `url`, or `None` when no response exists.
    fn take(&mut self, url: &str) -> Option<Vec<u8>>;

    /// Notify the source that an in-flight request was cancelled.
    fn cancel(&mut self, url: &str);
}

/// Deterministic in-process HTTP stand-in: URLs map to scripted response bytes.
/// Cloning shares nothing; each loader gets its own scripted server.
#[derive(Clone, Debug, Default)]
pub struct MockHttp {
    responses: HashMap<String, Vec<u8>>,
    take_calls: usize,
    cancellations: Vec<String>,
}

impl MockHttp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Script the bytes returned when the request for `url` completes.
    pub fn serve(&mut self, url: impl Into<String>, bytes: impl Into<Vec<u8>>) {
        self.responses.insert(url.into(), bytes.into());
    }

    /// Number of completed fetch hand-offs (cache hits do not increment it).
    pub fn take_calls(&self) -> usize {
        self.take_calls
    }

    /// URLs whose in-flight request was cancelled, in cancellation order.
    pub fn cancellations(&self) -> &[String] {
        &self.cancellations
    }
}

impl NetFetcher for MockHttp {
    fn take(&mut self, url: &str) -> Option<Vec<u8>> {
        self.take_calls += 1;
        self.responses.remove(url)
    }

    fn cancel(&mut self, url: &str) {
        self.cancellations.push(url.to_owned());
    }
}

/// Per-tier bounds. A zero entry cap disables admission for that tier. A single
/// oversized entry is dropped instead of breaking a cap, so
/// `memory_bytes`/`disk_bytes` never exceed their limits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetImageCaps {
    pub max_memory_entries: usize,
    pub max_memory_bytes: usize,
    pub max_disk_entries: usize,
    pub max_disk_bytes: usize,
}

impl Default for NetImageCaps {
    fn default() -> Self {
        Self {
            max_memory_entries: 8,
            max_memory_bytes: 8 * 1024 * 1024,
            max_disk_entries: 32,
            max_disk_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CacheEntry {
    bytes: Vec<u8>,
    last_used: u64,
}

/// Two-tier LRU cache: decoded/raw bytes in memory plus a mock disk tier. Both
/// tiers are bounded independently; a disk hit can be promoted into memory.
#[derive(Clone, Debug)]
pub struct NetImageCache {
    memory: HashMap<String, CacheEntry>,
    disk: HashMap<String, CacheEntry>,
    clock: u64,
    caps: NetImageCaps,
}

impl Default for NetImageCache {
    fn default() -> Self {
        Self::new(NetImageCaps::default())
    }
}

impl NetImageCache {
    pub fn new(caps: NetImageCaps) -> Self {
        Self {
            memory: HashMap::new(),
            disk: HashMap::new(),
            clock: 0,
            caps,
        }
    }

    pub fn caps(&self) -> NetImageCaps {
        self.caps
    }

    pub fn memory_len(&self) -> usize {
        self.memory.len()
    }

    pub fn disk_len(&self) -> usize {
        self.disk.len()
    }

    pub fn memory_bytes(&self) -> usize {
        self.memory.values().map(|entry| entry.bytes.len()).sum()
    }

    pub fn disk_bytes(&self) -> usize {
        self.disk.values().map(|entry| entry.bytes.len()).sum()
    }

    pub fn memory_contains(&self, url: &str) -> bool {
        self.memory.contains_key(url)
    }

    pub fn disk_contains(&self, url: &str) -> bool {
        self.disk.contains_key(url)
    }

    /// Reads a memory entry and refreshes its recency stamp. When a disk copy
    /// exists it is refreshed too, so the two tiers agree on which URL is most
    /// recently used if the memory entry is later evicted.
    pub fn memory_get(&mut self, url: &str) -> Option<&[u8]> {
        let stamp = self.touch();
        if let Some(disk_entry) = self.disk.get_mut(url) {
            disk_entry.last_used = stamp;
        }
        let entry = self.memory.get_mut(url)?;
        entry.last_used = stamp;
        Some(entry.bytes.as_slice())
    }

    /// Reads a disk entry and refreshes its recency stamp.
    pub fn disk_get(&mut self, url: &str) -> Option<Vec<u8>> {
        let stamp = self.touch();
        let entry = self.disk.get_mut(url)?;
        entry.last_used = stamp;
        Some(entry.bytes.clone())
    }

    /// Inserts bytes into both tiers, evicting least-recently-used residents.
    pub fn insert(&mut self, url: impl Into<String>, bytes: Vec<u8>) {
        let url = url.into();
        self.memory_insert(&url, bytes.clone());
        self.disk_insert(&url, bytes);
    }

    fn touch(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn memory_insert(&mut self, url: &str, bytes: Vec<u8>) {
        let stamp = self.touch();
        self.memory.remove(url);
        if self.caps.max_memory_entries == 0 || bytes.len() > self.caps.max_memory_bytes {
            return;
        }
        let budget = Budget {
            max_bytes: self.caps.max_memory_bytes,
            max_entries: self.caps.max_memory_entries,
        };
        for victim in lru_victims(&self.memory, budget, bytes.len()) {
            self.memory.remove(&victim);
        }
        self.memory.insert(
            url.to_owned(),
            CacheEntry {
                bytes,
                last_used: stamp,
            },
        );
    }

    fn disk_insert(&mut self, url: &str, bytes: Vec<u8>) {
        let stamp = self.touch();
        self.disk.remove(url);
        if self.caps.max_disk_entries == 0 || bytes.len() > self.caps.max_disk_bytes {
            return;
        }
        let budget = Budget {
            max_bytes: self.caps.max_disk_bytes,
            max_entries: self.caps.max_disk_entries,
        };
        for victim in lru_victims(&self.disk, budget, bytes.len()) {
            self.disk.remove(&victim);
        }
        self.disk.insert(
            url.to_owned(),
            CacheEntry {
                bytes,
                last_used: stamp,
            },
        );
    }
}

fn lru_victims<K: Clone + Eq + Hash>(
    entries: &HashMap<K, CacheEntry>,
    budget: Budget,
    incoming_bytes: usize,
) -> Vec<K> {
    let usage: Vec<Usage<K>> = entries
        .iter()
        .map(|(key, entry)| (key.clone(), entry.bytes.len(), entry.last_used))
        .collect();
    evict_until_budget(&usage, budget, incoming_bytes)
}

/// Host-facing controller for `Image("https://...")` slots. All transitions
/// are explicit and synchronous, which makes fetch completion and cancellation
/// deterministic under test.
pub struct NetImageLoader<F: NetFetcher> {
    fetcher: F,
    cache: NetImageCache,
    slots: HashMap<String, NetImagePhase>,
    slot_order: HashMap<String, u64>,
    slot_clock: u64,
    max_slot_entries: Option<usize>,
    max_slot_bytes: Option<usize>,
    pending: HashMap<RequestId, String>,
    next_id: u64,
}

impl NetImageLoader<MockHttp> {
    /// Convenience constructor for tests and mock-backed hosts.
    pub fn with_mock(mock: MockHttp) -> Self {
        Self::new(mock)
    }
}

impl<F: NetFetcher> NetImageLoader<F> {
    pub fn new(fetcher: F) -> Self {
        Self::with_cache(fetcher, NetImageCache::default())
    }

    pub fn with_caps(fetcher: F, caps: NetImageCaps) -> Self {
        Self::with_cache(fetcher, NetImageCache::new(caps))
    }

    fn with_cache(fetcher: F, cache: NetImageCache) -> Self {
        Self {
            fetcher,
            cache,
            slots: HashMap::new(),
            slot_order: HashMap::new(),
            slot_clock: 0,
            max_slot_entries: None,
            max_slot_bytes: None,
            pending: HashMap::new(),
            next_id: 1,
        }
    }

    /// Configures independent entry and byte caps for retained image slots
    /// (`#1418`). When exceeded, oldest non-pending slots are evicted.
    pub fn set_slot_budget(&mut self, max_entries: usize, max_bytes: usize) {
        self.max_slot_entries = Some(max_entries);
        self.max_slot_bytes = Some(max_bytes);
        self.evict_slots_for("", 0);
    }

    /// Number of retained URL slots across all phases.
    pub fn slot_len(&self) -> usize {
        self.slots.len()
    }

    /// Total payload bytes retained across all `Ready` slots.
    pub fn slot_bytes(&self) -> usize {
        self.slots
            .values()
            .map(|phase| match phase {
                NetImagePhase::Ready { bytes, .. } => bytes.len(),
                _ => 0,
            })
            .sum()
    }

    /// Number of active in-flight pending requests.
    pub fn pending_len(&self) -> usize {
        self.pending.len()
    }

    /// Releases/unmounts a URL slot and cancels any in-flight request for it.
    /// Returns `true` if a slot existed for `url`.
    pub fn release(&mut self, url: &str) -> bool {
        self.slot_order.remove(url);
        let Some(phase) = self.slots.remove(url) else {
            return false;
        };
        if let NetImagePhase::Pending(old_id) = phase
            && self.pending.remove(&old_id).is_some()
        {
            self.fetcher.cancel(url);
        }
        true
    }

    /// Drops retained `Cancelled` and `Failed` terminal slot metadata.
    /// Returns the number of slots removed.
    pub fn prune_terminal_slots(&mut self) -> usize {
        let keys: Vec<String> = self
            .slots
            .iter()
            .filter_map(|(url, phase)| match phase {
                NetImagePhase::Cancelled(_) | NetImagePhase::Failed { .. } => Some(url.clone()),
                _ => None,
            })
            .collect();
        let count = keys.len();
        for key in keys {
            self.slots.remove(&key);
            self.slot_order.remove(&key);
        }
        count
    }

    fn issue_id(&mut self) -> RequestId {
        let id = RequestId::new(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn touch_slot(&mut self, url: &str) {
        self.slot_clock = self.slot_clock.saturating_add(1);
        self.slot_order.insert(url.to_owned(), self.slot_clock);
    }

    fn is_current(&self, url: &str, id: RequestId) -> bool {
        self.slots.get(url).and_then(NetImagePhase::id) == Some(id)
    }

    fn supersede_pending(&mut self, url: &str) {
        if let Some(NetImagePhase::Pending(old_id)) = self.slots.get(url) {
            let old_id = *old_id;
            self.pending.remove(&old_id);
        }
    }

    fn evict_slots_for(&mut self, incoming_url: &str, incoming_bytes: usize) {
        let (Some(max_entries), Some(max_bytes)) = (self.max_slot_entries, self.max_slot_bytes)
        else {
            return;
        };
        let mut usage: Vec<Usage<String>> = self
            .slots
            .iter()
            .filter(|(url, phase)| {
                url.as_str() != incoming_url && !matches!(phase, NetImagePhase::Pending(_))
            })
            .map(|(url, phase)| {
                let bytes = match phase {
                    NetImagePhase::Ready { bytes, .. } => bytes.len(),
                    _ => 0,
                };
                let stamp = self.slot_order.get(url).copied().unwrap_or(0);
                (url.clone(), bytes, stamp)
            })
            .collect();
        // Reserve one slot if we are inserting a new entry.
        let budget = Budget {
            max_bytes,
            max_entries,
        };
        if incoming_url.is_empty() {
            // Post-hoc trim: no incoming entry is being added.
            if usage.is_empty() {
                return;
            }
            let total_entries = self.slots.len();
            let total_bytes = self.slot_bytes();
            if total_entries <= max_entries && total_bytes <= max_bytes {
                return;
            }
            usage.sort_by_key(|(_, _, stamp)| *stamp);
            let mut entries_left = total_entries;
            let mut bytes_left = total_bytes;
            for (key, bytes, _) in usage {
                if entries_left <= max_entries && bytes_left <= max_bytes {
                    break;
                }
                self.slots.remove(&key);
                self.slot_order.remove(&key);
                entries_left = entries_left.saturating_sub(1);
                bytes_left = bytes_left.saturating_sub(bytes);
            }
            return;
        }
        for victim in evict_until_budget(&usage, budget, incoming_bytes) {
            self.slots.remove(&victim);
            self.slot_order.remove(&victim);
        }
    }

    /// Starts loading `url`, or promotes an existing memory/disk cache hit.
    /// Any previously pending request for the same `url` is superseded so its
    /// late completion, failure, or cancellation cannot overwrite this slot.
    pub fn load(&mut self, url: impl Into<String>) -> Result<LoadOutcome, NetImageError> {
        let url = url.into();
        validate_net_url(&url)?;
        self.supersede_pending(&url);
        let id = self.issue_id();

        if let Some(bytes) = self.cache.memory_get(&url) {
            let bytes = bytes.to_vec();
            let len = bytes.len();
            if !self.admit_ready_slot(id, &url, bytes) {
                return Err(NetImageError::PayloadTooLarge(len));
            }
            return Ok(LoadOutcome::Ready(id));
        }
        if let Some(bytes) = self.cache.disk_get(&url) {
            self.cache.memory_insert(&url, bytes.clone());
            let len = bytes.len();
            if !self.admit_ready_slot(id, &url, bytes) {
                return Err(NetImageError::PayloadTooLarge(len));
            }
            return Ok(LoadOutcome::Ready(id));
        }

        self.slots.insert(url.clone(), NetImagePhase::Pending(id));
        self.touch_slot(&url);
        self.pending.insert(id, url);
        Ok(LoadOutcome::Pending(id))
    }

    /// Completes an in-flight request from the fetcher. Cancelled, superseded,
    /// finished, and unknown ids are ignored rather than overwriting a later load.
    pub fn finish(&mut self, id: RequestId) -> FinishOutcome {
        let Some(url) = self.pending.get(&id).cloned() else {
            return self.terminal_outcome(id);
        };
        if !self.is_current(&url, id) {
            self.pending.remove(&id);
            return FinishOutcome::Unknown;
        }
        match self.fetcher.take(&url) {
            Some(bytes) => self.deliver(id, &url, bytes),
            None => self.fail(id, NetFetchError::NoResponse),
        }
    }

    /// Marks an in-flight request as failed without caching anything.
    pub fn fail(&mut self, id: RequestId, error: NetFetchError) -> FinishOutcome {
        let Some(url) = self.pending.remove(&id) else {
            return self.terminal_outcome(id);
        };
        if !self.is_current(&url, id) {
            return FinishOutcome::Unknown;
        }
        self.slots
            .insert(url.clone(), NetImagePhase::Failed { id, error });
        self.touch_slot(&url);
        self.evict_slots_for("", 0);
        FinishOutcome::Failed(error)
    }

    /// Cancels an in-flight request and notifies the fetcher. Returns `false`
    /// for an id that is not in flight (superseded, double cancel, or after completion).
    pub fn cancel(&mut self, id: RequestId) -> bool {
        let Some(url) = self.pending.remove(&id) else {
            return false;
        };
        if !self.is_current(&url, id) {
            return false;
        }
        self.fetcher.cancel(&url);
        self.slots.insert(url.clone(), NetImagePhase::Cancelled(id));
        self.touch_slot(&url);
        self.evict_slots_for("", 0);
        true
    }

    fn deliver(&mut self, id: RequestId, url: &str, bytes: Vec<u8>) -> FinishOutcome {
        self.pending.remove(&id);
        if !self.is_current(url, id) {
            return FinishOutcome::Unknown;
        }
        let len = bytes.len();
        self.cache.insert(url, bytes.clone());
        if self.admit_ready_slot(id, url, bytes) {
            FinishOutcome::Ready(len)
        } else {
            FinishOutcome::Failed(NetFetchError::Transport)
        }
    }

    fn admit_ready_slot(&mut self, id: RequestId, url: &str, bytes: Vec<u8>) -> bool {
        let len = bytes.len();
        if self.max_slot_bytes.is_some_and(|max| len > max) {
            self.evict_slots_for(url, 0);
            self.slots.insert(
                url.to_owned(),
                NetImagePhase::Failed {
                    id,
                    error: NetFetchError::Transport,
                },
            );
            self.touch_slot(url);
            return false;
        }
        self.evict_slots_for(url, len);
        if self.max_slot_entries == Some(0) {
            self.slots.insert(
                url.to_owned(),
                NetImagePhase::Failed {
                    id,
                    error: NetFetchError::Transport,
                },
            );
            self.touch_slot(url);
            return false;
        }
        self.slots
            .insert(url.to_owned(), NetImagePhase::Ready { id, bytes });
        self.touch_slot(url);
        true
    }

    fn terminal_outcome(&self, id: RequestId) -> FinishOutcome {
        match self.slots.values().find(|phase| phase.id() == Some(id)) {
            Some(NetImagePhase::Cancelled(_)) => FinishOutcome::Cancelled,
            Some(NetImagePhase::Failed { error, .. }) => FinishOutcome::Failed(*error),
            _ => FinishOutcome::Unknown,
        }
    }

    pub fn phase(&self, url: &str) -> Option<&NetImagePhase> {
        self.slots.get(url)
    }

    /// The paint decision for a slot: placeholder until ready bytes exist.
    pub fn display(&self, url: &str) -> NetImageDisplay<'_> {
        match self.slots.get(url) {
            Some(NetImagePhase::Ready { bytes, .. }) => NetImageDisplay::Ready(bytes),
            _ => NetImageDisplay::Placeholder,
        }
    }

    pub fn cache(&self) -> &NetImageCache {
        &self.cache
    }

    pub fn fetcher(&self) -> &F {
        &self.fetcher
    }

    /// Mutable handle used by hosts to script a mock or configure a real
    /// fetcher after construction.
    pub fn fetcher_mut(&mut self) -> &mut F {
        &mut self.fetcher
    }
}

impl NetImagePhase {
    fn id(&self) -> Option<RequestId> {
        match self {
            Self::Pending(id) | Self::Cancelled(id) => Some(*id),
            Self::Ready { id, .. } | Self::Failed { id, .. } => Some(*id),
        }
    }
}

#[cfg(test)]
mod tests;
