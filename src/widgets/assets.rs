use super::*;

pub(super) const MAX_PENDING_ASSET_DECODES: usize = 64;
pub(super) const MAX_PENDING_ASSET_DECODE_BYTES: usize = 32 * 1024 * 1024;
const MAX_ASSET_REQUEST_RETRIES: u8 = 4;
const INITIAL_ASSET_REQUEST_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone, Copy)]
pub(super) struct AssetRequestRetry {
    retries: u8,
    deadline: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) struct AssetRenderKey {
    pub(super) asset: AssetKey,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) fit: crate::view::ImageFit,
}

struct AssetDecodeJob {
    key: AssetRenderKey,
    asset: AssetData,
    result_sender: Sender<(AssetRenderKey, Result<ImageData, String>)>,
    state_context: StateContext,
}

impl AssetDecodeJob {
    fn run(self) {
        let asset_key = self.key.asset.clone();
        let result = decode_asset_data(&self.asset, self.key.width, self.key.height, self.key.fit);
        if self.result_sender.send((self.key, result)).is_ok() {
            self.state_context.asset_ready(asset_key);
        }
    }
}

#[derive(Clone)]
pub(super) struct AssetDecodePool {
    sender: SyncSender<AssetDecodeJob>,
    waiting_renderers: Arc<Mutex<Vec<StateContext>>>,
}

impl AssetDecodePool {
    pub(super) fn shared() -> Self {
        static POOL: OnceLock<AssetDecodePool> = OnceLock::new();
        POOL.get_or_init(|| Self::new(4)).clone()
    }

    fn new(worker_count: usize) -> Self {
        let worker_count = worker_count.max(1);
        let (sender, receiver) = mpsc::sync_channel::<AssetDecodeJob>(worker_count * 4);
        let receiver = Arc::new(Mutex::new(receiver));
        let waiting_renderers = Arc::new(Mutex::new(Vec::<StateContext>::new()));
        for worker_index in 0..worker_count {
            let receiver = Arc::clone(&receiver);
            let waiting_renderers = Arc::clone(&waiting_renderers);
            std::thread::Builder::new()
                .name(format!("ame-asset-decode-{worker_index}"))
                .spawn(move || {
                    loop {
                        let job = match receiver.lock() {
                            Ok(receiver) => receiver.recv(),
                            Err(_) => return,
                        };
                        match job {
                            Ok(job) => {
                                // Pair dequeue with submit's capacity check under the same
                                // lock. Otherwise a submitter can observe a full queue, then
                                // register itself after this drain and sleep forever even
                                // though the dequeue already freed a slot.
                                let waiting = waiting_renderers
                                    .lock()
                                    .unwrap_or_else(|poison| poison.into_inner())
                                    .drain(..)
                                    .collect::<Vec<_>>();
                                for state_context in waiting {
                                    state_context.notify_render();
                                }
                                job.run();
                            }
                            Err(_) => return,
                        }
                    }
                })
                .expect("failed to start Ame asset decode worker");
        }
        Self {
            sender,
            waiting_renderers,
        }
    }

    fn submit(&self, job: AssetDecodeJob) -> Result<(), AssetDecodeJob> {
        // Keep the nonblocking capacity check and waiter registration atomic
        // with respect to workers freeing queue slots and waking waiters.
        let mut waiting = self
            .waiting_renderers
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        match self.sender.try_send(job) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(job)) => {
                if !waiting
                    .iter()
                    .any(|context| context.same_runtime(&job.state_context))
                {
                    waiting.push(job.state_context.clone());
                }
                Err(job)
            }
            Err(TrySendError::Disconnected(job)) => Err(job),
        }
    }
}

/// Observable state of one opaque app-owned image asset in the widget renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetRenderStatus {
    Requested,
    Loading,
    Ready,
    Failed,
}

impl WidgetRenderer {
    pub(super) fn request_asset(&mut self, key: AssetKey) {
        if self.requested_assets.insert(key.clone()) {
            self.pending_asset_requests.push(key.clone());
            self.asset_request_retries.insert(
                key,
                AssetRequestRetry {
                    retries: 0,
                    deadline: Instant::now() + INITIAL_ASSET_REQUEST_TIMEOUT,
                },
            );
        }
    }

    pub(crate) fn next_asset_request_deadline(&self) -> Option<Instant> {
        self.asset_request_retries
            .values()
            .map(|retry| retry.deadline)
            .min()
    }

    /// Returns retry requests whose backoff expired and marks assets failed
    /// after a bounded number of attempts, so a silent host cannot leave a
    /// placeholder loading forever or keep the event loop awake indefinitely.
    pub(crate) fn expire_asset_requests(&mut self, now: Instant) -> (Vec<AssetKey>, bool) {
        let due = self
            .asset_request_retries
            .iter()
            .filter_map(|(key, retry)| (retry.deadline <= now).then_some(key.clone()))
            .collect::<Vec<_>>();
        let mut requests = Vec::new();
        let mut timed_out = false;
        for key in due {
            let Some(retry) = self.asset_request_retries.get_mut(&key) else {
                continue;
            };
            if retry.retries >= MAX_ASSET_REQUEST_RETRIES {
                self.asset_request_retries.remove(&key);
                self.asset_request_failures.insert(key);
                timed_out = true;
                continue;
            }
            retry.retries += 1;
            let delay_ms = 500_u64.saturating_mul(1_u64 << retry.retries.min(6));
            retry.deadline = now + Duration::from_millis(delay_ms);
            requests.push(key);
        }
        (requests, timed_out)
    }

    pub(super) fn resolve_asset_request(&mut self, key: &AssetKey) {
        self.asset_request_retries.remove(key);
        self.asset_request_failures.remove(key);
    }

    pub(super) fn enqueue_pending_asset_decode(
        &mut self,
        key: AssetRenderKey,
        asset: AssetData,
    ) -> bool {
        let bytes = asset.bytes.len();
        if self.pending_asset_decodes.len() >= MAX_PENDING_ASSET_DECODES
            || bytes
                > MAX_PENDING_ASSET_DECODE_BYTES.saturating_sub(self.pending_asset_decode_bytes)
            || !self.queued_asset_decodes.insert(key.clone())
        {
            return false;
        }
        self.pending_asset_decode_bytes = self.pending_asset_decode_bytes.saturating_add(bytes);
        self.pending_asset_decodes.push_back((key, asset));
        true
    }

    /// Reports whether a referenced asset is waiting for its host, decoding,
    /// ready for painting, or failed to decode.
    pub fn asset_render_status(&self, asset: &AssetKey) -> AssetRenderStatus {
        if self.asset_images.keys().any(|key| &key.asset == asset) {
            AssetRenderStatus::Ready
        } else if self.asset_request_failures.contains(asset)
            || self
                .asset_decode_failures
                .iter()
                .any(|key| &key.asset == asset)
        {
            AssetRenderStatus::Failed
        } else if self
            .asset_decode_in_flight
            .iter()
            .any(|key| &key.asset == asset)
        {
            AssetRenderStatus::Loading
        } else {
            AssetRenderStatus::Requested
        }
    }

    pub(super) fn start_asset_decode(
        &mut self,
        key: AssetRenderKey,
        asset: AssetData,
        state_context: &StateContext,
    ) -> bool {
        if self.asset_images.contains_key(&key) || self.asset_decode_failures.contains(&key) {
            return true;
        }
        if !self.asset_decode_in_flight.insert(key.clone()) {
            return true;
        }
        let job = AssetDecodeJob {
            key: key.clone(),
            asset,
            result_sender: self.asset_decode_sender.clone(),
            state_context: state_context.clone(),
        };
        if let Err(job) = self.asset_decode_pool.submit(job) {
            self.asset_decode_in_flight.remove(&key);
            self.enqueue_pending_asset_decode(job.key, job.asset);
            return false;
        }
        true
    }

    pub(super) fn cache_asset_image(&mut self, key: AssetRenderKey, image: ImageData) {
        const MAX_ASSET_CACHE_BYTES: usize = 64 * 1024 * 1024;
        const MAX_ASSET_CACHE_ENTRIES: usize = 24;
        let bytes = (key.width as usize)
            .saturating_mul(key.height as usize)
            .saturating_mul(4);
        if bytes > MAX_ASSET_CACHE_BYTES {
            return;
        }
        if self.asset_images.contains_key(&key) {
            self.asset_image_order.retain(|existing| existing != &key);
            self.asset_image_order.push_back(key);
            return;
        }
        while self.asset_images.len() >= MAX_ASSET_CACHE_ENTRIES
            || self.asset_image_bytes.saturating_add(bytes) > MAX_ASSET_CACHE_BYTES
        {
            let Some(oldest) = self.asset_image_order.pop_front() else {
                break;
            };
            if self.asset_images.remove(&oldest).is_some() {
                self.asset_image_bytes = self
                    .asset_image_bytes
                    .saturating_sub(oldest.width as usize * oldest.height as usize * 4);
            }
        }
        self.asset_image_bytes = self.asset_image_bytes.saturating_add(bytes);
        self.asset_image_order.push_back(key.clone());
        self.asset_images.insert(key, image);
    }
}

pub(super) fn paint_asset_placeholder(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    theme: &Theme,
) {
    let rect = RoundedRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.secondary_button,
        None,
        &rect,
    );
}

pub(super) fn is_alignment_reference_kind(kind: &str) -> bool {
    matches!(
        kind,
        "VStack"
            | "HStack"
            | "Stack"
            | "Wrap"
            | "ZStack"
            | "SplitPane"
            | "Grid"
            | "AdaptiveGrid"
            | "GridSpan"
            | "Center"
            | "Card"
            | "ActionCard"
            | "VirtualList"
            | "HorizontalVirtualList"
            | "ScrollView"
            | "HorizontalScrollView"
    )
}

pub(super) fn paint_asset_error(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    theme: &Theme,
) {
    let rect = RoundedRect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + width),
        f64::from(y + height),
        6.0,
    );
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        theme.destructive_button,
        None,
        &rect,
    );
}

pub(super) fn decode_asset_data(
    asset: &AssetData,
    width: u32,
    height: u32,
    fit: crate::view::ImageFit,
) -> Result<ImageData, String> {
    if asset.mime == AssetMime::Svg {
        let source = std::str::from_utf8(&asset.bytes).map_err(|error| error.to_string())?;
        return SvgRasterizer::default().rasterize(source, width, height, fit);
    }
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(&asset.bytes);
    let uri = format!("data:{};base64,{encoded}", asset.mime.as_str());
    ImageDecoder::default().decode(&uri, width, height, fit)
}

pub(super) fn collect_matching_asset_paths(
    node: &ViewNode,
    target: &AssetKey,
    ancestors: &mut Vec<crate::view::NodePath>,
    dirty: &mut HashSet<crate::view::NodePath>,
) {
    ancestors.push(node.identity.clone());
    if matches!(&node.kind, ViewKind::AssetImage { asset_id, revision, .. } if asset_id == &target.id && *revision == target.revision)
    {
        dirty.extend(ancestors.iter().cloned());
    }
    for child in &node.children {
        collect_matching_asset_paths(child, target, ancestors, dirty);
    }
    ancestors.pop();
}

/// Selects immutable leaves and static container branches for retained scenes.
/// Interactive and scrolling nodes are excluded because their paint depends on
/// state outside the view tree (pointer state, scroll offset, or focus).
pub(super) fn collect_cacheable_scene_paths(
    node: &ViewNode,
    virtual_ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
) -> HashSet<crate::view::NodePath> {
    const MAX_RETAINED_BRANCH_NODES: usize = 128;
    fn walk(
        node: &ViewNode,
        virtual_ranges: &HashMap<crate::view::NodePath, std::ops::Range<usize>>,
        paths: &mut HashSet<crate::view::NodePath>,
    ) -> Option<usize> {
        if node.children.is_empty() {
            // SelectableText looks visually static, but its retained subtree
            // must be repainted to rebuild live selection/focus hit metadata.
            let is_cacheable = matches!(
                node.kind,
                ViewKind::Text(_)
                    | ViewKind::TextSized { .. }
                    | ViewKind::StyledText { .. }
                    | ViewKind::Title(_)
                    | ViewKind::Caption(_)
                    | ViewKind::ProgressBar { .. }
                    | ViewKind::Svg { .. }
                    | ViewKind::Image { .. }
                    | ViewKind::AssetImage { .. }
            );
            if is_cacheable {
                paths.insert(node.identity.clone());
                return Some(1);
            }
            return None;
        }

        let is_static_container = matches!(
            node.kind,
            ViewKind::VStack
                | ViewKind::HStack
                | ViewKind::Stack { .. }
                | ViewKind::AlignedStack { .. }
                | ViewKind::Wrap { .. }
                | ViewKind::Grid { .. }
                | ViewKind::AdaptiveGrid { .. }
                | ViewKind::Center
                | ViewKind::Frame { .. }
                | ViewKind::RelativeFrame { .. }
                | ViewKind::RelativeWidth { .. }
                | ViewKind::AspectRatio { .. }
                | ViewKind::Grow { .. }
                | ViewKind::Aligned { .. }
                | ViewKind::MaxWidth { .. }
                | ViewKind::LayoutLimits { .. }
                | ViewKind::Padding { .. }
                | ViewKind::ForEach
                | ViewKind::KeepAlive { .. }
                | ViewKind::AnimatedVisibility
                | ViewKind::Conditional { .. }
        );
        let children = if matches!(node.kind, ViewKind::VirtualList { .. } | ViewKind::HorizontalVirtualList { .. }) {
            let range = virtual_ranges
                .get(&node.identity)
                .cloned()
                .unwrap_or(0..node.children.len().min(1));
            &node.children[range]
        } else {
            &node.children
        };
        let mut subtree_size = 1usize;
        let mut cacheable = is_static_container;
        for child in children {
            match walk(child, virtual_ranges, paths) {
                Some(child_size) => {
                    subtree_size = subtree_size.saturating_add(child_size);
                    cacheable &= subtree_size <= MAX_RETAINED_BRANCH_NODES;
                }
                None => cacheable = false,
            }
        }
        if cacheable && !children.is_empty() {
            paths.insert(node.identity.clone());
            Some(subtree_size)
        } else {
            None
        }
    }

    let mut paths = HashSet::new();
    let _ = walk(node, virtual_ranges, &mut paths);
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_shared_decode_queue_registers_each_waiting_runtime_once() {
        // A zero-capacity channel with no receiver thread gives a deterministic
        // full-queue path without depending on image decode timing.
        let (sender, _receiver) = mpsc::sync_channel(0);
        let pool = AssetDecodePool {
            sender,
            waiting_renderers: Arc::new(Mutex::new(Vec::new())),
        };
        let data = AssetData::new(AssetMime::Svg, Arc::<[u8]>::from(&b"<svg/>"[..])).unwrap();
        let context = StateContext::default();
        let result_sender = mpsc::channel().0;

        for id in ["first", "second"] {
            let job = AssetDecodeJob {
                key: AssetRenderKey {
                    asset: AssetKey::new(id, 1).unwrap(),
                    width: 8,
                    height: 8,
                    fit: crate::view::ImageFit::Contain,
                },
                asset: data.clone(),
                result_sender: result_sender.clone(),
                state_context: context.clone(),
            };
            assert!(pool.submit(job).is_err());
        }

        assert_eq!(
            pool.waiting_renderers
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .len(),
            1,
            "one blocked runtime should only receive one wake registration"
        );
    }
}
