//! Initial renderer for the built-in declarative widgets.

use std::collections::HashMap;

use cosmic_text::{Attrs, Buffer, Color as TextColor, FontSystem, Metrics, Shaping, SwashCache};
use vello::{
    Scene,
    kurbo::{Affine, Rect, RoundedRect},
    peniko::{Color, Fill},
};

use crate::{
    app::Viewport,
    layout::{FlexStyle, LayoutSize, LayoutTree, length},
    state::{State, ViewStateStore},
    view::{ViewId, ViewKind, ViewNode, ViewTree},
};

#[derive(Clone)]
struct ButtonBounds {
    id: ViewId,
    hovered: State<bool>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

/// Shapes text with cosmic-text and paints the first built-in widgets with Vello.
pub struct WidgetRenderer {
    font_system: FontSystem,
    swash_cache: SwashCache,
    button_bounds: Vec<ButtonBounds>,
    layout_nodes: HashMap<ViewId, taffy::NodeId>,
}

impl Default for WidgetRenderer {
    fn default() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            button_bounds: Vec::new(),
            layout_nodes: HashMap::new(),
        }
    }
}

impl WidgetRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Layout and paint the current view tree into the frame's Vello scene.
    pub fn draw(
        &mut self,
        scene: &mut Scene,
        tree: &ViewTree,
        viewport: Viewport,
        states: &mut ViewStateStore,
    ) -> Result<(), String> {
        self.button_bounds.clear();
        self.layout_nodes.clear();
        let mut layout = LayoutTree::new();
        let content = self.create_layout_node(&mut layout, &tree.root)?;
        let root = layout.new_with_children(
            FlexStyle {
                size: LayoutSize {
                    width: length(viewport.width as f32),
                    height: length(viewport.height as f32),
                },
                align_items: taffy::AlignItems::CENTER,
                justify_content: taffy::JustifyContent::CENTER,
                ..Default::default()
            },
            &[content],
        )?;
        layout.compute(root, viewport.width as f32, viewport.height as f32)?;
        self.paint_node(scene, &layout, &tree.root, states, 0.0, 0.0)?;
        Ok(())
    }

    /// Updates persistent hover state using a structural node identity.
    pub fn update_hover(&mut self, x: f64, y: f64) -> bool {
        let mut changed = false;
        for bounds in &self.button_bounds {
            let hovered = contains(bounds, x, y);
            if bounds.hovered.get() != hovered {
                bounds.hovered.set(hovered);
                changed = true;
            }
        }
        changed
    }

    pub fn clear_hover(&mut self) -> bool {
        let mut changed = false;
        for bounds in &self.button_bounds {
            if bounds.hovered.get() {
                bounds.hovered.set(false);
                changed = true;
            }
        }
        changed
    }

    /// Returns the topmost button containing a point in physical window pixels.
    pub fn button_at(&self, x: f64, y: f64) -> Option<ViewId> {
        self.button_bounds
            .iter()
            .rev()
            .find(|bounds| contains(bounds, x, y))
            .map(|bounds| bounds.id)
    }

    fn create_layout_node(
        &mut self,
        layout: &mut LayoutTree,
        node: &ViewNode,
    ) -> Result<taffy::NodeId, String> {
        let layout_node = match &node.kind {
            ViewKind::VStack | ViewKind::ForEach | ViewKind::Conditional { .. } => {
                let children = node
                    .children
                    .iter()
                    .map(|child| self.create_layout_node(layout, child))
                    .collect::<Result<Vec<_>, _>>()?;
                let style = FlexStyle {
                    flex_direction: taffy::FlexDirection::Column,
                    align_items: taffy::AlignItems::CENTER,
                    gap: LayoutSize {
                        width: length(0.0),
                        height: length(14.0),
                    },
                    ..Default::default()
                };
                if children.is_empty() {
                    layout.new_leaf(style)
                } else {
                    layout.new_with_children(style, &children)
                }
            }
            ViewKind::Text(text) => {
                let (width, height) = self.measure_text(text, 22.0);
                layout.new_leaf(FlexStyle {
                    size: LayoutSize {
                        width: length(width),
                        height: length(height),
                    },
                    ..Default::default()
                })
            }
            ViewKind::Button(label) => {
                let (text_width, _) = self.measure_text(label, 18.0);
                layout.new_leaf(FlexStyle {
                    size: LayoutSize {
                        width: length(text_width + 32.0),
                        height: length(46.0),
                    },
                    ..Default::default()
                })
            }
        }?;
        self.layout_nodes.insert(node.id, layout_node);
        Ok(layout_node)
    }

    fn measure_text(&mut self, text: &str, font_size: f32) -> (f32, f32) {
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(None, None);
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        let mut buffer = buffer.borrow_with(&mut self.font_system);
        let width = buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0_f32, f32::max);
        let height = buffer
            .layout_runs()
            .map(|run| run.line_height)
            .sum::<f32>()
            .max(font_size * 1.35);
        (width.max(1.0), height)
    }

    fn paint_node(
        &mut self,
        scene: &mut Scene,
        layout: &LayoutTree,
        node: &ViewNode,
        states: &mut ViewStateStore,
        parent_x: f32,
        parent_y: f32,
    ) -> Result<(), String> {
        let layout_node = *self
            .layout_nodes
            .get(&node.id)
            .ok_or_else(|| format!("missing computed layout node for {:?}", node.id))?;
        let bounds = layout.layout(layout_node)?;
        // Taffy reports each node's location relative to its parent. Convert
        // once here so paint coordinates and pointer hit regions share the
        // same viewport-space origin.
        let x = parent_x + bounds.location.x;
        let y = parent_y + bounds.location.y;
        match &node.kind {
            ViewKind::VStack | ViewKind::ForEach | ViewKind::Conditional { .. } => {
                for child in &node.children {
                    self.paint_node(scene, layout, child, states, x, y)?;
                }
            }
            ViewKind::Text(text) => {
                self.draw_text(
                    scene,
                    text,
                    x + 1.0,
                    y,
                    bounds.size.width,
                    bounds.size.height,
                    22.0,
                    Color::from_rgb8(238, 241, 250),
                );
            }
            ViewKind::Button(label) => {
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    12.0,
                );
                let fill = if hovered.get() {
                    Color::from_rgb8(86, 116, 168)
                } else {
                    Color::from_rgb8(67, 91, 133)
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &rect);
                self.button_bounds.push(ButtonBounds {
                    id: node.id,
                    hovered,
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                });
                let (text_width, text_height) = self.measure_text(label, 18.0);
                self.draw_text(
                    scene,
                    label,
                    x + (bounds.size.width - text_width) / 2.0,
                    y + (bounds.size.height - text_height) / 2.0,
                    text_width + 2.0,
                    text_height + 2.0,
                    18.0,
                    Color::from_rgb8(255, 255, 255),
                );
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
    ) {
        let mut buffer = Buffer::new(
            &mut self.font_system,
            Metrics::new(font_size, font_size * 1.35),
        );
        buffer.set_size(Some(width.max(1.0)), Some(height.max(font_size)));
        buffer.set_text(text, &Attrs::new(), Shaping::Advanced, None);
        let rgba = color.to_rgba8();
        buffer.draw(
            &mut self.font_system,
            &mut self.swash_cache,
            TextColor::rgba(rgba.r, rgba.g, rgba.b, rgba.a),
            |pixel_x, pixel_y, pixel_width, pixel_height, pixel_color| {
                let [r, g, b, a] = pixel_color.as_rgba();
                let rect = Rect::new(
                    f64::from(x + pixel_x as f32),
                    f64::from(y + pixel_y as f32),
                    f64::from(x + pixel_x as f32 + pixel_width as f32),
                    f64::from(y + pixel_y as f32 + pixel_height as f32),
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(r, g, b, a),
                    None,
                    &rect,
                );
            },
        );
    }
}

fn contains(bounds: &ButtonBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
}
