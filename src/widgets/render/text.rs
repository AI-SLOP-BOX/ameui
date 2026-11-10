//! Text, Markdown, and transient menu painting.

use super::*;

pub(super) struct MarkdownLinkPaintContext {
    pub(super) id: ViewId,
    pub(super) clips: Vec<ClipBounds>,
}

const MAX_TEXT_RASTER_PIXELS: u64 = 8 * 1024 * 1024;

/// Composites straight-alpha glyph pixels in draw order. Cosmic Text can emit
/// overlapping color layers (notably for emoji); choosing whichever layer has
/// the larger alpha loses the lower layer and creates incorrect edge colors.
fn blend_glyph_pixel_over(destination: [u8; 4], source: [u8; 4]) -> [u8; 4] {
    let source_alpha = f32::from(source[3]) / 255.0;
    let destination_alpha = f32::from(destination[3]) / 255.0;
    let output_alpha = source_alpha + destination_alpha * (1.0 - source_alpha);
    if output_alpha <= 0.0 {
        return [0; 4];
    }

    let mut output = [0; 4];
    for channel in 0..3 {
        let source_premultiplied = f32::from(source[channel]) * source_alpha;
        let destination_premultiplied =
            f32::from(destination[channel]) * destination_alpha * (1.0 - source_alpha);
        output[channel] = ((source_premultiplied + destination_premultiplied) / output_alpha)
            .round()
            .clamp(0.0, 255.0) as u8;
    }
    output[3] = (output_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
    output
}

fn text_raster_metrics(
    width: f32,
    height: f32,
    font_size: f32,
    requested_scale: f32,
) -> Option<(f32, u32, u32, u32)> {
    if !width.is_finite()
        || !height.is_finite()
        || !font_size.is_finite()
        || !requested_scale.is_finite()
        || width <= 0.0
        || height <= 0.0
        || font_size <= 0.0
        || requested_scale <= 0.0
    {
        return None;
    }

    let logical_width = f64::from(width).max(1.0);
    let logical_height = f64::from(height).max(f64::from(font_size).max(1.0));
    let logical_area = logical_width * logical_height;
    let bounded_scale =
        f64::from(requested_scale).min((MAX_TEXT_RASTER_PIXELS as f64 / logical_area).sqrt());
    let mut raster_scale = bounded_scale as f32;

    for _ in 0..4 {
        if !raster_scale.is_finite() || raster_scale <= 0.0 {
            return None;
        }
        let width_px = (logical_width * f64::from(raster_scale)).ceil().max(1.0);
        let height_px = (f64::from(height).max(f64::from(font_size)) * f64::from(raster_scale))
            .ceil()
            .max(
                (f64::from(font_size) * f64::from(raster_scale))
                    .round()
                    .max(1.0),
            );
        let pixels = width_px * height_px;
        if pixels <= MAX_TEXT_RASTER_PIXELS as f64 {
            let font_px = (f64::from(font_size) * f64::from(raster_scale))
                .round()
                .clamp(1.0, f64::from(u32::MAX)) as u32;
            return Some((
                raster_scale,
                width_px.clamp(1.0, f64::from(u32::MAX)) as u32,
                height_px.clamp(1.0, f64::from(u32::MAX)) as u32,
                font_px,
            ));
        }
        raster_scale *= ((MAX_TEXT_RASTER_PIXELS as f64 / pixels).sqrt() * 0.99) as f32;
    }

    None
}

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_ellipsized_text(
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
        self.draw_overflow_text(
            scene,
            text,
            x,
            y,
            width,
            height,
            font_size,
            color,
            crate::view::TextOverflow::Ellipsis,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_overflow_text(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        overflow: crate::view::TextOverflow,
    ) {
        let visible = self.fit_text_with_overflow(text, width.max(0.0), font_size, overflow);
        self.draw_text(
            scene,
            &visible,
            x,
            y,
            width,
            height,
            font_size,
            color,
            Wrap::None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_text(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
    ) {
        self.draw_text_with_scroll(
            scene,
            text,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_bold_text(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Strong,
            target: None,
        }];
        self.draw_styled_text_with_scroll(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
            self.active_text_alignment,
            None,
            None,
            None,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_text_with_metrics(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        line_height: Option<f32>,
        letter_spacing: Option<f32>,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            target: None,
        }];
        self.draw_styled_text_with_scroll(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            Scroll::default(),
            self.active_text_alignment,
            None,
            None,
            line_height,
            letter_spacing,
        );
    }

    pub(in crate::widgets) fn draw_open_select_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_height: f32,
    ) {
        let Some(identity) = self.open_select.as_ref() else {
            return;
        };
        let Some(select) = self
            .select_bounds
            .iter()
            .find(|select| &select.identity == identity)
            .cloned()
        else {
            self.open_select = None;
            return;
        };
        if select.disabled {
            self.open_select = None;
            return;
        }
        let font_size = theme.typography.body_size as f32;
        let row_height = crate::widgets::menu_item_row_height(font_size);
        let search_height = if select.searchable { 36.0 } else { 0.0 };
        let query = self.select_search_query.to_lowercase();
        let filtered: Vec<usize> = select
            .options
            .iter()
            .enumerate()
            .filter_map(|(index, option)| {
                (!select.searchable
                    || query.is_empty()
                    || option.label.to_lowercase().contains(&query))
                .then_some(index)
            })
            .collect();
        let below_y = select.y + select.height + 4.0;
        let available_below = (viewport_height - 8.0 - below_y - search_height).max(0.0);
        let available_above = (select.y - 32.0 - search_height).max(0.0);
        let rows_below = (available_below / row_height).floor() as usize;
        let rows_above = (available_above / row_height).floor() as usize;
        let show_above = rows_above > rows_below;
        let visible_count = filtered
            .len()
            .min(10)
            .min(rows_below.max(rows_above).max(1));
        let max_start = filtered.len().saturating_sub(visible_count);
        self.select_menu_scroll = self.select_menu_scroll.min(max_start);
        let start = self.select_menu_scroll;
        let end = (start + visible_count).min(filtered.len());
        let top = if show_above {
            select.y - 4.0 - search_height - row_height * visible_count.max(1) as f32
        } else {
            below_y
        };
        if let Some(bounds) = self
            .select_bounds
            .iter_mut()
            .find(|bounds| bounds.identity == select.identity)
        {
            bounds.menu_y = top;
            bounds.menu_start = start;
            bounds.visible_count = end.saturating_sub(start);
            bounds.visible_option_indices = filtered[start..end].to_vec();
            bounds.search_height = search_height;
        }
        let bottom = top + search_height + row_height * visible_count.max(1) as f32;
        let menu = RoundedRect::new(
            f64::from(select.x),
            f64::from(top),
            f64::from(select.x + select.width),
            f64::from(bottom),
            8.0,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &menu);
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &menu,
        );
        if select.searchable {
            let search_box = RoundedRect::new(
                f64::from(select.x + 6.0),
                f64::from(top + 5.0),
                f64::from(select.x + select.width - 6.0),
                f64::from(top + search_height - 5.0),
                5.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.input_background,
                None,
                &search_box,
            );
            let search_text =
                if self.select_search_query.is_empty() && self.select_search_preedit.is_empty() {
                    "Search…".to_owned()
                } else {
                    format!("{}{}", self.select_search_query, self.select_search_preedit)
                };
            self.draw_text(
                scene,
                &search_text,
                select.x + 14.0,
                top + 11.0,
                select.width - 28.0,
                search_height - 14.0,
                font_size,
                if self.select_search_query.is_empty() && self.select_search_preedit.is_empty() {
                    theme.secondary_text
                } else {
                    theme.text
                },
                Wrap::None,
            );
        }
        if filtered.is_empty() {
            self.draw_text(
                scene,
                "No results",
                select.x + 12.0,
                top + search_height + (row_height - font_size) * 0.5,
                select.width - 24.0,
                row_height,
                font_size,
                theme.secondary_text,
                Wrap::None,
            );
        }
        for (row, option_index) in filtered.iter().enumerate().take(end).skip(start) {
            let option = &select.options[*option_index];
            let y = top + search_height + row_height * (row - start) as f32;
            if option.id == select.selected {
                let highlight = RoundedRect::new(
                    f64::from(select.x + 3.0),
                    f64::from(y + 2.0),
                    f64::from(select.x + select.width - 3.0),
                    f64::from(y + row_height - 2.0),
                    5.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.secondary_button_hover,
                    None,
                    &highlight,
                );
            }
            let (_, text_height) = self.measure_text(&option.label, font_size);
            self.draw_text(
                scene,
                &option.label,
                select.x + 12.0,
                y + (row_height - text_height) / 2.0,
                select.width - 24.0,
                text_height + 2.0,
                font_size,
                theme.text,
                Wrap::None,
            );
        }
    }

    pub(in crate::widgets) fn draw_open_context_menu(
        &mut self,
        scene: &mut Scene,
        theme: &Theme,
        viewport_width: f32,
        viewport_height: f32,
    ) {
        let Some(open) = self.open_context_menu.clone() else {
            return;
        };
        let Some(bounds) = self
            .context_menu_bounds
            .iter()
            .find(|bounds| bounds.identity == open.identity)
            .cloned()
        else {
            self.open_context_menu = None;
            return;
        };
        let row_height = crate::widgets::menu_item_row_height(theme.typography.body_size as f32);
        let mut geometry: Vec<ContextMenuPanelBounds> = Vec::new();
        for depth in 0..=open.submenu_path.len() {
            let path = open.submenu_path[..depth].to_vec();
            let Some(items) = crate::widgets::menu_items_at_path(&bounds.items, &path) else {
                break;
            };
            let width = items
                .iter()
                .map(|item| {
                    if item.is_separator {
                        0.0
                    } else {
                        self.measure_text(&item.label, theme.typography.body_size as f32)
                            .0
                            + 56.0
                    }
                })
                .fold(184.0_f32, f32::max)
                .min(360.0)
                .min(viewport_width.max(1.0));
            let visible_rows = items
                .len()
                .min(12)
                .min((((viewport_height - 20.0).max(row_height) / row_height).floor()) as usize)
                .max(1);
            let height = visible_rows as f32 * row_height + 12.0;
            let selected = if depth < open.submenu_path.len() {
                open.submenu_path[depth]
            } else {
                open.selected
            };
            let mut start_index = open.menu_starts.get(depth).copied().unwrap_or(0);
            start_index = start_index
                .max(selected.saturating_add(1).saturating_sub(visible_rows))
                .min(items.len().saturating_sub(visible_rows));
            let (x, y) = if depth == 0 {
                (
                    open.anchor_x
                        .clamp(4.0, (viewport_width - width - 4.0).max(4.0)),
                    open.anchor_y
                        .clamp(4.0, (viewport_height - height - 4.0).max(4.0)),
                )
            } else {
                let parent = &geometry[depth - 1];
                let parent_index = open.submenu_path[depth - 1];
                let row_y = parent.y
                    + 6.0
                    + (parent_index.saturating_sub(parent.start_index)) as f32 * row_height;
                let right = parent.x + parent.width;
                let x = if right + width + 4.0 <= viewport_width {
                    right - 2.0
                } else {
                    (parent.x - width + 2.0).max(4.0)
                };
                // Keep the submenu adjacent to its parent row when it fits;
                // otherwise flip it upward before applying the final viewport
                // clamp. Clamping alone made lower submenu rows drift away from
                // the item that opened them.
                let preferred_y = if row_y + height + 4.0 <= viewport_height {
                    row_y
                } else {
                    row_y + row_height - height
                };
                (
                    x,
                    preferred_y.clamp(4.0, (viewport_height - height - 4.0).max(4.0)),
                )
            };
            geometry.push(ContextMenuPanelBounds {
                path,
                x,
                y,
                width,
                height,
                start_index,
                visible_rows,
            });
        }
        if geometry.is_empty() {
            self.open_context_menu = None;
            return;
        }
        if let Some(state) = &mut self.open_context_menu {
            state.panels = geometry.clone();
            if let Some(current) = geometry.last() {
                state.x = current.x;
                state.y = current.y;
                state.width = current.width;
                state.height = current.height;
            }
        }
        for (depth, panel) in geometry.iter().enumerate() {
            let Some(items) = crate::widgets::menu_items_at_path(&bounds.items, &panel.path) else {
                continue;
            };
            let selected = if depth < open.submenu_path.len() {
                open.submenu_path[depth]
            } else {
                open.selected
            };
            let shadow = RoundedRect::new(
                f64::from(panel.x + 2.0),
                f64::from(panel.y + 3.0),
                f64::from(panel.x + panel.width + 2.0),
                f64::from(panel.y + panel.height + 3.0),
                9.0,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(0, 0, 0, 64),
                None,
                &shadow,
            );
            let shape = RoundedRect::new(
                f64::from(panel.x),
                f64::from(panel.y),
                f64::from(panel.x + panel.width),
                f64::from(panel.y + panel.height),
                8.0,
            );
            scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &shape);
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                theme.surface_border,
                None,
                &shape,
            );
            for (index, item) in items
                .iter()
                .enumerate()
                .skip(panel.start_index)
                .take(panel.visible_rows)
            {
                let row_y = panel.y + 6.0 + (index - panel.start_index) as f32 * row_height;
                if item.is_separator {
                    let separator_y = row_y + row_height * 0.5;
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.0),
                        Affine::IDENTITY,
                        theme.surface_border,
                        None,
                        &vello::kurbo::Line::new(
                            (f64::from(panel.x + 10.0), f64::from(separator_y)),
                            (
                                f64::from(panel.x + panel.width - 10.0),
                                f64::from(separator_y),
                            ),
                        ),
                    );
                    continue;
                }
                if index == selected && !item.disabled {
                    let highlight = RoundedRect::new(
                        f64::from(panel.x + 5.0),
                        f64::from(row_y),
                        f64::from(panel.x + panel.width - 5.0),
                        f64::from(row_y + row_height - 2.0),
                        5.0,
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.secondary_button_hover,
                        None,
                        &highlight,
                    );
                }
                let font_size = theme.typography.body_size as f32;
                let (_, text_height) = self.measure_text(&item.label, font_size);
                self.draw_text(
                    scene,
                    &item.label,
                    panel.x + 14.0,
                    row_y + (row_height - text_height) * 0.5,
                    panel.width - 42.0,
                    text_height + 2.0,
                    font_size,
                    if item.disabled {
                        theme.disabled_text
                    } else {
                        theme.text
                    },
                    Wrap::None,
                );
                if !item.children.is_empty() {
                    self.draw_text(
                        scene,
                        "›",
                        panel.x + panel.width - 22.0,
                        row_y + (row_height - text_height) * 0.5,
                        12.0,
                        text_height + 2.0,
                        font_size,
                        if item.disabled {
                            theme.disabled_text
                        } else {
                            theme.text
                        },
                        Wrap::None,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_text_with_scroll(
        &mut self,
        scene: &mut Scene,
        text: &str,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
    ) {
        let spans = [TextSpan {
            text: text.to_owned(),
            style: TextSpanStyle::Plain,
            target: None,
        }];
        self.draw_styled_text_with_scroll(
            scene,
            &spans,
            x,
            y,
            width,
            height,
            font_size,
            color,
            wrap,
            scroll,
            self.active_text_alignment,
            None,
            None,
            None,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(in crate::widgets) fn draw_markdown(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        theme: &Theme,
        id: ViewId,
        clips: Vec<ClipBounds>,
    ) {
        self.draw_styled_text_with_scroll(
            scene,
            spans,
            x,
            y,
            width,
            height,
            font_size,
            theme.text,
            Wrap::WordOrGlyph,
            Scroll::default(),
            None,
            Some(theme),
            Some(MarkdownLinkPaintContext { id, clips }),
            None,
            None,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_styled_text_with_scroll(
        &mut self,
        scene: &mut Scene,
        spans: &[TextSpan],
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        font_size: f32,
        color: Color,
        wrap: Wrap,
        scroll: Scroll,
        alignment: Option<crate::view::TextAlignment>,
        theme: Option<&Theme>,
        link_context: Option<MarkdownLinkPaintContext>,
        line_height: Option<f32>,
        letter_spacing: Option<f32>,
    ) {
        let mut signature = markdown_render_cache_signature(
            spans,
            self.font_family.as_deref(),
            self.layout_direction,
            theme,
        );
        // Alignment changes raster pixels and shaping placement, so it must
        // participate in both the text-buffer and image-cache identities.
        signature.push_str(match alignment {
            Some(crate::view::TextAlignment::Left) => "|align:left",
            Some(crate::view::TextAlignment::Center) => "|align:center",
            Some(crate::view::TextAlignment::Right) => "|align:right",
            None => "|align:direction",
        });
        signature.push_str(&format!(
            "|line:{}|spacing:{}",
            line_height.map_or_else(|| "default".to_owned(), |value| value.to_bits().to_string()),
            letter_spacing
                .map_or_else(|| "default".to_owned(), |value| value.to_bits().to_string())
        ));
        let requested_scale_factor = usable_scale_factor(self.scale_factor);
        let Some((scale_factor, raster_width, raster_height, scaled_font_size)) =
            text_raster_metrics(width, height, font_size, requested_scale_factor)
        else {
            return;
        };
        let scaled_font_size = scaled_font_size as f32;
        // Text is rasterized into a physical-pixel image before being placed
        // in the vector scene. Keep its origin on the same physical pixel
        // grid so fractional logical layout changes do not make glyph edges
        // pulse between adjacent coverage patterns while scrolling.
        let x = snap_to_physical_pixel(x, scale_factor);
        let y = snap_to_physical_pixel(y, scale_factor);
        let rgba = color.to_rgba8();
        let wrap_key = match wrap {
            Wrap::None => 0,
            Wrap::Glyph => 1,
            Wrap::Word => 2,
            Wrap::WordOrGlyph => 3,
        };
        let image_key = TextImageKey {
            text: signature.clone(),
            font_size: scaled_font_size as u32,
            width: raster_width,
            height: raster_height,
            color: [rgba.r, rgba.g, rgba.b, rgba.a],
            wrap: wrap_key,
            alignment: match alignment {
                Some(crate::view::TextAlignment::Left) => 1,
                Some(crate::view::TextAlignment::Center) => 2,
                Some(crate::view::TextAlignment::Right) => 3,
                None => 0,
            },
            scroll_line: scroll.line,
            scroll_vertical: scroll.vertical.to_bits(),
            scroll_horizontal: scroll.horizontal.to_bits(),
        };
        let link_targets = spans
            .iter()
            .enumerate()
            .filter_map(|(index, span)| {
                (span.style == TextSpanStyle::Link)
                    .then(|| {
                        span.target
                            .as_ref()
                            .map(|target| (index + 1, target.clone()))
                    })
                    .flatten()
            })
            .collect::<HashMap<_, _>>();
        let cache_raster = link_targets.is_empty();
        if cache_raster && let Some(image) = self.text_images.get(&image_key).cloned() {
            self.text_image_clock = self.text_image_clock.wrapping_add(1);
            self.text_image_recency
                .insert(image_key.clone(), self.text_image_clock);
            scene.draw_image(
                &ImageBrush::new(image),
                Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale_factor)),
            );
            return;
        }
        let key = (signature, scaled_font_size as u32);
        self.touch_text_buffer(&key);
        let font_family = self.font_family.clone();
        let layout_direction = self.layout_direction;
        let Self {
            font_system,
            swash_cache,
            text_buffers,
            markdown_link_bounds,
            ..
        } = self;
        let buffer = text_buffers.entry(key).or_insert_with(|| {
            let raster_line_height =
                line_height.unwrap_or(scaled_font_size * TEXT_LINE_HEIGHT_FACTOR) * scale_factor;
            let mut buffer = Buffer::new(
                font_system,
                Metrics::new(scaled_font_size, raster_line_height),
            );
            let default_attrs = ui_font_attrs_with(font_family.as_deref())
                .letter_spacing(letter_spacing.unwrap_or(0.0) * scale_factor);
            let attrs_for = |span: &TextSpan, metadata: usize| {
                let mut attrs = ui_font_attrs_with(font_family.as_deref())
                    .letter_spacing(letter_spacing.unwrap_or(0.0) * scale_factor);
                match span.style {
                    TextSpanStyle::Plain => {}
                    TextSpanStyle::Strong => attrs = attrs.weight(Weight::BOLD),
                    TextSpanStyle::Emphasis => attrs = attrs.style(TextStyle::Italic),
                    TextSpanStyle::Code => attrs = attrs.family(Family::Monospace),
                    TextSpanStyle::Link => {
                        if let Some(theme) = theme {
                            let color = theme.accent.to_rgba8();
                            attrs = attrs
                                .color(TextColor::rgba(color.r, color.g, color.b, color.a))
                                .underline(UnderlineStyle::Single);
                        } else {
                            attrs = attrs.underline(UnderlineStyle::Single);
                        }
                    }
                }
                if span.style != TextSpanStyle::Link
                    && span.style == TextSpanStyle::Code
                    && let Some(theme) = theme
                {
                    let color = theme.secondary_text.to_rgba8();
                    attrs = attrs.color(TextColor::rgba(color.r, color.g, color.b, color.a));
                }
                attrs.metadata(metadata)
            };
            let rich_spans = spans
                .iter()
                .enumerate()
                .map(|(index, span)| {
                    let metadata = if link_targets.contains_key(&(index + 1)) {
                        index + 1
                    } else {
                        0
                    };
                    (span.text.as_str(), attrs_for(span, metadata))
                })
                .collect::<Vec<_>>();
            buffer.set_rich_text(rich_spans, &default_attrs, Shaping::Advanced, None);
            let align = match alignment {
                Some(crate::view::TextAlignment::Left) => Align::Left,
                Some(crate::view::TextAlignment::Center) => Align::Center,
                Some(crate::view::TextAlignment::Right) => Align::Right,
                None => match layout_direction {
                    crate::app::LayoutDirection::LeftToRight => Align::Left,
                    crate::app::LayoutDirection::RightToLeft => Align::Right,
                },
            };
            for line in &mut buffer.lines {
                line.set_align(Some(align));
            }
            buffer
        });
        buffer.set_size(
            Some((width * scale_factor).max(1.0)),
            Some((height * scale_factor).max(scaled_font_size)),
        );
        buffer.set_wrap(wrap);
        // Wrapped labels may need an ellipsis when the allocated height hides
        // later lines. A single-line label already has an intrinsic width;
        // applying height-based ellipsizing there can shorten it even when its
        // full line fits (notably beside fixed-size controls and in badges).
        buffer.set_ellipsize(if wrap == Wrap::None {
            Ellipsize::None
        } else {
            Ellipsize::End(EllipsizeHeightLimit::Height(raster_height as f32))
        });
        buffer.set_scroll(scroll);
        if !link_targets.is_empty() {
            buffer.shape_until_scroll(font_system, false);
            let mut link_rects = HashMap::<(usize, usize), [f32; 4]>::new();
            for run in buffer.layout_runs() {
                for glyph in run
                    .glyphs
                    .iter()
                    .filter(|glyph| link_targets.contains_key(&glyph.metadata))
                {
                    let glyph_x = glyph.x / scale_factor;
                    let glyph_y = run.line_top / scale_factor;
                    let glyph_width = glyph.w.max(1.0) / scale_factor;
                    let glyph_height = run.line_height.max(1.0) / scale_factor;
                    let rect = link_rects.entry((glyph.metadata, run.line_i)).or_insert([
                        glyph_x,
                        glyph_y,
                        glyph_x + glyph_width,
                        glyph_y + glyph_height,
                    ]);
                    rect[0] = rect[0].min(glyph_x);
                    rect[1] = rect[1].min(glyph_y);
                    rect[2] = rect[2].max(glyph_x + glyph_width);
                    rect[3] = rect[3].max(glyph_y + glyph_height);
                }
            }
            if let Some(context) = &link_context {
                for ((metadata, _line), [left, top, right, bottom]) in link_rects {
                    if let Some(target) = link_targets.get(&metadata) {
                        markdown_link_bounds.push(MarkdownLinkBounds {
                            id: context.id,
                            target: target.clone(),
                            x: x + left,
                            y: y + top,
                            width: (right - left).max(1.0),
                            height: (bottom - top).max(1.0),
                            clips: context.clips.clone(),
                        });
                    }
                }
            }
        }
        let Some(pixel_bytes) = (raster_width as usize)
            .checked_mul(raster_height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
        else {
            return;
        };
        let mut pixels = vec![0; pixel_bytes];
        buffer.draw(
            font_system,
            swash_cache,
            TextColor::rgba(rgba.r, rgba.g, rgba.b, rgba.a),
            |pixel_x, pixel_y, glyph_width, glyph_height, pixel_color| {
                let [r, g, b, a] = pixel_color.as_rgba();
                for dy in 0..glyph_height {
                    for dx in 0..glyph_width {
                        let target_x = pixel_x + dx as i32;
                        let target_y = pixel_y + dy as i32;
                        if target_x < 0
                            || target_y < 0
                            || target_x >= raster_width as i32
                            || target_y >= raster_height as i32
                        {
                            continue;
                        }
                        let offset =
                            ((target_y as u32 * raster_width + target_x as u32) * 4) as usize;
                        let destination = [
                            pixels[offset],
                            pixels[offset + 1],
                            pixels[offset + 2],
                            pixels[offset + 3],
                        ];
                        let composited = blend_glyph_pixel_over(destination, [r, g, b, a]);
                        pixels[offset..offset + 4].copy_from_slice(&composited);
                    }
                }
            },
        );
        let image = ImageData {
            data: Blob::new(Arc::new(pixels.into_boxed_slice())),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: raster_width,
            height: raster_height,
        };
        let image_bytes = (raster_width as usize)
            .saturating_mul(raster_height as usize)
            .saturating_mul(4);
        const TEXT_IMAGE_CACHE_LIMIT_BYTES: usize = 16 * 1024 * 1024;
        if cache_raster && image_bytes <= TEXT_IMAGE_CACHE_LIMIT_BYTES {
            while self.text_image_cache_bytes.saturating_add(image_bytes)
                > TEXT_IMAGE_CACHE_LIMIT_BYTES
            {
                let Some(oldest) = self
                    .text_image_recency
                    .iter()
                    .min_by_key(|(_, used_at)| *used_at)
                    .map(|(key, _)| key.clone())
                else {
                    break;
                };
                self.text_image_recency.remove(&oldest);
                if self.text_images.remove(&oldest).is_some() {
                    self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_sub(
                        (oldest.width as usize)
                            .saturating_mul(oldest.height as usize)
                            .saturating_mul(4),
                    );
                }
            }
            self.text_image_cache_bytes = self.text_image_cache_bytes.saturating_add(image_bytes);
            self.text_image_clock = self.text_image_clock.wrapping_add(1);
            self.text_image_recency
                .insert(image_key.clone(), self.text_image_clock);
            self.text_images.insert(image_key, image.clone());
        }
        scene.draw_image(
            &ImageBrush::new(image),
            Affine::translate((f64::from(x), f64::from(y)))
                * Affine::scale(1.0 / f64::from(scale_factor)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::blend_glyph_pixel_over;

    #[test]
    fn overlapping_translucent_glyph_layers_use_source_over_compositing() {
        let red = [255, 0, 0, 128];
        let blue = [0, 0, 255, 128];
        let result = blend_glyph_pixel_over(red, blue);

        assert_eq!(result, [85, 0, 170, 192]);
    }

    #[test]
    fn transparent_glyph_layer_does_not_change_existing_pixel() {
        let destination = [32, 96, 160, 192];
        assert_eq!(
            blend_glyph_pixel_over(destination, [255, 20, 10, 0]),
            destination
        );
    }
}

#[cfg(test)]
mod raster_budget_tests {
    use super::{MAX_TEXT_RASTER_PIXELS, text_raster_metrics};

    #[test]
    fn text_raster_dimensions_stay_inside_the_pixel_budget() {
        for (width, height, font_size, scale) in [
            (1200.0, 800.0, 16.0, 2.0),
            (1.0e30, 1.0e30, 24.0, 4.0),
            (100_000.0, 24.0, 24.0, 3.0),
        ] {
            let (raster_scale, raster_width, raster_height, raster_font_size) =
                text_raster_metrics(width, height, font_size, scale)
                    .expect("finite text bounds should yield safe raster dimensions");
            assert!(raster_scale > 0.0 && raster_scale <= scale);
            assert!(raster_font_size >= 1);
            assert!(u64::from(raster_width) * u64::from(raster_height) <= MAX_TEXT_RASTER_PIXELS);
        }
    }

    #[test]
    fn invalid_text_raster_geometry_is_skipped() {
        assert!(text_raster_metrics(f32::INFINITY, 12.0, 12.0, 2.0).is_none());
        assert!(text_raster_metrics(20.0, 0.0, 12.0, 2.0).is_none());
    }
}
