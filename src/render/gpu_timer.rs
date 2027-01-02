//! Real `wgpu::QuerySet` GPU timestamp ring for non-blocking per-frame pass
//! timing, with automatic fallback to host timing on adapters that lack
//! `TIMESTAMP_QUERY | TIMESTAMP_QUERY_INSIDE_ENCODERS`.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use vello::wgpu::{
    Buffer, BufferDescriptor, BufferUsages, CommandEncoder, Device, Features, MapMode, PollType,
    QuerySet, QuerySetDescriptor, QueryType, Queue,
};

use crate::gpu_profile::{GPU_TIMING_SOURCE_HOST, GPU_TIMING_SOURCE_QUERY, GpuPass};

const RING_SLOTS: usize = 2;
const QUERY_COUNT: u32 = 2;
const QUERY_BYTE_SIZE: u64 = (QUERY_COUNT as u64) * 8;

struct RingSlot {
    staging: Buffer,
    in_flight: bool,
    map_pending: bool,
    ready: Arc<AtomicBool>,
    map_ok: Arc<AtomicBool>,
}

/// Double-buffered `wgpu::QuerySet` timestamp ring.
pub struct GpuTimestampPool {
    query_set: QuerySet,
    resolve_buf: Buffer,
    slots: [RingSlot; RING_SLOTS],
    write_cursor: usize,
    read_cursor: usize,
    last_gpu_pass: Option<GpuPass>,
}

impl GpuTimestampPool {
    /// Returns `Some(pool)` when `device` supports encoder timestamp queries,
    /// or `None` when the adapter does not expose them.
    pub fn new_if_supported(device: &Device) -> Option<Self> {
        let required = Features::TIMESTAMP_QUERY | Features::TIMESTAMP_QUERY_INSIDE_ENCODERS;
        if !device.features().contains(required) {
            return None;
        }
        let query_set = device.create_query_set(&QuerySetDescriptor {
            label: Some("ame-ui gpu timestamp queries"),
            ty: QueryType::Timestamp,
            count: QUERY_COUNT,
        });
        let resolve_buf = device.create_buffer(&BufferDescriptor {
            label: Some("ame-ui gpu timestamp resolve"),
            size: QUERY_BYTE_SIZE,
            usage: BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let make_slot = |idx: usize| RingSlot {
            staging: device.create_buffer(&BufferDescriptor {
                label: Some(if idx == 0 {
                    "ame-ui gpu timestamp staging 0"
                } else {
                    "ame-ui gpu timestamp staging 1"
                }),
                size: QUERY_BYTE_SIZE,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            in_flight: false,
            map_pending: false,
            ready: Arc::new(AtomicBool::new(false)),
            map_ok: Arc::new(AtomicBool::new(false)),
        };
        Some(Self {
            query_set,
            resolve_buf,
            slots: [make_slot(0), make_slot(1)],
            write_cursor: 0,
            read_cursor: 0,
            last_gpu_pass: None,
        })
    }

    /// Converts raw GPU timestamp ticks into nanoseconds using `period_ns_per_tick`.
    pub(crate) fn ticks_to_ns(ticks: u64, period_ns_per_tick: f32) -> u64 {
        if !period_ns_per_tick.is_finite() || period_ns_per_tick <= 0.0 {
            return 0;
        }
        let ns = (ticks as f64) * f64::from(period_ns_per_tick);
        if !ns.is_finite() || ns <= 0.0 {
            0
        } else {
            ns.min(u64::MAX as f64).round() as u64
        }
    }

    /// Non-blocking poll of any completed previous frame timestamp readback.
    /// Returns only a pass completed during this call; a previously recorded
    /// pass is kept for [`Self::timing_source`] but is not re-reported.
    pub fn poll_completed(&mut self, device: &Device, queue: &Queue) -> Option<GpuPass> {
        let _ = device.poll(PollType::Poll);
        let period = queue.get_timestamp_period();
        let mut completed = None;
        for _ in 0..RING_SLOTS {
            let slot = &mut self.slots[self.read_cursor];
            if slot.in_flight && slot.map_pending && slot.ready.load(Ordering::Acquire) {
                let ok = slot.map_ok.load(Ordering::Acquire);
                if ok {
                    if let Ok(range) = slot.staging.slice(..).get_mapped_range() {
                        if range.len() >= 16 {
                            let start_ticks =
                                u64::from_le_bytes(range[0..8].try_into().unwrap_or([0; 8]));
                            let end_ticks =
                                u64::from_le_bytes(range[8..16].try_into().unwrap_or([0; 8]));
                            let start_ns = Self::ticks_to_ns(start_ticks, period);
                            let end_ns = Self::ticks_to_ns(end_ticks, period);
                            let pass = GpuPass::new("surface_blit_gpu", start_ns, end_ns);
                            self.last_gpu_pass = Some(pass.clone());
                            completed = Some(pass);
                        }
                        drop(range);
                    }
                    // Always unmap once a successful map callback has landed,
                    // even if the readback was short: leaving the staging
                    // buffer mapped would make the next `map_async` fail.
                    slot.staging.unmap();
                }
                slot.in_flight = false;
                slot.map_pending = false;
                slot.ready.store(false, Ordering::Release);
                slot.map_ok.store(false, Ordering::Release);
                self.read_cursor = (self.read_cursor + 1) % RING_SLOTS;
            } else {
                break;
            }
        }
        completed
    }

    /// Reserves a ring slot for the current frame and writes the begin timestamp.
    /// Returns the reserved slot index when active.
    pub fn begin_encode(&mut self, encoder: &mut CommandEncoder) -> Option<usize> {
        let idx = self.write_cursor;
        if self.slots[idx].in_flight {
            return None;
        }
        encoder.write_timestamp(&self.query_set, 0);
        Some(idx)
    }

    /// Writes the end timestamp and resolves + copies into the slot staging buffer.
    pub fn end_encode(&mut self, encoder: &mut CommandEncoder, slot_idx: usize) {
        encoder.write_timestamp(&self.query_set, 1);
        encoder.resolve_query_set(&self.query_set, 0..QUERY_COUNT, &self.resolve_buf, 0);
        encoder.copy_buffer_to_buffer(
            &self.resolve_buf,
            0,
            &self.slots[slot_idx].staging,
            0,
            QUERY_BYTE_SIZE,
        );
        self.slots[slot_idx].in_flight = true;
        self.write_cursor = (slot_idx + 1) % RING_SLOTS;
    }

    /// Schedules a non-blocking async readback after `queue.submit`.
    pub fn submit_readback(&mut self, slot_idx: usize) {
        let slot = &mut self.slots[slot_idx];
        if !slot.in_flight || slot.map_pending {
            return;
        }
        slot.ready.store(false, Ordering::Release);
        slot.map_ok.store(false, Ordering::Release);
        slot.map_pending = true;
        let ready = Arc::clone(&slot.ready);
        let map_ok = Arc::clone(&slot.map_ok);
        slot.staging.slice(..).map_async(MapMode::Read, move |res| {
            map_ok.store(res.is_ok(), Ordering::Release);
            ready.store(true, Ordering::Release);
        });
    }

    /// Timing source label matching whether a real hardware GPU pass was read back.
    pub fn timing_source(&self) -> &'static str {
        if self.last_gpu_pass.is_some() {
            GPU_TIMING_SOURCE_QUERY
        } else {
            GPU_TIMING_SOURCE_HOST
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_to_ns_handles_valid_and_hostile_periods() {
        assert_eq!(GpuTimestampPool::ticks_to_ns(1000, 1.0), 1000);
        assert_eq!(GpuTimestampPool::ticks_to_ns(1000, 12.5), 12_500);
        assert_eq!(GpuTimestampPool::ticks_to_ns(1000, 0.0), 0);
        assert_eq!(GpuTimestampPool::ticks_to_ns(1000, -1.0), 0);
        assert_eq!(GpuTimestampPool::ticks_to_ns(1000, f32::NAN), 0);
    }

    #[test]
    fn completed_timestamp_pass_is_reported_only_once() {
        let mut context = vello::util::RenderContext::new();
        let Some(dev_id) = pollster::block_on(context.device(None)) else {
            return;
        };
        let device = &context.devices[dev_id].device;
        let queue = &context.devices[dev_id].queue;
        let Some(mut pool) = GpuTimestampPool::new_if_supported(device) else {
            return;
        };
        let mut encoder = device.create_command_encoder(&vello::wgpu::CommandEncoderDescriptor {
            label: Some("gpu timer test encoder"),
        });
        let Some(slot) = pool.begin_encode(&mut encoder) else {
            return;
        };
        pool.end_encode(&mut encoder, slot);
        queue.submit([encoder.finish()]);
        pool.submit_readback(slot);
        let _ = device.poll(PollType::wait_indefinitely());
        let first = pool.poll_completed(device, queue);
        assert!(
            first.is_some(),
            "a completed timestamp readback must yield a GpuPass"
        );
        assert!(
            pool.poll_completed(device, queue).is_none(),
            "a stale timestamp pass must not be reported on later polls"
        );
    }

    #[test]
    fn pool_initializes_or_falls_back_cleanly_on_adapter() {
        let mut context = vello::util::RenderContext::new();
        let Some(dev_id) = pollster::block_on(context.device(None)) else {
            return;
        };
        let device = &context.devices[dev_id].device;
        let queue = &context.devices[dev_id].queue;
        if let Some(mut pool) = GpuTimestampPool::new_if_supported(device) {
            assert_eq!(pool.timing_source(), GPU_TIMING_SOURCE_HOST);
            assert!(pool.poll_completed(device, queue).is_none());
        }
    }
}
