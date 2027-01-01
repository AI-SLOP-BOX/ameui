//! Shared iOS UIKit bridge helpers.

use crate::view::EdgeInsets;

/// Reads the key window's safe area insets in logical pixels. Returns `None`
/// before UIKit has a key window (for example during launch).
pub(crate) fn key_window_safe_area_insets() -> Option<EdgeInsets> {
    use objc2_ui_kit::UIApplication;

    use objc2_foundation::MainThreadMarker;

    let Some(marker) = MainThreadMarker::new() else {
        // Safe-area queries must run on the main thread; the event loop
        // guarantees this for every redraw.
        return None;
    };
    let application = UIApplication::sharedApplication(marker);
    #[allow(deprecated)]
    let windows = application.windows();
    let window = windows
        .iter()
        .find(|window| window.isKeyWindow())
        .or_else(|| windows.iter().next())?;
    let insets = window.safeAreaInsets();
    let scale = window.screen().scale();
    Some(crate::platform::ios_safe_area_from_points(
        insets.top,
        insets.right,
        insets.bottom,
        insets.left,
        scale,
    ))
}
