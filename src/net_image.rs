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
//! shared [`memory_budget`] policy, so the same rule governs raster/SVG images
//! and network images. A disk hit is promoted into memory on the next `load`,
//! which therefore needs no fetch.
//!
//! Honest scope note: real HTTP, image decoding, and the `net-image` DSL/host
//! feature switch are pending. This module pins the state machine, cancellation
//! and cache-cap policy only; no filesystem I/O or threads are involved.

use std::{collections::HashMap, hash::Hash};

use crate::memory_budget::{Budget, Usage, evict_until_budget};

/// A URL accepted by the loader. Only `https://` with a non-empty authority is
/// allowed; `http://`, `data:`, and bare paths are rejected before any fetch.
pub fn validate_net_url(url: &str) -> Result<(), NetImageError> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(NetImageError::UnsupportedUrl(url.to_owned()));
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.chars().any(char::is_whitespace) {
        return Err(NetImageError::InvalidUrl(url.to_owned()));
    }
    Ok(())
}

/// Why a URL cannot be loaded at all (independent of fetch success).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetImageError {
    UnsupportedUrl(String),
    InvalidUrl(String),
}

impl std::fmt::Display for NetImageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedUrl(url) => write!(formatter, "unsupported image URL: {url}"),
            Self::InvalidUrl(url) => write!(formatter, "invalid image URL: {url}"),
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
    /// No such in-flight request (unknown, already finished, or twice cancelled).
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

/// Per-tier bounds. A single oversized entry is dropped instead of breaking a
/// cap, so `memory_bytes`/`disk_bytes` never exceed their limits.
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
        if bytes.len() > self.caps.max_memory_bytes {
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
        if bytes.len() > self.caps.max_disk_bytes {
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
            pending: HashMap::new(),
            next_id: 1,
        }
    }

    fn issue_id(&mut self) -> RequestId {
        let id = RequestId::new(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Starts loading `url`, or promotes an existing memory/disk cache hit.
    pub fn load(&mut self, url: impl Into<String>) -> Result<LoadOutcome, NetImageError> {
        let url = url.into();
        validate_net_url(&url)?;
        let id = self.issue_id();

        if let Some(bytes) = self.cache.memory_get(&url) {
            let bytes = bytes.to_vec();
            self.slots.insert(url, NetImagePhase::Ready { id, bytes });
            return Ok(LoadOutcome::Ready(id));
        }
        if let Some(bytes) = self.cache.disk_get(&url) {
            self.cache.memory_insert(&url, bytes.clone());
            self.slots.insert(url, NetImagePhase::Ready { id, bytes });
            return Ok(LoadOutcome::Ready(id));
        }

        self.slots.insert(url.clone(), NetImagePhase::Pending(id));
        self.pending.insert(id, url);
        Ok(LoadOutcome::Pending(id))
    }

    /// Completes an in-flight request from the fetcher. Cancelled, finished,
    /// and unknown ids are ignored rather than overwriting a later load.
    pub fn finish(&mut self, id: RequestId) -> FinishOutcome {
        let Some(url) = self.pending.get(&id).cloned() else {
            return self.terminal_outcome(id);
        };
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
        self.slots.insert(url, NetImagePhase::Failed { id, error });
        FinishOutcome::Failed(error)
    }

    /// Cancels an in-flight request and notifies the fetcher. Returns `false`
    /// for an id that is not in flight (double cancel or after completion).
    pub fn cancel(&mut self, id: RequestId) -> bool {
        let Some(url) = self.pending.remove(&id) else {
            return false;
        };
        self.fetcher.cancel(&url);
        self.slots.insert(url, NetImagePhase::Cancelled(id));
        true
    }

    fn deliver(&mut self, id: RequestId, url: &str, bytes: Vec<u8>) -> FinishOutcome {
        self.pending.remove(&id);
        self.cache.insert(url, bytes.clone());
        self.slots.insert(
            url.to_owned(),
            NetImagePhase::Ready {
                id,
                bytes: bytes.clone(),
            },
        );
        FinishOutcome::Ready(bytes.len())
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
mod tests {
    use super::*;

    const A: &str = "https://images.test/a.png";
    const B: &str = "https://images.test/b.png";
    const C: &str = "https://images.test/c.png";

    fn mock_serving<'a>(urls: impl IntoIterator<Item = &'a str>) -> MockHttp {
        let mut mock = MockHttp::new();
        for (index, url) in urls.into_iter().enumerate() {
            mock.serve(url, vec![index as u8 + 1; 4]);
        }
        mock
    }

    /// Discriminating pin for the completion condition: a slot starts on the
    /// placeholder, and completing the mock fetch both paints the bytes and
    /// populates the memory and disk caches. Removing the `deliver` transition
    /// or either cache write fails this test.
    #[test]
    fn completed_mock_fetch_switches_placeholder_to_ready_and_populates_cache() {
        let mut mock = mock_serving([A]);
        mock.serve(A, vec![9, 8, 7]);
        let mut loader = NetImageLoader::with_mock(mock);

        let LoadOutcome::Pending(id) = loader.load(A).expect("https URL loads") else {
            panic!("uncached URL must start pending");
        };
        assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
        assert!(!loader.cache().memory_contains(A));
        assert!(!loader.cache().disk_contains(A));

        assert_eq!(loader.finish(id), FinishOutcome::Ready(3));
        assert_eq!(loader.display(A), NetImageDisplay::Ready(&[9, 8, 7]));
        assert_eq!(
            loader.phase(A),
            Some(&NetImagePhase::Ready {
                id,
                bytes: vec![9, 8, 7]
            })
        );
        assert!(loader.cache().memory_contains(A));
        assert!(loader.cache().disk_contains(A));
        assert_eq!(loader.cache().memory_bytes(), 3);
        assert_eq!(loader.fetcher().take_calls(), 1);
    }

    /// Discriminating pin for cancellation: the fetcher is notified, a later
    /// completion of the cancelled id cannot flip the slot to Ready or fill a
    /// cache, and a double cancel is a no-op. Deleting the pending removal or
    /// the slot overwrite each fail a different assertion here.
    #[test]
    fn cancelled_request_never_becomes_ready_and_is_not_cached() {
        let loader = NetImageLoader::with_mock(mock_serving([A]));
        let mut loader = loader;
        let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
            panic!("first load is pending");
        };

        assert!(loader.cancel(id));
        assert_eq!(loader.phase(A), Some(&NetImagePhase::Cancelled(id)));
        assert_eq!(loader.fetcher().cancellations(), &[A.to_owned()]);
        assert_eq!(loader.finish(id), FinishOutcome::Cancelled);
        assert!(!loader.cancel(id), "cancelling twice is a no-op");
        assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
        assert!(!loader.cache().memory_contains(A));
        assert!(!loader.cache().disk_contains(A));
        assert_eq!(loader.fetcher().take_calls(), 0, "no fetch was handed off");
    }

    /// Discriminating pin for the cache cap: with room for two entries, loading
    /// a third evicts the least recently used one. Re-touching B before the
    /// fourth insert must move the victim from A to C, which separates LRU from
    /// FIFO. Both memory and disk tiers honor the same rule.
    #[test]
    fn lru_cap_evicts_least_recently_used_entry_in_both_tiers() {
        let caps = NetImageCaps {
            max_memory_entries: 2,
            max_memory_bytes: 1_000,
            max_disk_entries: 2,
            max_disk_bytes: 1_000,
        };
        let mut loader = NetImageLoader::with_caps(mock_serving([A, B, C]), caps);
        for url in [A, B, C] {
            let LoadOutcome::Pending(id) = loader.load(url).unwrap() else {
                panic!("{url} is not cached yet");
            };
            assert_eq!(loader.finish(id), FinishOutcome::Ready(4));
        }
        assert_eq!(loader.cache().memory_len(), 2);
        assert_eq!(loader.cache().disk_len(), 2);
        assert!(
            !loader.cache().memory_contains(A),
            "A is least recently used"
        );
        assert!(!loader.cache().disk_contains(A));

        // A cache hit on B refreshes its recency without a fetch.
        assert_eq!(
            loader.load(B).unwrap(),
            LoadOutcome::Ready(loader.phase(B).unwrap().id().unwrap())
        );
        assert_eq!(loader.fetcher().take_calls(), 3);

        let d = "https://images.test/d.png";
        loader.fetcher_mut().serve(d, vec![4; 4]);
        let LoadOutcome::Pending(id) = loader.load(d).unwrap() else {
            panic!("D is not cached yet");
        };
        loader.finish(id);
        assert!(
            !loader.cache().memory_contains(C),
            "C is now the LRU victim"
        );
        assert!(!loader.cache().disk_contains(C));
        assert!(loader.cache().memory_contains(B), "touched B survives");
        assert_eq!(loader.cache().memory_len(), 2);
        assert_eq!(loader.cache().disk_len(), 2);
    }

    /// A byte-bound tier drops the oldest entry until the incoming bytes fit,
    /// and refuses a single entry larger than the cap instead of exceeding it.
    #[test]
    fn byte_cap_is_honored_and_oversized_entry_is_not_cached() {
        let caps = NetImageCaps {
            max_memory_entries: 16,
            max_memory_bytes: 10,
            max_disk_entries: 16,
            max_disk_bytes: 10,
        };
        let mut cache = NetImageCache::new(caps);
        cache.insert(A, vec![0; 6]);
        cache.insert(B, vec![0; 6]);
        assert!(!cache.memory_contains(A));
        assert_eq!(cache.memory_bytes(), 6);
        assert_eq!(cache.disk_bytes(), 6);

        cache.insert(C, vec![0; 11]);
        assert!(!cache.memory_contains(C));
        assert!(!cache.disk_contains(C));
        assert!(cache.memory_bytes() <= caps.max_memory_bytes);
        assert!(cache.disk_bytes() <= caps.max_disk_bytes);
    }

    /// After memory eviction, a disk hit promotes the bytes without any new
    /// fetch: `load` returns Ready and the slot paints immediately.
    #[test]
    fn disk_hit_promotes_to_memory_without_fetching_again() {
        let caps = NetImageCaps {
            max_memory_entries: 1,
            max_memory_bytes: 1_000,
            max_disk_entries: 2,
            max_disk_bytes: 1_000,
        };
        let mut loader = NetImageLoader::with_caps(mock_serving([A, B]), caps);
        for url in [A, B] {
            let LoadOutcome::Pending(id) = loader.load(url).unwrap() else {
                panic!("{url} is not cached yet");
            };
            loader.finish(id);
        }
        assert!(!loader.cache().memory_contains(A));
        assert!(loader.cache().disk_contains(A));

        assert_eq!(
            loader.load(A).unwrap(),
            LoadOutcome::Ready(loader.phase(A).unwrap().id().unwrap())
        );
        assert_eq!(loader.display(A), NetImageDisplay::Ready(&[1; 4]));
        assert!(loader.cache().memory_contains(A));
        assert_eq!(loader.fetcher().take_calls(), 2, "no third fetch occurred");
    }

    #[test]
    fn only_https_urls_with_an_authority_are_accepted() {
        assert!(validate_net_url(A).is_ok());
        assert_eq!(
            validate_net_url("http://images.test/a.png"),
            Err(NetImageError::UnsupportedUrl(
                "http://images.test/a.png".into()
            ))
        );
        assert_eq!(
            validate_net_url("data:image/png;base64,AAAA"),
            Err(NetImageError::UnsupportedUrl(
                "data:image/png;base64,AAAA".into()
            ))
        );
        assert!(matches!(
            validate_net_url("https:///a.png"),
            Err(NetImageError::InvalidUrl(_))
        ));
        assert!(matches!(
            validate_net_url("https://bad host/a.png"),
            Err(NetImageError::InvalidUrl(_))
        ));

        let mut loader = NetImageLoader::with_mock(MockHttp::new());
        assert!(loader.load("http://images.test/a.png").is_err());
        assert_eq!(loader.phase(A), None);
    }

    #[test]
    fn failed_fetch_reports_failure_and_caches_nothing() {
        let mut loader = NetImageLoader::with_mock(MockHttp::new());
        let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
            panic!("first load is pending");
        };
        assert_eq!(
            loader.finish(id),
            FinishOutcome::Failed(NetFetchError::NoResponse)
        );
        assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
        assert_eq!(loader.cache().memory_len(), 0);
        assert_eq!(loader.cache().disk_len(), 0);
    }

    #[test]
    fn overwriting_url_enforces_byte_caps_and_evicts() {
        let caps = NetImageCaps {
            max_memory_entries: 4,
            max_memory_bytes: 10,
            max_disk_entries: 4,
            max_disk_bytes: 10,
        };
        let mut cache = NetImageCache::new(caps);
        cache.insert("https://a.example/1.png", vec![1; 4]);
        cache.insert("https://a.example/2.png", vec![2; 4]);
        cache.insert("https://a.example/1.png", vec![3; 8]);
        assert!(cache.memory_bytes() <= 10);
        assert!(cache.disk_bytes() <= 10);
        assert!(!cache.memory_contains("https://a.example/2.png"));

        cache.insert("https://a.example/1.png", vec![4; 11]);
        assert!(!cache.memory_contains("https://a.example/1.png"));
        assert!(cache.memory_bytes() <= 10);
    }
}
