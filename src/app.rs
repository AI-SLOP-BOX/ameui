//! Public entry point for building Ame UI applications.

use crate::event::AmeEvent;
use crate::view::{View, ViewTree};

pub use crate::state::{State, StateContext, StateStoreError, ViewStateStore};

/// The current drawable area, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
}

/// Implement this trait to receive normalized events and draw each frame.
pub trait App {
    /// Called for every supported normalized window or input event.
    fn on_event(&mut self, _event: &AmeEvent) {}

    /// Describe the current UI. The runtime rebuilds this tree when a frame is requested.
    fn view(&mut self) -> View {
        View::VStack(Vec::new())
    }

    /// Describe the current UI with access to persistent node-scoped state.
    fn view_with_state(&mut self, _state: &mut ViewStateStore) -> View {
        self.view()
    }

    /// Add custom vector content to the supplied scene.
    ///
    /// This escape hatch is temporary while built-in widgets are being connected
    /// to layout and rendering. `tree` is the declarative result of `view()`.
    fn draw(&mut self, _scene: &mut vello::Scene, _viewport: Viewport, _tree: &ViewTree) {}

    /// Draw with access to state retained by each node's structural identity.
    fn draw_with_state(
        &mut self,
        scene: &mut vello::Scene,
        viewport: Viewport,
        tree: &ViewTree,
        _state: &mut ViewStateStore,
    ) {
        self.draw(scene, viewport, tree);
    }
}

/// Start an Ame application using the native winit event loop.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run(app)
}

/// Start an app factory with a state context connected to the event loop.
pub fn run_with<A: App + 'static>(
    app: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run_with(app)
}

/// Vector geometry and colors available to app implementations.
pub use vello::{kurbo, peniko};
