//! Public entry point for building Ame UI applications.

use crate::event::AmeEvent;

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

    /// Add this frame's vector content to the supplied scene.
    fn draw(&mut self, _scene: &mut vello::Scene, _viewport: Viewport) {}
}

/// Start an Ame application using the native winit event loop.
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    crate::core::window::run(app)
}

/// Vector geometry and colors available to app implementations.
pub use vello::{kurbo, peniko};

