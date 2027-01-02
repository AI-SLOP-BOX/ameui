//! Pure-Rust Vector PDF 1.4 backend (`#![forbid(unsafe_code)]`).
//!
//! Converts Ame UI vector paths (`vello::kurbo::BezPath`, `Rect`, `RoundedRect`),
//! strokes, fills, clip layers, and text runs into resolution-independent PDF 1.4
//! content streams with valid cross-reference tables (`xref`) and trailers.

#![forbid(unsafe_code)]

use std::fmt::Write as _;
use vello::kurbo::{Affine, BezPath, PathEl, Point, Rect, RoundedRect, Shape};

/// RGBA color in `[0.0, 1.0]` for PDF vector output.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PdfColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl PdfColor {
    pub const BLACK: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    pub const WHITE: Self = Self {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    };

    pub fn from_rgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: f32::from(r) / 255.0,
            g: f32::from(g) / 255.0,
            b: f32::from(b) / 255.0,
            a: f32::from(a) / 255.0,
        }
    }

    /// Converts this PDF color into [`vello::peniko::Color`].
    pub fn to_peniko(self) -> vello::peniko::Color {
        let c = |v: f32| {
            let v = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (v * 255.0).round() as u8
        };
        vello::peniko::Color::from_rgba8(c(self.r), c(self.g), c(self.b), c(self.a))
    }

    /// Creates a [`PdfColor`] from [`vello::peniko::Color`].
    pub fn from_peniko(color: vello::peniko::Color) -> Self {
        let c = color.to_rgba8();
        Self::from_rgba8(c.r, c.g, c.b, c.a)
    }
}

impl From<PdfColor> for vello::peniko::Color {
    fn from(color: PdfColor) -> Self {
        color.to_peniko()
    }
}

impl From<vello::peniko::Color> for PdfColor {
    fn from(color: vello::peniko::Color) -> Self {
        Self::from_peniko(color)
    }
}

/// Vector drawing command recorded into a [`PdfPage`].
#[derive(Debug, Clone, PartialEq)]
pub enum PdfDrawCmd {
    FillPath {
        path: BezPath,
        color: PdfColor,
        transform: Affine,
    },
    StrokePath {
        path: BezPath,
        color: PdfColor,
        width: f64,
        transform: Affine,
    },
    DrawText {
        text: String,
        x: f64,
        y: f64,
        font_size: f64,
        color: PdfColor,
    },
    PushClip {
        rect: Rect,
    },
    PopClip,
}

/// Single vector page (origin at top-left in logical points, converted to PDF bottom-left).
#[derive(Debug, Clone)]
pub struct PdfPage {
    pub width_pt: f64,
    pub height_pt: f64,
    pub commands: Vec<PdfDrawCmd>,
}

impl PdfPage {
    pub fn new(width_pt: f64, height_pt: f64) -> Self {
        Self {
            width_pt: width_pt.max(1.0),
            height_pt: height_pt.max(1.0),
            commands: Vec::new(),
        }
    }

    pub fn a4_portrait() -> Self {
        Self::new(595.28, 841.89)
    }

    pub fn letter_portrait() -> Self {
        Self::new(612.0, 792.0)
    }

    pub fn fill_rect(&mut self, rect: Rect, color: PdfColor) {
        self.commands.push(PdfDrawCmd::FillPath {
            path: rect.to_path(0.1),
            color,
            transform: Affine::IDENTITY,
        });
    }

    pub fn fill_rounded_rect(&mut self, rect: RoundedRect, color: PdfColor) {
        self.commands.push(PdfDrawCmd::FillPath {
            path: rect.to_path(0.1),
            color,
            transform: Affine::IDENTITY,
        });
    }

    pub fn stroke_path(&mut self, path: BezPath, color: PdfColor, width: f64) {
        self.commands.push(PdfDrawCmd::StrokePath {
            path,
            color,
            width: width.max(0.1),
            transform: Affine::IDENTITY,
        });
    }

    pub fn draw_text(
        &mut self,
        text: impl Into<String>,
        x: f64,
        y: f64,
        font_size: f64,
        color: PdfColor,
    ) {
        self.commands.push(PdfDrawCmd::DrawText {
            text: text.into(),
            x,
            y,
            font_size: font_size.max(1.0),
            color,
        });
    }

    pub fn push_clip(&mut self, rect: Rect) {
        self.commands.push(PdfDrawCmd::PushClip { rect });
    }

    pub fn pop_clip(&mut self) {
        self.commands.push(PdfDrawCmd::PopClip);
    }

    /// Distinct translucent alphas (0 < a < 1) used by draw commands, ascending.
    fn alpha_gstates(&self) -> Vec<f32> {
        let mut alphas: Vec<f32> = Vec::new();
        for cmd in &self.commands {
            let color = match cmd {
                PdfDrawCmd::FillPath { color, .. }
                | PdfDrawCmd::StrokePath { color, .. }
                | PdfDrawCmd::DrawText { color, .. } => color,
                _ => continue,
            };
            if color.a > 0.0 && color.a < 1.0 && !alphas.contains(&color.a) {
                alphas.push(color.a);
            }
        }
        alphas.sort_by(f32::total_cmp);
        alphas
    }

    fn to_content_stream(&self) -> String {
        let mut s = String::new();
        let h = self.height_pt;
        let alphas = self.alpha_gstates();
        let mut clip_depth = 0usize;
        for cmd in &self.commands {
            match cmd {
                PdfDrawCmd::FillPath {
                    path,
                    color,
                    transform,
                } => {
                    if color.a <= 0.0 {
                        continue;
                    }
                    let _ = writeln!(s, "q");
                    emit_transform(&mut s, *transform, h);
                    if let Some(name) = gstate_name(&alphas, color.a) {
                        let _ = writeln!(s, "{name} gs");
                    }
                    let _ = writeln!(s, "{:.4} {:.4} {:.4} rg", color.r, color.g, color.b);
                    emit_bez_path(&mut s, path, h);
                    let _ = writeln!(s, "f\nQ");
                }
                PdfDrawCmd::StrokePath {
                    path,
                    color,
                    width,
                    transform,
                } => {
                    if color.a <= 0.0 {
                        continue;
                    }
                    let _ = writeln!(s, "q");
                    emit_transform(&mut s, *transform, h);
                    if let Some(name) = gstate_name(&alphas, color.a) {
                        let _ = writeln!(s, "{name} gs");
                    }
                    let _ = writeln!(s, "{:.4} {:.4} {:.4} RG", color.r, color.g, color.b);
                    let _ = writeln!(s, "{width:.3} w");
                    emit_bez_path(&mut s, path, h);
                    let _ = writeln!(s, "S\nQ");
                }
                PdfDrawCmd::DrawText {
                    text,
                    x,
                    y,
                    font_size,
                    color,
                } => {
                    if color.a <= 0.0 || text.is_empty() {
                        continue;
                    }
                    let pdf_y = h - y - font_size * 0.8;
                    let alpha = gstate_name(&alphas, color.a);
                    if let Some(name) = &alpha {
                        let _ = writeln!(s, "q");
                        let _ = writeln!(s, "{name} gs");
                    }
                    let _ = writeln!(s, "BT");
                    let _ = writeln!(s, "/F1 {font_size:.2} Tf");
                    let _ = writeln!(s, "{:.4} {:.4} {:.4} rg", color.r, color.g, color.b);
                    let _ = writeln!(s, "1 0 0 1 {x:.3} {pdf_y:.3} Tm");
                    let escaped = escape_pdf_literal(text);
                    let _ = writeln!(s, "({escaped}) Tj");
                    let _ = writeln!(s, "ET");
                    if alpha.is_some() {
                        let _ = writeln!(s, "Q");
                    }
                }
                PdfDrawCmd::PushClip { rect } => {
                    clip_depth += 1;
                    let pdf_y = h - rect.y1;
                    let _ = writeln!(
                        s,
                        "q\n{:.3} {:.3} {:.3} {:.3} re\nW\nn",
                        rect.x0,
                        pdf_y,
                        rect.width(),
                        rect.height()
                    );
                }
                PdfDrawCmd::PopClip => {
                    if clip_depth > 0 {
                        clip_depth -= 1;
                        let _ = writeln!(s, "Q");
                    }
                }
            }
        }
        while clip_depth > 0 {
            clip_depth -= 1;
            let _ = writeln!(s, "Q");
        }
        s
    }
}

fn gstate_name(alphas: &[f32], alpha: f32) -> Option<String> {
    alphas
        .iter()
        .position(|candidate| *candidate == alpha)
        .map(|index| format!("/GS{}", index + 1))
}

fn emit_transform(out: &mut String, transform: Affine, page_height: f64) {
    if transform == Affine::IDENTITY {
        return;
    }
    let [a, b, c, d, e, f] = transform.as_coeffs();
    // Conjugate by the top-left -> PDF bottom-left vertical flip so the
    // transform composes with the already-flipped path coordinates.
    let pdf_e = e + c * page_height;
    let pdf_f = page_height - f - d * page_height;
    let clean = |value: f64| if value == 0.0 { 0.0 } else { value };
    let _ = writeln!(
        out,
        "{:.5} {:.5} {:.5} {:.5} {pdf_e:.3} {pdf_f:.3} cm",
        clean(a),
        clean(-b),
        clean(-c),
        clean(d)
    );
}

fn emit_bez_path(out: &mut String, path: &BezPath, page_height: f64) {
    let mut current_point: Option<Point> = None;
    let mut start_point: Option<Point> = None;
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                let _ = writeln!(out, "{:.3} {:.3} m", p.x, page_height - p.y);
                current_point = Some(p);
                start_point = Some(p);
            }
            PathEl::LineTo(p) => {
                let _ = writeln!(out, "{:.3} {:.3} l", p.x, page_height - p.y);
                current_point = Some(p);
            }
            PathEl::QuadTo(p1, p2) => {
                // Exact quadratic-to-cubic degree elevation for PDF `c` operator.
                let p0 = current_point.unwrap_or(p1);
                let c1 = p0 + (2.0 / 3.0) * (p1 - p0);
                let c2 = p2 + (2.0 / 3.0) * (p1 - p2);
                let _ = writeln!(
                    out,
                    "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                    c1.x,
                    page_height - c1.y,
                    c2.x,
                    page_height - c2.y,
                    p2.x,
                    page_height - p2.y
                );
                current_point = Some(p2);
            }
            PathEl::CurveTo(p1, p2, p3) => {
                let _ = writeln!(
                    out,
                    "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c",
                    p1.x,
                    page_height - p1.y,
                    p2.x,
                    page_height - p2.y,
                    p3.x,
                    page_height - p3.y
                );
                current_point = Some(p3);
            }
            PathEl::ClosePath => {
                let _ = writeln!(out, "h");
                current_point = start_point;
            }
        }
    }
}

/// Escapes text for a PDF literal string. Non-ASCII characters (CJK, accented
/// Latin, symbols) are not representable with the built-in Type1 Helvetica
/// font, so they are replaced with `?`. Unicode font embedding (CIDFont with a
/// `ToUnicode` CMap) is tracked as a separate follow-up.
fn escape_pdf_literal(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii() && !c.is_control() => out.push(c),
            _ => out.push('?'),
        }
    }
    out
}

fn pdf_text_string(input: &str) -> String {
    if input.is_ascii() {
        format!("({})", escape_pdf_literal(input))
    } else {
        let mut out = String::from("<FEFF");
        for unit in input.encode_utf16() {
            out.push_str(&format!("{unit:04X}"));
        }
        out.push('>');
        out
    }
}

/// Multi-page vector PDF 1.4 document builder.
#[derive(Debug, Clone, Default)]
pub struct PdfDocument {
    pub title: Option<String>,
    pub pages: Vec<PdfPage>,
}

impl PdfDocument {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn add_page(&mut self, page: PdfPage) {
        self.pages.push(page);
    }

    /// Encodes the document into valid PDF 1.4 bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::<u8>::new();
        buf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

        // Object numbering:
        // 1: Catalog
        // 2: Pages
        // 3: Font (/F1 Helvetica)
        // For each page i (0..N):
        //   4 + 2*i: Page object
        //   5 + 2*i: Content stream object
        let mut offsets = Vec::<usize>::new();
        offsets.push(0); // obj 0 free entry

        let page_count = self.pages.len();
        let kids: String = (0..page_count)
            .map(|i| format!("{} 0 R", 4 + 2 * i))
            .collect::<Vec<_>>()
            .join(" ");

        // Obj 1: Catalog
        offsets.push(buf.len());
        buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

        // Obj 2: Pages
        offsets.push(buf.len());
        let pages_obj =
            format!("2 0 obj\n<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\nendobj\n");
        buf.extend_from_slice(pages_obj.as_bytes());

        // Obj 3: Font
        offsets.push(buf.len());
        buf.extend_from_slice(
            b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
        );

        for (i, page) in self.pages.iter().enumerate() {
            let page_obj_id = 4 + 2 * i;
            let content_obj_id = 5 + 2 * i;
            let stream = page.to_content_stream();

            offsets.push(buf.len());
            let ext_gstate = {
                let alphas = page.alpha_gstates();
                if alphas.is_empty() {
                    String::new()
                } else {
                    let entries: Vec<String> = alphas
                        .iter()
                        .enumerate()
                        .map(|(index, alpha)| {
                            format!(
                                "/GS{} << /Type /ExtGState /ca {alpha:.4} /CA {alpha:.4} >>",
                                index + 1
                            )
                        })
                        .collect();
                    format!(" /ExtGState << {} >>", entries.join(" "))
                }
            };
            let page_obj = format!(
                "{page_obj_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /Font << /F1 3 0 R >>{ext_gstate} >> /Contents {content_obj_id} 0 R >>\nendobj\n",
                page.width_pt, page.height_pt
            );
            buf.extend_from_slice(page_obj.as_bytes());

            offsets.push(buf.len());
            let content_obj = format!(
                "{content_obj_id} 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
                stream.len(),
                stream
            );
            buf.extend_from_slice(content_obj.as_bytes());
        }

        let info_obj_id = 4 + 2 * page_count;
        let mut trailer_info = String::new();
        if let Some(title) = &self.title {
            offsets.push(buf.len());
            let info_obj = format!(
                "{info_obj_id} 0 obj\n<< /Title {} /Producer (Ame UI) >>\nendobj\n",
                pdf_text_string(title)
            );
            buf.extend_from_slice(info_obj.as_bytes());
            trailer_info = format!(" /Info {info_obj_id} 0 R");
        }

        let xref_offset = buf.len();
        let total_objs = offsets.len();
        writeln_bytes(&mut buf, &format!("xref\n0 {total_objs}"));
        buf.extend_from_slice(b"0000000000 65535 f \n");
        for &off in &offsets[1..] {
            let line = format!("{off:010} 00000 n \n");
            buf.extend_from_slice(line.as_bytes());
        }

        let trailer = format!(
            "trailer\n<< /Size {total_objs} /Root 1 0 R{trailer_info} >>\nstartxref\n{xref_offset}\n%%EOF\n"
        );
        buf.extend_from_slice(trailer.as_bytes());
        buf
    }
}

fn writeln_bytes(buf: &mut Vec<u8>, line: &str) {
    buf.extend_from_slice(line.as_bytes());
    buf.push(b'\n');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_document_encodes_valid_header_pages_and_xref() {
        let mut page = PdfPage::a4_portrait();
        page.fill_rounded_rect(
            RoundedRect::new(24.0, 24.0, 224.0, 96.0, 8.0),
            PdfColor::from_rgba8(32, 64, 128, 255),
        );
        page.push_clip(Rect::new(24.0, 24.0, 224.0, 96.0));
        page.draw_text("Hello Ame UI (PDF)", 40.0, 48.0, 14.0, PdfColor::WHITE);
        page.pop_clip();

        let mut doc = PdfDocument::new().with_title("Test");
        doc.add_page(page);
        let bytes = doc.encode();
        let text = String::from_utf8_lossy(&bytes);

        assert!(text.starts_with("%PDF-1.4\n"));
        assert!(text.contains("/Type /Catalog"));
        assert!(text.contains("/Count 1"));
        assert!(text.contains("(Hello Ame UI \\(PDF\\)) Tj"));
        assert!(text.contains("/Title (Test)"), "{text}");
        assert!(text.contains("/Info 6 0 R"), "{text}");
        assert!(text.contains("xref\n0 7\n"));
        assert!(text.ends_with("%%EOF\n"));
    }

    #[test]
    fn pdf_title_uses_utf16_hex_for_non_ascii_titles() {
        let doc = PdfDocument::new().with_title("日本語タイトル");
        let bytes = doc.encode();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Title <FEFF"), "{text}");
        assert!(text.contains("/Info 4 0 R"), "{text}");

        let plain = PdfDocument::new().encode();
        assert!(!String::from_utf8_lossy(&plain).contains("/Info"));
    }

    #[test]
    fn emit_transform_conjugates_by_vertical_flip() {
        let mut out = String::new();
        emit_transform(&mut out, Affine::translate((10.0, 20.0)), 100.0);
        assert_eq!(out, "1.00000 0.00000 0.00000 1.00000 10.000 -20.000 cm\n");

        let mut rotated = String::new();
        emit_transform(
            &mut rotated,
            Affine::rotate(std::f64::consts::FRAC_PI_2),
            100.0,
        );
        assert_eq!(
            rotated,
            "0.00000 -1.00000 1.00000 0.00000 -100.000 100.000 cm\n"
        );
    }

    #[test]
    fn fill_path_with_translation_emits_conjugated_cm() {
        let mut page = PdfPage::new(200.0, 100.0);
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.line_to((10.0, 0.0));
        path.close_path();
        page.commands.push(PdfDrawCmd::FillPath {
            path,
            color: PdfColor::WHITE,
            transform: Affine::translate((10.0, 20.0)),
        });
        let stream = page.to_content_stream();
        assert!(
            stream.contains("1.00000 0.00000 0.00000 1.00000 10.000 -20.000 cm"),
            "unexpected transform stream: {stream}"
        );
    }

    #[test]
    fn quad_to_uses_exact_cubic_degree_elevation() {
        let mut path = BezPath::new();
        path.move_to((0.0, 0.0));
        path.quad_to((30.0, 60.0), (60.0, 0.0));

        let mut out = String::new();
        emit_bez_path(&mut out, &path, 100.0);

        // c1 = (0,0) + 2/3*(30,60) = (20,40) => PDF y = 60
        // c2 = (60,0) + 2/3*(-30,60) = (40,40) => PDF y = 60
        assert_eq!(
            out,
            "0.000 100.000 m\n20.000 60.000 40.000 60.000 60.000 100.000 c\n"
        );
    }

    #[test]
    fn translucent_colors_emit_ext_gstate_resources_and_gs_operators() {
        let mut page = PdfPage::new(100.0, 100.0);
        page.fill_rect(
            Rect::new(0.0, 0.0, 50.0, 50.0),
            PdfColor::from_rgba8(255, 0, 0, 128),
        );
        page.draw_text("fade", 4.0, 20.0, 12.0, PdfColor::from_rgba8(0, 0, 0, 64));
        let mut doc = PdfDocument::new();
        doc.add_page(page);
        let text = String::from_utf8_lossy(&doc.encode()).into_owned();
        assert!(
            text.contains(
                "/ExtGState << /GS1 << /Type /ExtGState /ca 0.2510 /CA 0.2510 >> /GS2 << /Type /ExtGState /ca 0.5020 /CA 0.5020 >> >>"
            ),
            "{text}"
        );
        assert!(text.contains("/GS1 gs"), "{text}");
        assert!(text.contains("/GS2 gs"), "{text}");
    }

    #[test]
    fn opaque_draws_omit_ext_gstate_resources() {
        let mut page = PdfPage::new(10.0, 10.0);
        page.fill_rect(Rect::new(0.0, 0.0, 5.0, 5.0), PdfColor::WHITE);
        let mut doc = PdfDocument::new();
        doc.add_page(page);
        let text = String::from_utf8_lossy(&doc.encode()).into_owned();
        assert!(!text.contains("ExtGState"), "{text}");
        assert!(!text.contains(" gs"), "{text}");
    }

    #[test]
    fn unbalanced_clip_commands_never_emit_an_unmatched_q_or_q() {
        let mut page = PdfPage::new(50.0, 50.0);
        page.pop_clip();
        page.push_clip(Rect::new(0.0, 0.0, 10.0, 10.0));
        let stream = page.to_content_stream();
        assert!(stream.starts_with("q\n"), "{stream}");
        assert_eq!(
            stream.matches("q\n").count(),
            stream.matches("Q\n").count(),
            "{stream}"
        );

        let mut orphan = PdfPage::new(50.0, 50.0);
        orphan.pop_clip();
        orphan.pop_clip();
        assert_eq!(orphan.to_content_stream(), "");
    }
}
