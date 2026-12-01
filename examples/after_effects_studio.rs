//! A particle-focused VFX editing workspace composed entirely with `.ame`.
//! The example focuses on a scene tree, 3D viewport, asset browser and timeline.

use ame_ui::{
    app::{
        self, App, CanvasBounds, CanvasContext, CanvasPointerEvent, CanvasPointerPhase, Viewport,
        WindowConfig,
    },
    event::{ActionValue, AmeEvent},
    lang::{AmeRuntime, HostAction, Value, compile},
    theme::Theme,
    view::ViewTree,
};
use vello::{
    Scene,
    kurbo::{Affine, Circle, Line, Rect, Stroke},
    peniko::{Color, Fill},
};

pub struct AfterEffectsStudio {
    ui: AmeRuntime,
    screen: Screen,
    compact: bool,
    wide: bool,
    render_queue: bool,
    workspace: Workspace,
    selected_tool: &'static str,
    layer_name: String,
    search: String,
    current_time: String,
    current_frame: u32,
    timeline_width: f64,
    zoom: String,
    position_x: f64,
    position_y: f64,
    scale: f64,
    opacity: f64,
    effect_search: String,
    selected_layer: bool,
    output_path: String,
    project_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Editor,
    Export,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Workspace {
    Default,
    Animation,
    Effects,
}

impl AfterEffectsStudio {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let ui = compile(
            "after_effects_studio.ame",
            include_str!("after_effects_studio.ame"),
        )?;
        let mut app = Self {
            ui,
            screen: Screen::Home,
            compact: false,
            wide: false,
            render_queue: false,
            workspace: Workspace::Default,
            selected_tool: "Selection",
            layer_name: "Emitter · Main".to_owned(),
            search: String::new(),
            current_time: "00:00:02:12".to_owned(),
            current_frame: 132,
            timeline_width: 0.0,
            zoom: "33%".to_owned(),
            position_x: 960.0,
            position_y: 540.0,
            scale: 100.0,
            opacity: 100.0,
            effect_search: String::new(),
            selected_layer: true,
            output_path: "~/Movies/Particle_Study.mp4".to_owned(),
            project_name: "無題のエフェクト".to_owned(),
        };
        app.sync_bindings()?;
        Ok(app)
    }

    fn sync_bindings(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        for (name, screen) in [
            ("home_page", Screen::Home),
            ("editor_page", Screen::Editor),
            ("export_page", Screen::Export),
        ] {
            self.ui
                .set_binding(name, Value::Bool(self.screen == screen))?;
        }
        self.ui.set_binding("compact", Value::Bool(self.compact))?;
        self.ui.set_binding("wide", Value::Bool(self.wide))?;
        self.ui
            .set_binding("output_path", Value::String(self.output_path.clone()))?;
        self.ui
            .set_binding("project_name", Value::String(self.project_name.clone()))?;
        self.ui
            .set_binding("render_queue", Value::Bool(self.render_queue))?;
        for (name, workspace) in [
            ("is_default_workspace", Workspace::Default),
            ("is_animation_workspace", Workspace::Animation),
            ("is_effects_workspace", Workspace::Effects),
        ] {
            self.ui
                .set_binding(name, Value::Bool(self.workspace == workspace))?;
        }
        for (name, tool) in [
            ("selected_tool_select", "Selection"),
            ("selected_tool_hand", "Hand"),
            ("selected_tool_zoom", "Zoom"),
            ("selected_tool_text", "Text"),
            ("selected_tool_shape", "Shape"),
            ("selected_tool_pen", "Pen"),
        ] {
            self.ui
                .set_binding(name, Value::Bool(self.selected_tool == tool))?;
        }
        self.ui.set_binding(
            "selected_tool",
            Value::String(self.selected_tool.to_owned()),
        )?;
        for (name, value) in [
            ("layer_name", self.layer_name.clone()),
            ("search", self.search.clone()),
            ("current_time", self.current_time.clone()),
            ("zoom", self.zoom.clone()),
            ("effect_search", self.effect_search.clone()),
        ] {
            self.ui.set_binding(name, Value::String(value))?;
        }
        for (name, value) in [
            ("position_x", self.position_x),
            ("position_y", self.position_y),
            ("scale", self.scale),
            ("opacity", self.opacity),
        ] {
            self.ui.set_binding(name, Value::Float(value))?;
        }
        self.ui
            .set_binding("selected_layer", Value::Bool(self.selected_layer))?;
        Ok(())
    }

    fn handle_action(&mut self, action: HostAction) -> Result<(), Box<dyn std::error::Error>> {
        match (action.name.as_str(), action.value) {
            ("go_home", _) => {
                self.screen = Screen::Home;
                self.render_queue = false;
            }
            ("open_project", _) => {
                self.screen = Screen::Editor;
                self.render_queue = false;
            }
            ("new_project", _) => {
                self.project_name = "無題のエフェクト".to_owned();
                self.screen = Screen::Editor;
                self.render_queue = false;
            }
            ("open_recent_1", _) => {
                self.project_name = "無題のエフェクト".to_owned();
                self.screen = Screen::Editor;
                self.render_queue = false;
            }
            ("open_recent_2", _) => {
                self.project_name = "エネルギーバースト".to_owned();
                self.screen = Screen::Editor;
                self.render_queue = false;
            }
            ("open_recent_3", _) => {
                self.project_name = "ファイアトレイル".to_owned();
                self.screen = Screen::Editor;
                self.render_queue = false;
            }
            ("go_export", _) | ("queue_tab", _) => {
                self.screen = Screen::Export;
                self.render_queue = true;
            }
            ("back_to_editor", _) | ("timeline_tab", _) => {
                self.screen = Screen::Editor;
                self.render_queue = false;
            }
            ("tool_select", _) => self.selected_tool = "Selection",
            ("tool_hand", _) => self.selected_tool = "Hand",
            ("tool_zoom", _) => self.selected_tool = "Zoom",
            ("tool_text", _) => self.selected_tool = "Text",
            ("tool_shape", _) => self.selected_tool = "Shape",
            ("tool_pen", _) => self.selected_tool = "Pen",
            ("workspace_default", _) => self.workspace = Workspace::Default,
            ("workspace_animation", _) => self.workspace = Workspace::Animation,
            ("workspace_effects", _) => self.workspace = Workspace::Effects,
            ("layer_changed", Some(ActionValue::Text(value))) => self.layer_name = value,
            ("output_changed", Some(ActionValue::Text(value))) => self.output_path = value,
            ("search_changed", Some(ActionValue::Text(value))) => self.search = value,
            ("time_changed", Some(ActionValue::Text(value))) => {
                if let Some(frame) = parse_timecode(&value, 60) {
                    self.current_frame = frame;
                }
                self.current_time = format_timecode(self.current_frame, 60);
            }
            ("zoom_changed", Some(ActionValue::Text(value))) => self.zoom = value,
            ("position_x_changed", Some(ActionValue::Number(value))) if value.is_finite() => {
                self.position_x = value.clamp(-1920.0, 3840.0);
            }
            ("position_y_changed", Some(ActionValue::Number(value))) if value.is_finite() => {
                self.position_y = value.clamp(-1080.0, 2160.0);
            }
            ("scale_changed", Some(ActionValue::Number(value))) if value.is_finite() => {
                self.scale = value.clamp(1.0, 400.0);
            }
            ("opacity_changed", Some(ActionValue::Number(value))) if value.is_finite() => {
                self.opacity = value.clamp(0.0, 100.0);
            }
            ("effects_changed", Some(ActionValue::Text(value))) => self.effect_search = value,
            ("select_layer", _) => self.selected_layer = !self.selected_layer,
            _ => {}
        }
        self.sync_bindings()
    }
}

impl App for AfterEffectsStudio {
    fn on_canvas_pointer_event(&mut self, canvas_id: &str, event: CanvasPointerEvent) -> bool {
        if canvas_id != "kagari.timeline" || self.timeline_width <= 0.0 {
            return false;
        }
        match event.phase {
            CanvasPointerPhase::Down | CanvasPointerPhase::Moved => {
                let fraction = (event.x / self.timeline_width).clamp(0.0, 1.0);
                self.current_frame = (fraction * 300.0).round() as u32;
                self.current_time = format_timecode(self.current_frame, 60);
                let _ = self.sync_bindings();
                true
            }
            CanvasPointerPhase::Up => true,
            CanvasPointerPhase::Enter
            | CanvasPointerPhase::Leave
            | CanvasPointerPhase::Cancelled => false,
        }
    }

    fn draw_canvas(
        &mut self,
        canvas_id: &str,
        scene: &mut Scene,
        bounds: CanvasBounds,
        _context: &mut CanvasContext<'_>,
        _viewport: Viewport,
        _tree: &ViewTree,
    ) {
        let x = f64::from(bounds.x);
        let y = f64::from(bounds.y);
        let width = f64::from(bounds.width.max(1.0));
        let height = f64::from(bounds.height.max(1.0));
        if canvas_id == "kagari.timeline" {
            self.timeline_width = width;
            draw_timeline(scene, x, y, width, height, self.current_frame);
            return;
        }
        if canvas_id != "kagari.viewport" {
            return;
        }
        let rect = Rect::new(x, y, x + width, y + height);
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgb8(9, 11, 13),
            None,
            &rect,
        );

        let center_x = x + width * (0.5 + (self.position_x - 960.0) / 1920.0);
        let center_y = y + height * (0.46 + (self.position_y - 540.0) / 1080.0);
        let unit = width.min(height) * 0.34 * self.scale / 100.0;
        let opacity = (self.opacity * 2.55).round().clamp(0.0, 255.0) as u8;
        let grid_color = Color::from_rgba8(128, 83, 51, 68);
        let fine_grid = Stroke::new(0.7);
        let horizon = center_y + unit * 0.30;

        // Perspective floor grid, anchored to the emitter at the viewport center.
        for index in -9..=9 {
            let bottom_x = center_x + f64::from(index) * width / 11.0;
            scene.stroke(
                &fine_grid,
                Affine::IDENTITY,
                grid_color,
                None,
                &Line::new((center_x, horizon), (bottom_x, y + height)),
            );
        }
        for step in 0..7 {
            let t = f64::from(step + 1) / 7.0;
            let line_y = horizon + (height - (horizon - y)) * t * t;
            scene.stroke(
                &fine_grid,
                Affine::IDENTITY,
                grid_color,
                None,
                &Line::new((x, line_y), (x + width, line_y)),
            );
        }

        let guide = Stroke::new(1.0).with_dashes(0.0, [5.0, 5.0]);
        let orange = Color::from_rgba8(255, 112, 28, opacity);
        scene.stroke(
            &guide,
            Affine::IDENTITY,
            Color::from_rgba8(255, 112, 28, (145_u16 * u16::from(opacity) / 255) as u8),
            None,
            &Line::new((x, center_y), (x + width, center_y)),
        );
        scene.stroke(
            &guide,
            Affine::IDENTITY,
            Color::from_rgba8(255, 112, 28, (115_u16 * u16::from(opacity) / 255) as u8),
            None,
            &Line::new((center_x, y), (center_x, y + height)),
        );

        for (ring, alpha) in [
            (0.16, 240_u8),
            (0.31, 220),
            (0.48, 205),
            (0.66, 180),
            (0.83, 150),
        ] {
            let radius = unit * ring;
            let circle = Circle::new((center_x, center_y), radius);
            let stroke = if ring > 0.6 {
                Stroke::new(1.0).with_dashes(0.0, [5.0, 5.0])
            } else {
                Stroke::new(1.15)
            };
            scene.stroke(
                &stroke,
                Affine::IDENTITY,
                Color::from_rgba8(
                    255,
                    112,
                    28,
                    (u16::from(alpha) * u16::from(opacity) / 255) as u8,
                ),
                None,
                &circle,
            );
        }

        let particles: [(f64, f64, f64); 11] = [
            (-0.38, -0.32, 2.2),
            (0.34, -0.29, 2.8),
            (-0.26, 0.23, 3.0),
            (0.22, 0.42, 2.5),
            (0.51, 0.18, 2.2),
            (-0.62, -0.51, 1.9),
            (0.66, -0.49, 2.0),
            (-0.13, -0.58, 2.4),
            (0.12, 0.12, 2.0),
            (-0.49, 0.51, 1.8),
            (0.74, -0.03, 1.8),
        ];
        for (px, py, radius) in particles {
            let particle = Circle::new(
                (center_x + unit * px, center_y + unit * py),
                radius.max(1.0),
            );
            scene.fill(Fill::NonZero, Affine::IDENTITY, orange, None, &particle);
        }

        let axis_stroke = Stroke::new(2.4);
        let origin = (center_x, center_y);
        let axis_len = unit * 0.42;
        for (end, color) in [
            (
                (center_x, center_y - axis_len),
                Color::from_rgb8(91, 196, 111),
            ),
            (
                (center_x + axis_len, center_y),
                Color::from_rgb8(238, 78, 68),
            ),
            (
                (center_x - axis_len * 0.62, center_y + axis_len * 0.62),
                Color::from_rgb8(73, 151, 225),
            ),
        ] {
            scene.stroke(
                &axis_stroke,
                Affine::IDENTITY,
                color,
                None,
                &Line::new(origin, end),
            );
        }
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            orange,
            None,
            &Circle::new(origin, 5.5),
        );
    }

    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn theme(&self) -> Theme {
        Theme {
            density: ame_ui::theme::UiDensity::Standard,
            body_font_size: 14.0,
            title_font_size: 22.0,
            caption_font_size: 11.0,
            panel_radius: 0.0,
            panel_padding_x: 8.0,
            panel_padding_y: 3.0,
            control_radius: 1.0,
            input_radius: 1.0,
            background: Color::from_rgb8(11, 12, 14),
            surface: Color::from_rgb8(24, 26, 29),
            surface_border: Color::from_rgb8(54, 58, 63),
            text: Color::from_rgb8(232, 235, 239),
            secondary_text: Color::from_rgb8(158, 165, 173),
            placeholder_text: Color::from_rgb8(112, 120, 128),
            accent: Color::from_rgb8(255, 112, 28),
            accent_hover: Color::from_rgb8(255, 135, 52),
            accent_pressed: Color::from_rgb8(216, 83, 15),
            accent_text: Color::from_rgb8(255, 255, 255),
            secondary_button: Color::from_rgb8(32, 35, 39),
            secondary_button_hover: Color::from_rgb8(43, 47, 52),
            secondary_button_pressed: Color::from_rgb8(54, 59, 64),
            secondary_button_text: Color::from_rgb8(220, 222, 228),
            destructive_button: Color::from_rgb8(69, 43, 45),
            destructive_button_hover: Color::from_rgb8(84, 49, 52),
            destructive_button_pressed: Color::from_rgb8(98, 52, 55),
            destructive_text: Color::from_rgb8(255, 166, 166),
            disabled_button: Color::from_rgb8(43, 47, 51),
            disabled_text: Color::from_rgb8(112, 114, 120),
            input_background: Color::from_rgb8(13, 13, 13),
            input_border: Color::from_rgb8(64, 70, 76),
            selection: Color::from_rgba8(255, 112, 28, 126),
            focus_ring: Color::from_rgb8(255, 136, 59),
        }
    }

    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(self.ui.view_tree().expect("checked AE workspace compiles"))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::Resized { width, height } = event {
            let compact = *width < 900 || *height < 620;
            let wide = *width >= 1300 && *height >= 700;
            let mut changed = false;
            if compact != self.compact {
                self.compact = compact;
                self.zoom = if compact { "20%" } else { "33%" }.to_owned();
                changed = true;
            }
            if wide != self.wide {
                self.wide = wide;
                changed = true;
            }
            if changed {
                let _ = self.sync_bindings();
            }
        }
        App::on_event(&mut self.ui, event);
        while let Some(action) = self.ui.take_pending_event() {
            if let Err(error) = self.handle_action(action) {
                eprintln!("Ame VFX action failed: {error}");
            }
        }
    }
}

fn draw_timeline(scene: &mut Scene, x: f64, y: f64, width: f64, height: f64, frame: u32) {
    let bounds = Rect::new(x, y, x + width, y + height);
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        Color::from_rgb8(15, 17, 19),
        None,
        &bounds,
    );
    let tracks_top = y + 24.0;
    let track_height = ((height - 30.0) / 5.0).max(14.0);
    let grid = Stroke::new(1.0);
    for second in 0..=5 {
        let tick_x = x + width * f64::from(second) / 5.0;
        scene.stroke(
            &grid,
            Affine::IDENTITY,
            Color::from_rgb8(43, 47, 51),
            None,
            &Line::new((tick_x, y), (tick_x, y + height)),
        );
    }
    for track in 0..5 {
        let row_y = tracks_top + f64::from(track) * track_height;
        scene.stroke(
            &grid,
            Affine::IDENTITY,
            Color::from_rgb8(38, 42, 46),
            None,
            &Line::new((x, row_y), (x + width, row_y)),
        );
        let start = [0.02, 0.12, 0.31, 0.43, 0.20][track as usize];
        let end = [0.22, 0.76, 0.88, 0.94, 0.64][track as usize];
        let clip = Rect::new(
            x + width * start,
            row_y + 4.0,
            x + width * end,
            row_y + track_height - 4.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(220, 93, 34, 150_u8.saturating_sub(track * 12)),
            None,
            &clip,
        );
    }
    let playhead_x = x + width * f64::from(frame.min(300)) / 300.0;
    scene.stroke(
        &Stroke::new(1.5),
        Affine::IDENTITY,
        Color::from_rgb8(255, 116, 28),
        None,
        &Line::new((playhead_x, y), (playhead_x, y + height)),
    );
}

fn format_timecode(frame: u32, fps: u32) -> String {
    let fps = fps.max(1);
    let total_seconds = frame / fps;
    format!(
        "{:02}:{:02}:{:02}:{:02}",
        total_seconds / 3600,
        (total_seconds / 60) % 60,
        total_seconds % 60,
        frame % fps
    )
}

fn parse_timecode(value: &str, fps: u32) -> Option<u32> {
    let [hours, minutes, seconds, frames] = value
        .split(':')
        .map(str::parse::<u32>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?
        .try_into()
        .ok()?;
    let fps = fps.max(1);
    if minutes >= 60 || seconds >= 60 || frames >= fps {
        return None;
    }
    hours
        .checked_mul(3600)?
        .checked_add(minutes.checked_mul(60)?)?
        .checked_add(seconds)?
        .checked_mul(fps)?
        .checked_add(frames)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(AfterEffectsStudio::new()?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoke(app: &mut AfterEffectsStudio, name: &str, value: Option<ActionValue>) {
        app.handle_action(HostAction {
            name: name.to_owned(),
            value,
            target: None,
        })
        .unwrap();
    }

    #[test]
    fn workspace_and_timeline_tabs_change_the_active_panel() {
        let mut app = AfterEffectsStudio::new().unwrap();
        assert_eq!(app.screen, Screen::Home);
        invoke(&mut app, "open_project", None);
        assert_eq!(app.screen, Screen::Editor);
        invoke(&mut app, "workspace_effects", None);
        assert_eq!(app.workspace, Workspace::Effects);
        invoke(&mut app, "go_export", None);
        assert_eq!(app.screen, Screen::Export);
        assert!(app.render_queue);
        invoke(&mut app, "back_to_editor", None);
        assert_eq!(app.screen, Screen::Editor);
        assert!(!app.render_queue);
    }

    #[test]
    fn committed_japanese_text_and_resize_state_are_preserved() {
        let mut app = AfterEffectsStudio::new().unwrap();
        invoke(
            &mut app,
            "layer_changed",
            Some(ActionValue::Text("夕焼けのタイトル".to_owned())),
        );
        assert_eq!(app.layer_name, "夕焼けのタイトル");
        app.on_event(&AmeEvent::Resized {
            width: 640,
            height: 480,
        });
        assert!(app.compact);
        assert_eq!(
            app.ui.state("layer_name"),
            Some(&Value::String("夕焼けのタイトル".to_owned()))
        );
    }
}
