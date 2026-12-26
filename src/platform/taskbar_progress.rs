//! Taskbar progress and Jump List / Dock menu contract.
//!
//! Covers Windows `ITaskbarList3::SetProgressState/Value` and
//! `ICustomDestinationList`, macOS `NSDockTile` / `applicationDockMenu`,
//! and Linux Unity LauncherEntry DBus API.

/// Progress indicator state shown on a taskbar button or Dock icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TaskbarProgressState {
    #[default]
    None,
    Indeterminate,
    Normal,
    Paused,
    Error,
}

impl TaskbarProgressState {
    /// Returns `true` when a progress indicator is visible on the taskbar or Dock.
    #[must_use]
    pub fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Quick-action item for a Windows Jump List or macOS Dock menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpListItem {
    pub id: String,
    pub label: String,
}

impl JumpListItem {
    /// Returns `true` when both `id` and `label` contain non-whitespace text.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty() && !self.label.trim().is_empty()
    }
}

/// Errors reported by a taskbar / Dock backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskbarProgressError {
    /// Taskbar progress or Jump Lists are unsupported on this platform.
    Unsupported,
    /// Host backend returned an error description.
    Backend(String),
}

impl TaskbarProgressError {
    /// Returns `true` when taskbar progress is unavailable on this platform.
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported)
    }
}

/// Clamps a progress fraction into `0.0..=1.0`, mapping `NaN` to `0.0`.
#[must_use]
pub fn clamp_progress_value(value: f32) -> f32 {
    if value.is_nan() {
        return 0.0;
    }
    value.clamp(0.0, 1.0)
}

/// Host backend contract for taskbar progress and Jump List / Dock menus.
pub trait TaskbarProgressBackend {
    /// Sets the taskbar progress indicator state and clamped fraction (`0.0..=1.0`).
    fn set_taskbar_progress(
        &self,
        state: TaskbarProgressState,
        value: f32,
    ) -> Result<(), TaskbarProgressError>;

    /// Updates Jump List or Dock menu quick-action items.
    fn set_jump_list(&self, items: &[JumpListItem]) -> Result<(), TaskbarProgressError>;
}

/// Default no-op backend returning `Unsupported`.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopTaskbarProgressBackend;

impl TaskbarProgressBackend for NoopTaskbarProgressBackend {
    fn set_taskbar_progress(
        &self,
        _state: TaskbarProgressState,
        _value: f32,
    ) -> Result<(), TaskbarProgressError> {
        Err(TaskbarProgressError::Unsupported)
    }

    fn set_jump_list(&self, _items: &[JumpListItem]) -> Result<(), TaskbarProgressError> {
        Err(TaskbarProgressError::Unsupported)
    }
}

/// Clamps `value` to `0.0..=1.0` and forwards the taskbar progress update.
pub fn set_taskbar_progress(
    backend: &dyn TaskbarProgressBackend,
    state: TaskbarProgressState,
    value: f32,
) -> Result<(), TaskbarProgressError> {
    backend.set_taskbar_progress(state, clamp_progress_value(value))
}

/// Forwards Jump List / Dock menu items to `backend`.
pub fn set_jump_list(
    backend: &dyn TaskbarProgressBackend,
    items: &[JumpListItem],
) -> Result<(), TaskbarProgressError> {
    backend.set_jump_list(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct RecordingTaskbar {
        state: Cell<TaskbarProgressState>,
        value: Cell<f32>,
        items: RefCell<Vec<JumpListItem>>,
    }

    impl TaskbarProgressBackend for RecordingTaskbar {
        fn set_taskbar_progress(
            &self,
            state: TaskbarProgressState,
            value: f32,
        ) -> Result<(), TaskbarProgressError> {
            self.state.set(state);
            self.value.set(value);
            Ok(())
        }

        fn set_jump_list(&self, items: &[JumpListItem]) -> Result<(), TaskbarProgressError> {
            *self.items.borrow_mut() = items.to_vec();
            Ok(())
        }
    }

    #[test]
    fn clamps_progress_and_records_jump_list() {
        assert_eq!(clamp_progress_value(-0.2), 0.0);
        assert_eq!(clamp_progress_value(1.5), 1.0);
        assert_eq!(clamp_progress_value(f32::NAN), 0.0);

        let rec = RecordingTaskbar::default();
        set_taskbar_progress(&rec, TaskbarProgressState::Normal, 1.4).unwrap();
        assert_eq!(rec.state.get(), TaskbarProgressState::Normal);
        assert_eq!(rec.value.get(), 1.0);

        let items = vec![JumpListItem {
            id: "new_window".to_owned(),
            label: "New Window".to_owned(),
        }];
        set_jump_list(&rec, &items).unwrap();
        assert_eq!(rec.items.borrow().as_slice(), items.as_slice());

        let err = set_taskbar_progress(
            &NoopTaskbarProgressBackend,
            TaskbarProgressState::Error,
            0.5,
        )
        .unwrap_err();
        assert_eq!(err, TaskbarProgressError::Unsupported);
        assert!(err.is_unsupported());
        assert!(!TaskbarProgressError::Backend("boom".to_owned()).is_unsupported());
    }

    #[test]
    fn reports_active_state_and_validates_jump_list_item() {
        assert!(!TaskbarProgressState::None.is_active());
        assert!(TaskbarProgressState::Indeterminate.is_active());
        assert!(TaskbarProgressState::Normal.is_active());
        assert!(TaskbarProgressState::Paused.is_active());
        assert!(TaskbarProgressState::Error.is_active());

        assert!(
            JumpListItem {
                id: "open".to_owned(),
                label: "Open".to_owned(),
            }
            .is_valid()
        );
        assert!(
            !JumpListItem {
                id: "   ".to_owned(),
                label: "Open".to_owned(),
            }
            .is_valid()
        );
        assert!(
            !JumpListItem {
                id: "open".to_owned(),
                label: "".to_owned(),
            }
            .is_valid()
        );
    }
}
