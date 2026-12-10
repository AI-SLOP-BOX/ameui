use super::*;

/// Headless tests for the platform-independent wait-until deadline conversion.
/// Kept in this file (separate from the external `tests` module) so the pin
/// travels with the refactored helper it guards.
#[cfg(test)]
#[allow(clippy::module_inception)]
mod wait_until_tests {
    use super::*;

    #[test]
    fn wait_until_remaining_clamps_expired_deadline_and_preserves_future_duration() {
        // An already-expired deadline must clamp to zero, never wrap around.
        let expired = Instant::now() - Duration::from_secs(1);
        assert_eq!(wait_until_remaining(expired), Duration::ZERO);

        // A future deadline must yield (approximately) the full remaining
        // duration. A generous tolerance keeps this stable on busy CI while
        // still failing if the conversion collapses to zero.
        let known = Duration::from_millis(250);
        let tolerance = Duration::from_millis(100);
        let future = Instant::now() + known;
        let remaining = wait_until_remaining(future);
        assert!(
            remaining <= known,
            "remaining {remaining:?} must not exceed the known duration {known:?}"
        );
        assert!(
            known.saturating_sub(remaining) < tolerance,
            "remaining {remaining:?} should be approximately {known:?}"
        );
    }
}
