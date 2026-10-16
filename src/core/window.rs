use std::sync::Arc;

use vello::util::{RenderContext, RenderSurface};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowAttributes, WindowId},
};

use super::engine::Engine;

struct AmeApplication {
    context: RenderContext,
    window: Option<Arc<Window>>,
    surface: Option<RenderSurface<'static>>,
    engine: Option<Engine>,
}

impl AmeApplication {
    fn new() -> Self {
        Self {
            context: RenderContext::new(),
            window: None,
            surface: None,
            engine: None,
        }
    }

    fn initialize(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let window = Arc::new(
            event_loop
                .create_window(window_attributes())
                .expect("failed to create Ame UI window"),
        );
        let size = window.inner_size();
        let surface = pollster::block_on(self.context.create_surface(
            window.clone(),
            size.width.max(1),
            size.height.max(1),
            vello::wgpu::PresentMode::AutoVsync,
        ))
        .expect("failed to create wgpu surface");

        let device = &self.context.devices[surface.dev_id].device;
        let engine = Engine::new(device).expect("failed to initialize Vello");

        self.window = Some(window);
        self.surface = Some(surface);
        self.engine = Some(engine);
        self.window.as_ref().unwrap().request_redraw();
    }
}

impl ApplicationHandler for AmeApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.initialize(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.as_ref() else {
            return;
        };
        if window.id() != window_id {
            return;
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                if let Some(surface) = &mut self.surface {
                    self.context.resize_surface(surface, size.width, size.height);
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                if let (Some(surface), Some(engine)) = (&mut self.surface, &mut self.engine) {
                    engine.render(&self.context, surface)
                        .unwrap_or_else(|error| panic!("{error}"));
                }
            }
            _ => {}
        }
    }
}

fn window_attributes() -> WindowAttributes {
    Window::default_attributes()
        .with_title("Ame UI")
        .with_inner_size(LogicalSize::new(960.0, 640.0))
        .with_min_inner_size(LogicalSize::new(320.0, 240.0))
}

/// Starts the native winit event loop and displays the first Vello frame.
pub fn run() -> Result<(), winit::error::EventLoopError> {
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut AmeApplication::new())
}
