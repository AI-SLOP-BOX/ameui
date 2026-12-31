//! Deterministic timer scheduler & debouncer (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimerHandle(pub u64);

#[derive(Debug, Clone)]
struct TimerEntry {
    id: u64,
    fire_at_ms: u64,
    interval_ms: Option<u64>,
}

/// Clock-driven deterministic timer queue (no OS threads required).
#[derive(Debug, Default, Clone)]
pub struct TimerScheduler {
    now_ms: u64,
    next_id: u64,
    entries: Vec<TimerEntry>,
}

impl TimerScheduler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn now_ms(&self) -> u64 {
        self.now_ms
    }

    pub fn schedule_once(&mut self, delay_ms: u64) -> TimerHandle {
        self.next_id += 1;
        let id = self.next_id;
        self.entries.push(TimerEntry {
            id,
            fire_at_ms: self.now_ms.saturating_add(delay_ms),
            interval_ms: None,
        });
        TimerHandle(id)
    }

    pub fn schedule_repeating(&mut self, interval_ms: u64) -> TimerHandle {
        let step = interval_ms.max(1);
        self.next_id += 1;
        let id = self.next_id;
        self.entries.push(TimerEntry {
            id,
            fire_at_ms: self.now_ms.saturating_add(step),
            interval_ms: Some(step),
        });
        TimerHandle(id)
    }

    pub fn cancel(&mut self, handle: TimerHandle) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != handle.0);
        self.entries.len() != before
    }

    /// Advances the clock by `delta_ms` and returns all fired timer handles in order.
    pub fn advance(&mut self, delta_ms: u64) -> Vec<TimerHandle> {
        self.now_ms = self.now_ms.saturating_add(delta_ms);
        let mut fired = Vec::new();
        let mut i = 0_usize;
        while i < self.entries.len() {
            if self.entries[i].fire_at_ms <= self.now_ms {
                let id = self.entries[i].id;
                fired.push((self.entries[i].fire_at_ms, TimerHandle(id)));
                if let Some(interval) = self.entries[i].interval_ms {
                    let mut slot_at = self.entries[i].fire_at_ms;
                    loop {
                        match slot_at.checked_add(interval) {
                            Some(next_at) if next_at <= self.now_ms => {
                                fired.push((next_at, TimerHandle(id)));
                                slot_at = next_at;
                            }
                            Some(next_at) => {
                                self.entries[i].fire_at_ms = next_at;
                                i += 1;
                                break;
                            }
                            None => {
                                self.entries.remove(i);
                                break;
                            }
                        }
                    }
                } else {
                    self.entries.remove(i);
                }
            } else {
                i += 1;
            }
        }
        fired.sort_by_key(|(t, h)| (*t, h.0));
        fired.into_iter().map(|(_, h)| h).collect()
    }
}

/// Trailing-edge debouncer for search inputs, autosaves & resize reflows.
#[derive(Debug, Clone, Copy)]
pub struct Debouncer {
    delay_ms: u64,
    pending_until_ms: Option<u64>,
}

impl Debouncer {
    pub fn new(delay_ms: u64) -> Self {
        Self {
            delay_ms: delay_ms.max(1),
            pending_until_ms: None,
        }
    }

    pub fn trigger(&mut self, now_ms: u64) {
        self.pending_until_ms = Some(now_ms.saturating_add(self.delay_ms));
    }

    pub fn poll(&mut self, now_ms: u64) -> bool {
        if let Some(deadline) = self.pending_until_ms
            && now_ms >= deadline
        {
            self.pending_until_ms = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_and_debouncer_fire_deterministically() {
        let mut sched = TimerScheduler::new();
        let once = sched.schedule_once(50);
        let rep = sched.schedule_repeating(30);
        assert_eq!(sched.advance(35), vec![rep]);
        assert_eq!(sched.advance(30), vec![once, rep]);

        let mut periodic = TimerScheduler::new();
        let handle = periodic.schedule_repeating(30);
        assert_eq!(periodic.advance(120), vec![handle, handle, handle, handle]);
        assert_eq!(periodic.now_ms(), 120);

        let mut deb = Debouncer::new(100);
        deb.trigger(10);
        assert!(!deb.poll(80));
        deb.trigger(80);
        assert!(!deb.poll(120));
        assert!(deb.poll(180));
    }

    #[test]
    fn saturating_deadlines_still_fire_at_u64_max() {
        let mut scheduler = TimerScheduler::new();
        let handle = scheduler.schedule_once(u64::MAX);
        assert_eq!(scheduler.advance(u64::MAX), vec![handle]);

        let mut debouncer = Debouncer::new(u64::MAX);
        debouncer.trigger(0);
        assert!(
            debouncer.poll(u64::MAX),
            "a saturated deadline must fire when the clock reaches u64::MAX"
        );
    }
}
