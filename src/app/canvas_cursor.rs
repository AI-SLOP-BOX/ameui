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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_cursor_spec_keeps_icon_and_named_forms_distinct() {
        let icon = CanvasCursorSpec::icon(winit::window::CursorIcon::Crosshair);
        let named = CanvasCursorSpec::named("orbit");
        assert_eq!(icon, CanvasCursorSpec::Icon(winit::window::CursorIcon::Crosshair));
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
}
