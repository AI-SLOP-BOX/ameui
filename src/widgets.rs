//! Initial renderer for the built-in declarative widgets.

use std::collections::HashMap;

use cosmic_text::{Attrs, Buffer, Color as TextColor, FontSystem, Metrics, Shaping, SwashCache};
use unicode_segmentation::UnicodeSegmentation;
use vello::{
    Scene,
    kurbo::{Affine, Rect, RoundedRect},
    peniko::{Color, Fill},
};

use crate::{
    app::Viewport,
    event::KeyModifiers,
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

#[derive(Clone, Default, PartialEq)]
struct TextEditorState {
    cursor: usize,
    anchor: usize,
    preedit: String,
    preedit_cursor: Option<(usize, usize)>,
}

#[derive(Clone)]
struct TextFieldBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    value: String,
    editor: State<TextEditorState>,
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
    text_field_bounds: Vec<TextFieldBounds>,
    focused_text_field: Option<crate::view::NodePath>,
    layout_nodes: HashMap<ViewId, taffy::NodeId>,
}

impl Default for WidgetRenderer {
    fn default() -> Self {
        Self {
            font_system: FontSystem::new(),
            swash_cache: SwashCache::new(),
            button_bounds: Vec::new(),
            text_field_bounds: Vec::new(),
            focused_text_field: None,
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
        self.text_field_bounds.clear();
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
        if self.focused_text_field.as_ref().is_some_and(|path| {
            !self
                .text_field_bounds
                .iter()
                .any(|field| &field.identity == path)
        }) {
            self.focused_text_field = None;
        }
        Ok(())
    }

    pub fn set_focus_at(&mut self, x: f64, y: f64) -> bool {
        let next = self
            .text_field_bounds
            .iter()
            .rev()
            .find(|field| contains_field(field, x, y))
            .map(|field| field.identity.clone());
        let changed = self.focused_text_field != next;
        self.focused_text_field = next;
        if let Some(field) = self
            .focused_text_field
            .as_ref()
            .and_then(|path| {
                self.text_field_bounds
                    .iter()
                    .find(|field| &field.identity == path)
            })
            .cloned()
        {
            let text_x = (x as f32 - field.x - 12.0).max(0.0);
            let mut nearest = 0;
            for (byte_index, _) in field
                .value
                .grapheme_indices(true)
                .chain(std::iter::once((field.value.len(), "")))
            {
                let prefix_width = self.measure_text(&field.value[..byte_index], 18.0).0;
                if prefix_width <= text_x {
                    nearest = byte_index;
                } else {
                    break;
                }
            }
            field.editor.update(|editor| {
                editor.cursor = nearest;
                editor.anchor = nearest;
                editor.preedit.clear();
            });
        }
        changed
    }

    pub fn select_to(&mut self, x: f64) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        let text_x = (x as f32 - field.x - 12.0).max(0.0);
        let mut cursor = 0;
        for (byte_index, _) in field
            .value
            .grapheme_indices(true)
            .chain(std::iter::once((field.value.len(), "")))
        {
            if self.measure_text(&field.value[..byte_index], 18.0).0 <= text_x {
                cursor = byte_index;
            } else {
                break;
            }
        }
        let before = field.editor.get();
        field.editor.update(|editor| editor.cursor = cursor);
        before.cursor != field.editor.get().cursor
    }

    pub fn has_text_focus(&self) -> bool {
        self.focused_text_field.is_some()
    }

    pub fn ime_cursor_location(&mut self) -> Option<(f64, f64)> {
        let field = self.focused_field()?.clone();
        let (display, caret) = compose_preedit(&field.value, &field.editor.get());
        let caret = clamp_boundary(&display, caret);
        let x = field.x + 12.0 + self.measure_text(&display[..caret], 18.0).0;
        Some((f64::from(x), f64::from(field.y + 12.0)))
    }

    pub fn insert_text(&mut self, text: &str) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        let text: String = text
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        if text.is_empty() {
            return None;
        }
        field.editor.update(|editor| {
            let (start, end) = selection_range(editor, &next_value);
            next_value.replace_range(start..end, &text);
            editor.cursor = start + text.len();
            editor.anchor = editor.cursor;
            editor.preedit.clear();
            editor.preedit_cursor = None;
        });
        self.update_cached_value(&path, &next_value);
        Some((field.id, next_value))
    }

    pub fn update_preedit(&mut self, text: String, cursor_range: Option<(usize, usize)>) -> bool {
        let Some(field) = self.focused_field().cloned() else {
            return false;
        };
        field.editor.update(|editor| {
            editor.preedit = text;
            editor.preedit_cursor = cursor_range;
        });
        true
    }

    pub fn edit_key(&mut self, key: &str, modifiers: KeyModifiers) -> Option<(ViewId, String)> {
        let field = self.focused_field()?.clone();
        let path = field.identity.clone();
        let mut next_value = field.value.clone();
        let mut changed = false;
        field.editor.update(|editor| {
            let (start, end) = selection_range(editor, &next_value);
            match key {
                "a" | "A" if modifiers.control || modifiers.super_key => {
                    editor.anchor = 0;
                    editor.cursor = next_value.len();
                }
                "Named(Backspace)" | "Named(Delete)" if start != end => {
                    next_value.replace_range(start..end, "");
                    editor.cursor = start;
                    editor.anchor = start;
                    changed = true;
                }
                "Named(Backspace)" if start > 0 => {
                    let previous = previous_boundary(&next_value, start);
                    next_value.replace_range(previous..start, "");
                    editor.cursor = previous;
                    editor.anchor = previous;
                    changed = true;
                }
                "Named(Delete)" if end < next_value.len() => {
                    let next = next_boundary(&next_value, end);
                    next_value.replace_range(end..next, "");
                    editor.cursor = end;
                    editor.anchor = end;
                    changed = true;
                }
                "Named(ArrowLeft)" => {
                    let cursor = if !modifiers.shift && start != end {
                        start
                    } else {
                        previous_boundary(&next_value, editor.cursor)
                    };
                    editor.cursor = cursor;
                    if !modifiers.shift {
                        editor.anchor = cursor;
                    }
                }
                "Named(ArrowRight)" => {
                    let cursor = if !modifiers.shift && start != end {
                        end
                    } else {
                        next_boundary(&next_value, editor.cursor)
                    };
                    editor.cursor = cursor;
                    if !modifiers.shift {
                        editor.anchor = cursor;
                    }
                }
                "Named(Home)" => {
                    editor.cursor = 0;
                    if !modifiers.shift {
                        editor.anchor = 0;
                    }
                }
                "Named(End)" => {
                    editor.cursor = next_value.len();
                    if !modifiers.shift {
                        editor.anchor = editor.cursor;
                    }
                }
                _ => {}
            }
        });
        if changed {
            self.update_cached_value(&path, &next_value);
            Some((field.id, next_value))
        } else {
            None
        }
    }

    fn update_cached_value(&mut self, path: &crate::view::NodePath, value: &str) {
        if let Some(field) = self
            .text_field_bounds
            .iter_mut()
            .find(|field| &field.identity == path)
        {
            field.value = value.to_owned();
        }
    }

    fn focused_field(&self) -> Option<&TextFieldBounds> {
        let path = self.focused_text_field.as_ref()?;
        self.text_field_bounds
            .iter()
            .find(|field| &field.identity == path)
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
            ViewKind::TextField { .. } => layout.new_leaf(FlexStyle {
                size: LayoutSize {
                    width: length(320.0),
                    height: length(48.0),
                },
                ..Default::default()
            }),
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
            ViewKind::TextField { value, placeholder } => {
                let editor = states
                    .state_for(&node.identity, TextEditorState::default())
                    .map_err(|error| error.to_string())?;
                let focused = self.focused_text_field.as_ref() == Some(&node.identity);
                let field_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + bounds.size.width),
                    f64::from(y + bounds.size.height),
                    8.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    if focused {
                        Color::from_rgb8(37, 43, 56)
                    } else {
                        Color::from_rgb8(29, 34, 45)
                    },
                    None,
                    &field_rect,
                );
                let editor_value = editor.get();
                let (display_value, caret) = compose_preedit(value, &editor_value);
                let shown = if display_value.is_empty() {
                    placeholder.as_str()
                } else {
                    display_value.as_str()
                };
                let text_color = if display_value.is_empty() {
                    Color::from_rgb8(130, 139, 155)
                } else {
                    Color::from_rgb8(238, 241, 250)
                };
                let (selection_start, selection_end) = selection_range(&editor_value, value);
                if focused && selection_start != selection_end {
                    let start_x = x + 12.0 + self.measure_text(&value[..selection_start], 18.0).0;
                    let end_x = x + 12.0 + self.measure_text(&value[..selection_end], 18.0).0;
                    let selection_rect = Rect::new(
                        f64::from(start_x),
                        f64::from(y + 13.0),
                        f64::from(end_x),
                        f64::from(y + 35.0),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgba8(74, 111, 175, 130),
                        None,
                        &selection_rect,
                    );
                }
                self.draw_text(
                    scene,
                    shown,
                    x + 12.0,
                    y + 14.0,
                    bounds.size.width - 24.0,
                    24.0,
                    18.0,
                    text_color,
                );
                if focused && !editor_value.preedit.is_empty() {
                    let (composition_start, _) = selection_range(&editor_value, value);
                    let start_x = x + 12.0 + self.measure_text(&value[..composition_start], 18.0).0;
                    let end_x = start_x + self.measure_text(&editor_value.preedit, 18.0).0;
                    let underline = Rect::new(
                        f64::from(start_x),
                        f64::from(y + 36.0),
                        f64::from(end_x.max(start_x + 1.0)),
                        f64::from(y + 37.0),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgb8(142, 181, 248),
                        None,
                        &underline,
                    );
                }
                if focused {
                    let caret_index = clamp_boundary(&display_value, caret);
                    let caret_x =
                        x + 12.0 + self.measure_text(&display_value[..caret_index], 18.0).0;
                    let caret_rect = Rect::new(
                        f64::from(caret_x),
                        f64::from(y + 12.0),
                        f64::from(caret_x + 1.0),
                        f64::from(y + 36.0),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        Color::from_rgb8(238, 241, 250),
                        None,
                        &caret_rect,
                    );
                }
                self.text_field_bounds.push(TextFieldBounds {
                    id: node.id,
                    identity: node.identity.clone(),
                    value: value.clone(),
                    editor,
                    x,
                    y,
                    width: bounds.size.width,
                    height: bounds.size.height,
                });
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

fn contains_field(bounds: &TextFieldBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x + bounds.width)
        && y < f64::from(bounds.y + bounds.height)
}

fn selection_range(editor: &TextEditorState, value: &str) -> (usize, usize) {
    let cursor = clamp_boundary(value, editor.cursor);
    let anchor = clamp_boundary(value, editor.anchor);
    (cursor.min(anchor), cursor.max(anchor))
}

fn clamp_boundary(value: &str, index: usize) -> usize {
    let mut index = index.min(value.len());
    while !value.is_char_boundary(index) {
        index -= 1;
    }
    value
        .grapheme_indices(true)
        .map(|(boundary, _)| boundary)
        .take_while(|boundary| *boundary <= index)
        .last()
        .unwrap_or(0)
}

fn previous_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[..index]
        .grapheme_indices(true)
        .next_back()
        .map_or(0, |(index, _)| index)
}

fn next_boundary(value: &str, index: usize) -> usize {
    let index = clamp_boundary(value, index);
    value[index..]
        .graphemes(true)
        .next()
        .map_or(value.len(), |grapheme| index + grapheme.len())
}

fn compose_preedit(value: &str, editor: &TextEditorState) -> (String, usize) {
    let (start, end) = selection_range(editor, value);
    let cursor_offset = editor
        .preedit_cursor
        .map(|(_, end)| clamp_boundary(&editor.preedit, end))
        .unwrap_or(editor.preedit.len());
    let mut display = String::with_capacity(value.len() + editor.preedit.len());
    display.push_str(&value[..start]);
    display.push_str(&editor.preedit);
    display.push_str(&value[end..]);
    (display, start + cursor_offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_moves_by_grapheme_not_inside_a_combining_character() {
        let text = "か\u{3099}";
        assert_eq!(previous_boundary(text, text.len()), 0);
        assert_eq!(next_boundary(text, 0), text.len());
        assert_eq!(clamp_boundary(text, 3), 0);
    }

    #[test]
    fn ime_preedit_is_composed_without_changing_committed_text() {
        let committed = "タスク";
        let editor = TextEditorState {
            cursor: "タ".len(),
            anchor: "タ".len(),
            preedit: "にゅう".to_owned(),
            preedit_cursor: Some((0, "にゅ".len())),
        };

        let (display, caret) = compose_preedit(committed, &editor);

        assert_eq!(display, "タにゅうスク");
        assert_eq!(caret, "タにゅ".len());
        assert_eq!(committed, "タスク");
    }
}
