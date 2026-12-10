//! Stale-result gate for text measurements (REQ-019 residual).
//!
//! Text measurement is being reshaped into a background producer. Until that
//! producer exists, this module isolates the *policy* half of the problem as a
//! pure, deterministic gate: a monotonically increasing generation decides
//! which in-flight measurement is current, and a short TTL forgets requests
//! whose result never arrives. It deliberately does no shaping, scheduling, or
//! I/O of its own.
//!
//! The model mirrors `TaskScope::spawn_latest` / `take_latest_result`: issuing
//! a new request supersedes the previous one for the same text+weight lane
//! (including a different wrap width), and a result may be applied only once,
//! while it is still the current generation and has not expired.

#![allow(dead_code)] // async text-measure producer is still pending (REQ-019 residual)

use crate::wasm_time::Instant;
use std::collections::HashMap;
use std::time::Duration;

use crate::view::TextWeight;

/// How long an unclaimed measurement request stays valid.
pub(crate) const MEASURE_TTL: Duration = Duration::from_millis(750);

/// Opaque, monotonically increasing token identifying one measurement request.
///
/// A result is only usable while its generation still matches the live entry
/// in the gate. The counter wraps only after `u64::MAX` requests, which is
/// beyond any realistic UI session; equality, not ordering, drives the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Generation(u64);

/// Identity of a single text measurement: the text, its wrap/bucket width,
/// and the requested weight. This matches the cache key shape used by the
/// widget renderer (`(text, width, weight)`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct MeasureKey {
    pub(crate) text: String,
    pub(crate) width: u32,
    pub(crate) weight: u32,
}

impl MeasureKey {
    pub(crate) fn new(text: impl Into<String>, width: u32, weight: TextWeight) -> Self {
        Self {
            text: text.into(),
            width,
            weight: weight as u32,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    generation: Generation,
    requested_at: Instant,
}

/// A coalescing / TTL gate over text-measurement requests.
///
/// Pending requests are tracked per [`MeasureKey`], but a new request bumps a
/// single monotonic generation and supersedes earlier requests in the same
/// text+weight lane. Only the surviving, current generation's result may be
/// taken, and entries are forgotten once their TTL lapses.
#[derive(Debug)]
pub(crate) struct TextMeasureGate {
    next_gen: u64,
    pending: HashMap<MeasureKey, Pending>,
    ttl: Duration,
}

impl Default for TextMeasureGate {
    fn default() -> Self {
        Self {
            next_gen: 0,
            pending: HashMap::new(),
            ttl: MEASURE_TTL,
        }
    }
}

impl TextMeasureGate {
    /// Register a new measurement request and return its generation.
    ///
    /// Any earlier request for the same `text` + `weight` (at any width) is
    /// superseded: its result can no longer be taken, which is exactly the
    /// "superseded width" case when a re-layout changes the available width.
    pub(crate) fn request(&mut self, key: &MeasureKey, now: Instant) -> Generation {
        self.next_gen = self.next_gen.wrapping_add(1);
        let generation = Generation(self.next_gen);

        // Latest request wins within the lane: drop any pending measurement
        // for this text+weight so an older width's late result is stale.
        self.pending
            .retain(|k, _| !(k.text == key.text && k.weight == key.weight));

        self.pending.insert(
            key.clone(),
            Pending {
                generation,
                requested_at: now,
            },
        );
        generation
    }

    /// Consume the result identified by `(key, generation)` only if it is still
    /// the current, unexpired request. Returns `true` exactly once for a live
    /// result; stale, expired, or already-taken results return `false`.
    ///
    /// A result whose generation does not match the live entry is left for the
    /// caller to drop and does not disturb the currently pending request.
    pub(crate) fn take_if_current(
        &mut self,
        key: &MeasureKey,
        generation: Generation,
        now: Instant,
    ) -> bool {
        let Some(entry) = self.pending.get(key).copied() else {
            return false;
        };
        if Self::expired(entry.requested_at, now, self.ttl) {
            self.pending.remove(key);
            return false;
        }
        if entry.generation != generation {
            // A stale/offering result from a different generation; the live
            // entry (which may be newer) must remain pending.
            return false;
        }

        // The offered result matches this entry. Because `request` supersedes
        // the lane, a matching live entry is by definition the latest one.
        self.pending.remove(key);
        true
    }

    /// Forget every pending request older than the TTL. Returns the number of
    /// entries discarded. This bounds memory when producers abandon requests.
    pub(crate) fn expire(&mut self, now: Instant) -> usize {
        let ttl = self.ttl;
        let before = self.pending.len();
        self.pending
            .retain(|_, p| !Self::expired(p.requested_at, now, ttl));
        before - self.pending.len()
    }

    /// Number of pending requests currently retained (used by tests and for
    /// future cache-accounting hooks).
    #[cfg(test)]
    pub(crate) fn pending_count(&self) -> usize {
        self.pending.len()
    }

    fn expired(requested_at: Instant, now: Instant, ttl: Duration) -> bool {
        now.saturating_duration_since(requested_at) >= ttl
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }

    fn key(text: &str, width: u32, weight: TextWeight) -> MeasureKey {
        MeasureKey::new(text, width, weight)
    }

    #[test]
    fn stale_result_for_superseded_width_is_discarded() {
        let start = t0();
        let mut gate = TextMeasureGate::default();
        let narrow = key("Hello", 100, TextWeight::Regular);
        let wide = key("Hello", 200, TextWeight::Regular);

        let narrow_gen = gate.request(&narrow, start);
        let wide_gen = gate.request(&wide, start);

        // The re-layout at the new width supersedes the narrow measurement.
        assert!(!gate.take_if_current(&narrow, narrow_gen, start));
        // Only the fresh, current width's result is accepted.
        assert!(gate.take_if_current(&wide, wide_gen, start));
    }

    #[test]
    fn newest_request_wins_and_only_its_result_is_taken() {
        let start = t0();
        let mut gate = TextMeasureGate::default();
        let k = key("Latest", 320, TextWeight::Semibold);

        let old_gen = gate.request(&k, start);
        let new_gen = gate.request(&k, start);
        assert_ne!(old_gen, new_gen);

        // The superseded generation's result is rejected; the newest wins.
        assert!(!gate.take_if_current(&k, old_gen, start));
        assert!(gate.take_if_current(&k, new_gen, start));
        // A result is consumable only once.
        assert!(!gate.take_if_current(&k, new_gen, start));
    }

    #[test]
    fn ttl_expires_abandoned_pending_request() {
        let start = t0();
        let mut gate = TextMeasureGate::default();
        let k = key("Abandoned", 256, TextWeight::Bold);

        let generation = gate.request(&k, start);
        assert_eq!(gate.pending_count(), 1);

        let removed = gate.expire(start + MEASURE_TTL);
        assert_eq!(removed, 1);
        assert_eq!(gate.pending_count(), 0);

        // A late result for the expired request can no longer be applied.
        assert!(!gate.take_if_current(&k, generation, start + MEASURE_TTL));
    }
}
