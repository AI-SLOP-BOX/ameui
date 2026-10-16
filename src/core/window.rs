use std::sync::Arc;

use vello::util::{RenderContext, RenderSurface};
use winit::{
    application::ApplicationHandler,
    dpi::{LogicalSize, PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowAttributes, WindowId},
};

use super::engine::Engine;
use crate::app::{App, Viewport};
use crate::event::{self, AmeEvent, KeyModifiers};
use crate::state::{StateContext, ViewStateStore};
use crate::view::{ActionRegistry, PressEvent};
use crate::widgets::WidgetRenderer;

pub(crate) enum RuntimeEvent {
    StateChanged,
}

struct AmeApplication<A> {
    context: RenderContext,
    window: Option<Arc<Window>>,
    surface: Option<RenderSurface<'static>>,
    engine: Option<Engine>,
    pointer_position: Option<(f64, f64)>,
    ime_active: bool,
    modifiers: KeyModifiers,
    selecting_text: bool,
    app: A,
    widgets: WidgetRenderer,
    actions: ActionRegistry,
    state_context: StateContext,
    view_state: ViewStateStore,
}

impl<A: App> AmeApplication<A> {
    fn new(app: A, state_context: StateContext, view_state: ViewStateStore) -> Self {
        Self {
            context: RenderContext::new(),
            window: None,
            surface: None,
            engine: None,
            pointer_position: None,
            ime_active: false,
            modifiers: KeyModifiers::default(),
            selecting_text: false,
            app,
            widgets: WidgetRenderer::new(),
            actions: ActionRegistry::default(),
            state_context,
            view_state,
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

impl<A: App> ApplicationHandler<RuntimeEvent> for AmeApplication<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.initialize(event_loop);
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: RuntimeEvent) {
        match event {
            RuntimeEvent::StateChanged => {
                self.state_context.clear_pending();
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self
            .window
            .as_ref()
            .is_none_or(|window| window.id() != window_id)
        {
            return;
        }

        if let WindowEvent::CursorMoved { position, .. } = &event {
            self.pointer_position = Some((position.x, position.y));
        } else if matches!(event, WindowEvent::CursorLeft { .. }) {
            self.pointer_position = None;
        }

        match &event {
            WindowEvent::Ime(winit::event::Ime::Enabled) => self.ime_active = true,
            WindowEvent::Ime(winit::event::Ime::Disabled) => self.ime_active = false,
            WindowEvent::ModifiersChanged(modifiers) => {
                let state = modifiers.state();
                self.modifiers = KeyModifiers {
                    shift: state.shift_key(),
                    control: state.control_key(),
                    alt: state.alt_key(),
                    super_key: state.super_key(),
                };
            }
            _ => {}
        }

        if let Some(ame_event) = event::translate_with_modifiers(
            &event,
            self.pointer_position,
            self.ime_active,
            self.modifiers,
        ) {
            match ame_event {
                AmeEvent::PointerMoved { x, y } => {
                    self.widgets.update_hover(x, y);
                    if self.selecting_text {
                        self.widgets.select_to(x);
                    }
                }
                AmeEvent::PointerLeft => {
                    self.widgets.clear_hover();
                }
                _ => {}
            }
            self.app.on_event(&ame_event);
            if matches!(
                ame_event,
                AmeEvent::PointerMoved { .. } | AmeEvent::PointerLeft
            ) && let Some(window) = &self.window
            {
                window.request_redraw();
            }
            self.handle_ame_event(event_loop, &ame_event);
        }
    }
}

impl<A: App> AmeApplication<A> {
    fn handle_ame_event(&mut self, event_loop: &ActiveEventLoop, event: &AmeEvent) {
        match event {
            AmeEvent::CloseRequested => event_loop.exit(),
            AmeEvent::Resized { width, height } if *width > 0 && *height > 0 => {
                if let Some(surface) = &mut self.surface {
                    self.context.resize_surface(surface, *width, *height);
                }
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            AmeEvent::RedrawRequested => {
                if let (Some(surface), Some(engine)) = (&mut self.surface, &mut self.engine) {
                    let mut scene = vello::Scene::new();
                    let built_view = self
                        .app
                        .view_with_state(&mut self.view_state)
                        .build()
                        .unwrap_or_else(|error| panic!("invalid view tree: {error}"));
                    let tree = built_view.tree;
                    let active_paths = tree.node_paths().cloned().collect();
                    self.view_state.retain_paths(&active_paths);
                    self.actions = built_view.actions;
                    let viewport = Viewport {
                        width: surface.config.width,
                        height: surface.config.height,
                    };
                    let had_text_focus = self.widgets.has_text_focus();
                    self.widgets
                        .draw(&mut scene, &tree, viewport, &mut self.view_state)
                        .unwrap_or_else(|error| panic!("widget layout failed: {error}"));
                    if had_text_focus
                        && !self.widgets.has_text_focus()
                        && let Some(window) = &self.window
                    {
                        window.set_ime_allowed(false);
                    }
                    if let (Some(window), Some((x, y))) =
                        (&self.window, self.widgets.ime_cursor_location())
                    {
                        window.set_ime_cursor_area(
                            PhysicalPosition::new(x, y),
                            PhysicalSize::new(1.0, 24.0),
                        );
                    }
                    self.app
                        .draw_with_state(&mut scene, viewport, &tree, &mut self.view_state);
                    engine
                        .render(&self.context, surface, &scene)
                        .unwrap_or_else(|error| panic!("{error}"));
                }
            }
            AmeEvent::PointerDown {
                button: crate::event::PointerButton::Primary,
                x,
                y,
            } => {
                let focus_changed = self.widgets.set_focus_at(*x, *y);
                self.selecting_text = self.widgets.has_text_focus();
                if let Some(window) = &self.window {
                    let focused = self.widgets.has_text_focus();
                    window.set_ime_allowed(focused);
                    if focused {
                        window.set_ime_purpose(winit::window::ImePurpose::Normal);
                    }
                    if focus_changed {
                        window.request_redraw();
                    }
                }
                if let Some(id) = self.widgets.button_at(*x, *y) {
                    self.actions.invoke(id, PressEvent { x: *x, y: *y });
                    self.app.on_event(&AmeEvent::ButtonClicked(id));
                }
            }
            AmeEvent::PointerUp {
                button: crate::event::PointerButton::Primary,
                ..
            } => self.selecting_text = false,
            AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
                if let Some((id, value)) = self.widgets.insert_text(text) {
                    self.actions.invoke_text_change(id, value.clone());
                    self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
                }
            }
            AmeEvent::ImePreedit { text, cursor_range } => {
                if self.widgets.update_preedit(text.clone(), *cursor_range)
                    && let Some(window) = &self.window
                {
                    window.request_redraw();
                }
            }
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if let Some((id, value)) = self.widgets.edit_key(key, *modifiers) {
                    self.actions.invoke_text_change(id, value.clone());
                    self.app.on_event(&AmeEvent::TextFieldChanged(id, value));
                }
            }
            AmeEvent::Focused(false) => {
                self.widgets.set_focus_at(-1.0, -1.0);
                self.selecting_text = false;
                if let Some(window) = &self.window {
                    window.set_ime_allowed(false);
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
pub fn run<A: App + 'static>(app: A) -> Result<(), winit::error::EventLoopError> {
    run_with(|_| app)
}

pub fn run_with<A: App + 'static>(
    app_factory: impl FnOnce(&StateContext) -> A,
) -> Result<(), winit::error::EventLoopError> {
    let event_loop = EventLoop::<RuntimeEvent>::with_user_event().build()?;
    let state_context = StateContext::default();
    state_context.bind(event_loop.create_proxy());
    let app = app_factory(&state_context);
    let view_state = state_context.view_state_store();
    event_loop.run_app(&mut AmeApplication::new(app, state_context, view_state))
}
