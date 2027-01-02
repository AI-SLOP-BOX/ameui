#[cfg(test)]
mod tests {
    use super::super::*;

    #[test]
    fn android_auto_enter_requires_api_31() {
        assert!(!android_auto_enter_supported(30));
        assert!(android_auto_enter_supported(31));
        assert!(android_auto_enter_supported(34));
    }

    #[test]
    fn noop_pip_backend_reports_unsupported() {
        let backend = NoopPictureInPictureBackend;
        let ratio = PipAspectRatio::default();
        assert_eq!((ratio.width, ratio.height), (16, 9));
        assert!(ratio.is_valid());
        assert!(ratio.as_f32().unwrap() > 1.7);
        assert!(!backend.is_supported());
        assert_eq!(backend.state(), PipState::Inactive);
        assert!(!PipState::Inactive.is_active());
        assert!(PipState::Starting.is_transitioning());
        assert_eq!(backend.enter_pip(ratio), Err(PipError::Unsupported));
        assert_eq!(
            enter_pip_validated(
                &backend,
                PipAspectRatio {
                    width: 0,
                    height: 9,
                },
            ),
            Err(PipError::InvalidAspectRatio)
        );
        assert_eq!(backend.exit_pip(), Err(PipError::Unsupported));
    }
}
