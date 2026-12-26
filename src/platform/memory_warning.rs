//! OS memory-pressure warning contract (`didReceiveMemoryWarning` / `onTrimMemory`) (#876).

/// Severity level of an OS memory warning signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MemoryWarningLevel {
    Moderate,
    Critical,
}

impl MemoryWarningLevel {
    /// Returns `true` when memory pressure is critical.
    #[must_use]
    pub const fn is_critical(self) -> bool {
        matches!(self, Self::Critical)
    }

    /// Canonical lowercase label for diagnostics and logging.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Moderate => "moderate",
            Self::Critical => "critical",
        }
    }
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

/// Dispatches `level` only when it is at least `min_level`, returning the count notified.
pub fn dispatch_memory_warning_if_at_least(
    level: MemoryWarningLevel,
    min_level: MemoryWarningLevel,
    handlers: &mut [&mut dyn MemoryWarningHandler],
) -> usize {
    if level < min_level {
        return 0;
    }
    let count = handlers.len();
    dispatch_memory_warning(level, handlers);
    count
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
        assert!(MemoryWarningLevel::Critical.is_critical());
        assert_eq!(MemoryWarningLevel::Moderate.as_str(), "moderate");
    }

    #[test]
    fn filters_warnings_below_threshold() {
        let mut c1 = CacheCounter(Vec::new());
        let skipped = dispatch_memory_warning_if_at_least(
            MemoryWarningLevel::Moderate,
            MemoryWarningLevel::Critical,
            &mut [&mut c1],
        );
        assert_eq!(skipped, 0);
        assert!(c1.0.is_empty());

        let sent = dispatch_memory_warning_if_at_least(
            MemoryWarningLevel::Critical,
            MemoryWarningLevel::Critical,
            &mut [&mut c1],
        );
        assert_eq!(sent, 1);
        assert_eq!(c1.0, vec![MemoryWarningLevel::Critical]);
    }
}
