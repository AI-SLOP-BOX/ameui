/// Cursor requested by a canvas slot for the current pointer position.
///
/// This is the return type of [`crate::app::App::canvas_cursor_spec`]. The
/// default implementation of that hook delegates to the older
/// [`crate::app::App::canvas_cursor`], so apps that only know about
/// [`winit::window::CursorIcon`] keep working unchanged; hosts can opt into a
/// *named* cursor registered through [`crate::app::App::custom_cursors`]
/// (pencil, eyedropper, orbit, roto brush size, ...) by returning
/// [`Self::Named`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CanvasCursorSpec {
    /// A standard winit cursor icon (the pre-REQ-543 behavior).
    Icon(winit::window::CursorIcon),
    /// Name of a cursor previously registered via
    /// [`crate::app::App::custom_cursors`]. An unknown name is ignored and the
    /// normal widget cursor is used, matching undeclared `window { cursor }`
    /// names.
    Named(String),
}

impl CanvasCursorSpec {
    /// Request a standard winit icon.
    pub fn icon(icon: winit::window::CursorIcon) -> Self {
        Self::Icon(icon)
    }

    /// Request a named cursor from the app's custom cursor registry.
    pub fn named(name: impl Into<String>) -> Self {
        Self::Named(name.into())
    }
}

impl From<winit::window::CursorIcon> for CanvasCursorSpec {
    fn from(icon: winit::window::CursorIcon) -> Self {
        Self::Icon(icon)
    }
}

/// Pure resolution of a pointer position into a cursor request. Keeping this
/// side-effect-free lets the native window and the headless harness agree on
/// precedence without a live `winit` event loop or custom-cursor allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CursorChoice {
    /// A standard icon, either from the canvas host or from widget hit-testing.
    Icon(winit::window::CursorIcon),
    /// A registered custom cursor name (canvas host wins over widget overlays).
    Named(String),
}

/// Resolve the cursor for a point. The canvas host's declaration wins over a
/// widget-declared custom cursor; an unregistered canvas name falls through to
/// the widget cursor, and an unregistered widget name falls through to the
/// widget's icon. `is_registered` is supplied by the caller so this decision
/// never needs to construct a platform cursor.
pub fn choose_cursor(
    canvas: Option<CanvasCursorSpec>,
    widget_named: Option<&str>,
    widget_icon: winit::window::CursorIcon,
    is_registered: impl Fn(&str) -> bool,
) -> CursorChoice {
    match canvas {
        Some(CanvasCursorSpec::Icon(icon)) => CursorChoice::Icon(icon),
        Some(CanvasCursorSpec::Named(name)) if is_registered(&name) => CursorChoice::Named(name),
        _ => widget_named
            .filter(|name| is_registered(name))
            .map(|name| CursorChoice::Named(name.to_owned()))
            .unwrap_or(CursorChoice::Icon(widget_icon)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_cursor_spec_keeps_icon_and_named_forms_distinct() {
        let icon = CanvasCursorSpec::icon(winit::window::CursorIcon::Crosshair);
        let named = CanvasCursorSpec::named("orbit");
        assert_eq!(
            icon,
            CanvasCursorSpec::Icon(winit::window::CursorIcon::Crosshair)
        );
        assert_eq!(named, CanvasCursorSpec::Named("orbit".to_owned()));
        assert_ne!(icon, named);
    }

    #[test]
    fn canvas_cursor_spec_named_constructor_accepts_borrowed_and_owned_names() {
        assert_eq!(
            CanvasCursorSpec::named(String::from("pen_add")),
            CanvasCursorSpec::Named("pen_add".to_owned())
        );
    }

    #[test]
    fn canvas_cursor_wins_over_a_widget_named_cursor() {
        let registered = |name: &str| name == "orbit" || name == "pencil";
        assert_eq!(
            choose_cursor(
                Some(CanvasCursorSpec::named("orbit")),
                Some("pencil"),
                winit::window::CursorIcon::Default,
                registered,
            ),
            CursorChoice::Named("orbit".to_owned())
        );
    }

    #[test]
    fn unregistered_canvas_name_falls_through_to_widget_cursor() {
        let registered = |name: &str| name == "pencil";
        assert_eq!(
            choose_cursor(
                Some(CanvasCursorSpec::named("unknown")),
                Some("pencil"),
                winit::window::CursorIcon::Default,
                registered,
            ),
            CursorChoice::Named("pencil".to_owned())
        );
        assert_eq!(
            choose_cursor(
                Some(CanvasCursorSpec::named("unknown")),
                None,
                winit::window::CursorIcon::Crosshair,
                registered,
            ),
            CursorChoice::Icon(winit::window::CursorIcon::Crosshair)
        );
    }

    #[test]
    fn canvas_icon_beats_every_widget_cursor() {
        assert_eq!(
            choose_cursor(
                Some(CanvasCursorSpec::icon(winit::window::CursorIcon::Grab)),
                Some("pencil"),
                winit::window::CursorIcon::Text,
                |name: &str| name == "pencil",
            ),
            CursorChoice::Icon(winit::window::CursorIcon::Grab)
        );
    }
}
