//! OS memory-pressure warning contract (`didReceiveMemoryWarning` / `onTrimMemory`) (#876).

/// Severity level of an OS memory warning signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryWarningLevel {
    Moderate,
    Critical,
}

/// Handler contract for evicting standby caches under OS memory pressure.
pub trait MemoryWarningHandler {
    fn on_memory_warning(&mut self, level: MemoryWarningLevel);
}

/// Dispatches `level` to all registered handlers.
pub fn dispatch_memory_warning(
    level: MemoryWarningLevel,
    handlers: &mut [&mut dyn MemoryWarningHandler],
) {
    for handler in handlers {
        handler.on_memory_warning(level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct CacheCounter(Vec<MemoryWarningLevel>);
    impl MemoryWarningHandler for CacheCounter {
        fn on_memory_warning(&mut self, level: MemoryWarningLevel) {
            self.0.push(level);
        }
    }

    #[test]
    fn dispatches_memory_warnings_in_order() {
        let mut c1 = CacheCounter(Vec::new());
        let mut c2 = CacheCounter(Vec::new());
        dispatch_memory_warning(MemoryWarningLevel::Critical, &mut [&mut c1, &mut c2]);
        assert_eq!(c1.0, vec![MemoryWarningLevel::Critical]);
        assert_eq!(c2.0, vec![MemoryWarningLevel::Critical]);
    }
}
