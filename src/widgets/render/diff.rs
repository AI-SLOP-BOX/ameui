use super::*;
use crate::layout::LayoutBox;

impl WidgetRenderer {
    pub(super) fn paint_diff_node(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &LayoutBox,
        x: f32,
        y: f32,
        theme: &Theme,
        rows: &[crate::view::DiffRow],
        mode: &crate::view::DiffMode,
    ) {
                let width = bounds.size.width.max(320.0);
                let row_height = compact_control_height(self.theme.body_font_size);
                let font_size = (self.theme.body_font_size * 0.9).max(10.0);
                let gutter = 36.0_f32;
                let split = *mode == crate::view::DiffMode::Split;
                let panel = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + width),
                    f64::from(y + bounds.size.height),
                    6.0,
                );
                scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &panel);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    theme.surface_border,
                    None,
                    &panel,
                );
                let added = Color::from_rgba8(48, 209, 88, 42);
                let removed = Color::from_rgba8(255, 105, 97, 42);
                let added_word = Color::from_rgba8(48, 209, 88, 96);
                let removed_word = Color::from_rgba8(255, 105, 97, 96);

                /// A resolved line ready to paint, borrowed from the tree.
                #[derive(Clone)]
                struct DiffCell<'a> {
                    kind: u8,
                    number: u32,
                    text: std::borrow::Cow<'a, str>,
                    highlights: &'a [(u32, u32)],
                }
                impl<'a> DiffCell<'a> {
                    fn equal(number: u32, text: &'a str) -> Self {
                        Self {
                            kind: 0,
                            number,
                            text: std::borrow::Cow::Borrowed(text),
                            highlights: &[],
                        }
                    }
                    fn changed(kind: u8, number: u32, line: &'a crate::view::DiffLine) -> Self {
                        Self {
                            kind,
                            number,
                            text: std::borrow::Cow::Borrowed(&line.text),
                            highlights: &line.highlights,
                        }
                    }
                }

                // Pair adjacent delete/insert runs positionally so split
                // columns stay aligned and unified rows read as -/+ blocks.
                let mut split_rows: Vec<(Option<DiffCell>, Option<DiffCell>)> =
                    Vec::with_capacity(rows.len());
                let mut unified_rows: Vec<DiffCell> = Vec::new();
                let mut index = 0;
                while index < rows.len() {
                    match &rows[index] {
                        crate::view::DiffRow::Equal {
                            old_number,
                            new_number,
                            text,
                        } => {
                            split_rows.push((
                                Some(DiffCell::equal(*old_number, text)),
                                Some(DiffCell::equal(*new_number, text)),
                            ));
                            unified_rows.push(DiffCell::equal(*old_number, text));
                            index += 1;
                        }
                        crate::view::DiffRow::Delete { .. } => {
                            let mut deletes = Vec::new();
                            while index < rows.len()
                                && matches!(rows[index], crate::view::DiffRow::Delete { .. })
                            {
                                deletes.push(index);
                                index += 1;
                            }
                            let mut inserts = Vec::new();
                            while index < rows.len()
                                && matches!(rows[index], crate::view::DiffRow::Insert { .. })
                            {
                                inserts.push(index);
                                index += 1;
                            }
                            for row in 0..deletes.len().max(inserts.len()) {
                                let old_cell = deletes.get(row).and_then(|i| match &rows[*i] {
                                    crate::view::DiffRow::Delete { old_number, line } => {
                                        Some(DiffCell::changed(1, *old_number, line))
                                    }
                                    _ => None,
                                });
                                let new_cell = inserts.get(row).and_then(|i| match &rows[*i] {
                                    crate::view::DiffRow::Insert { new_number, line } => {
                                        Some(DiffCell::changed(2, *new_number, line))
                                    }
                                    _ => None,
                                });
                                split_rows.push((old_cell, new_cell));
                            }
                            for i in deletes {
                                if let crate::view::DiffRow::Delete { old_number, line } = &rows[i]
                                {
                                    unified_rows.push(DiffCell::changed(1, *old_number, line));
                                }
                            }
                            for i in inserts {
                                if let crate::view::DiffRow::Insert { new_number, line } = &rows[i]
                                {
                                    unified_rows.push(DiffCell::changed(2, *new_number, line));
                                }
                            }
                        }
                        crate::view::DiffRow::Insert { .. } => {
                            while index < rows.len()
                                && matches!(rows[index], crate::view::DiffRow::Insert { .. })
                            {
                                if let crate::view::DiffRow::Insert { new_number, line } =
                                    &rows[index]
                                {
                                    split_rows.push((
                                        None,
                                        Some(DiffCell::changed(2, *new_number, line)),
                                    ));
                                    unified_rows.push(DiffCell::changed(2, *new_number, line));
                                }
                                index += 1;
                            }
                        }
                    }
                }

                let column_width = if split {
                    ((width - 8.0) / 2.0).floor()
                } else {
                    width - 8.0
                };
                let draw_cell = |scene: &mut Scene,
                                 renderer: &mut WidgetRenderer,
                                 theme: &Theme,
                                 cell: &Option<DiffCell>,
                                 cell_x: f32,
                                 row_y: f32| {
                    let Some(cell) = cell else {
                        return;
                    };
                    let (tint, word_tint): (Option<Color>, Option<Color>) = match cell.kind {
                        1 => (Some(removed), Some(removed_word)),
                        2 => (Some(added), Some(added_word)),
                        _ => (None, None),
                    };
                    if let Some(tint) = tint {
                        let strip = RoundedRect::new(
                            f64::from(cell_x),
                            f64::from(row_y),
                            f64::from(cell_x + column_width),
                            f64::from(row_y + row_height),
                            0.0,
                        );
                        scene.fill(Fill::NonZero, Affine::IDENTITY, tint, None, &strip);
                    }
                    let number_text = cell.number.to_string();
                    let (_, number_h) = renderer.measure_text(&number_text, font_size);
                    renderer.draw_text(
                        scene,
                        &number_text,
                        cell_x + 4.0,
                        row_y + (row_height - number_h) / 2.0,
                        (gutter - 8.0).max(1.0),
                        number_h + 2.0,
                        font_size,
                        theme.secondary_text,
                        Wrap::None,
                    );
                    let marker = match cell.kind {
                        1 => "-",
                        2 => "+",
                        _ => "",
                    };
                    let marker_width = if marker.is_empty() { 0.0 } else { 12.0 };
                    if !marker.is_empty() {
                        renderer.draw_text(
                            scene,
                            marker,
                            cell_x + gutter,
                            row_y + (row_height - number_h) / 2.0,
                            12.0,
                            number_h + 2.0,
                            font_size,
                            theme.secondary_text,
                            Wrap::None,
                        );
                    }
                    let text_x = cell_x + gutter + marker_width;
                    let available = (column_width - (text_x - cell_x) - 4.0).max(1.0);
                    if cell.highlights.is_empty() {
                        let (_, line_h) = renderer.measure_text(&cell.text, font_size);
                        renderer.draw_text(
                            scene,
                            &cell.text,
                            text_x,
                            row_y + (row_height - line_h) / 2.0,
                            available,
                            line_h + 2.0,
                            font_size,
                            theme.text,
                            Wrap::None,
                        );
                    } else {
                        // Draw changed words over tinted rects, equal runs in
                        // the secondary color, without re-running the diff.
                        let text = &cell.text;
                        let mut cursor = 0usize;
                        let mut pen_x = text_x;
                        let mut segments: Vec<(usize, usize, bool)> = Vec::new();
                        for &(start, len) in cell.highlights {
                            if start as usize > cursor {
                                segments.push((cursor, start as usize - cursor, false));
                            }
                            segments.push((start as usize, len as usize, true));
                            cursor = start as usize + len as usize;
                        }
                        if cursor < text.len() {
                            segments.push((cursor, text.len() - cursor, false));
                        }
                        for (start, len, highlighted) in segments {
                            let Some(piece) = text.get(start..start + len) else {
                                continue;
                            };
                            let (piece_w, piece_h) = renderer.measure_text(piece, font_size);
                            if let Some(word_tint) = highlighted.then_some(word_tint).flatten() {
                                let word_rect = RoundedRect::new(
                                    f64::from(pen_x),
                                    f64::from(row_y + 1.0),
                                    f64::from(pen_x + piece_w),
                                    f64::from(row_y + row_height - 1.0),
                                    2.0,
                                );
                                scene.fill(
                                    Fill::NonZero,
                                    Affine::IDENTITY,
                                    word_tint,
                                    None,
                                    &word_rect,
                                );
                            }
                            renderer.draw_text(
                                scene,
                                piece,
                                pen_x,
                                row_y + (row_height - piece_h) / 2.0,
                                (piece_w + 2.0).max(1.0),
                                piece_h + 2.0,
                                font_size,
                                if highlighted {
                                    theme.text
                                } else {
                                    theme.secondary_text
                                },
                                Wrap::None,
                            );
                            pen_x += piece_w;
                            if pen_x > text_x + available {
                                break;
                            }
                        }
                    }
                };
                if split {
                    for (row_index, (old_cell, new_cell)) in split_rows.iter().enumerate() {
                        let row_y = y + 4.0 + row_height * row_index as f32;
                        if row_y + row_height > y + bounds.size.height {
                            break;
                        }
                        draw_cell(scene, self, theme, old_cell, x + 4.0, row_y);
                        draw_cell(scene, self, theme, new_cell, x + 4.0 + column_width, row_y);
                    }
                } else {
                    for (row_index, cell) in unified_rows.iter().enumerate() {
                        let row_y = y + 4.0 + row_height * row_index as f32;
                        if row_y + row_height > y + bounds.size.height {
                            break;
                        }
                        draw_cell(scene, self, theme, &Some(cell.clone()), x + 4.0, row_y);
                    }
                }
    }
}
