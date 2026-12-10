//! Standard leading-icon + title + caption column row.
//!
//! The text column uses `grow(1)`, so the row needs no hand-computed widths:
//! the layout engine now gives a growing column its intrinsic content width
//! when the row is measured inside a shrink-to-fit parent.

use super::*;

/// The leading glyph of an [`IconTextRow`]: either a name from Ame's built-in
/// SVG set or a caller-supplied SVG [`View`].
#[allow(clippy::large_enum_variant)]
pub enum IconTextRowIcon {
    /// A name understood by [`crate::icons::svg`], e.g. `"wifi"`.
    Name(String),
    /// A fully-built view, e.g. `Svg(my_markup, 28, 28)`.
    View(View),
}

impl From<&str> for IconTextRowIcon {
    fn from(name: &str) -> Self {
        Self::Name(name.to_owned())
    }
}

impl From<String> for IconTextRowIcon {
    fn from(name: String) -> Self {
        Self::Name(name)
    }
}

impl From<View> for IconTextRowIcon {
    fn from(view: View) -> Self {
        Self::View(view)
    }
}

/// Fluent builder returned by [`IconTextRow`]. Converts into a plain [`View`].
pub struct IconTextRowView {
    icon: IconTextRowIcon,
    title: String,
    subtitles: Vec<String>,
    icon_size: u32,
    tint: Option<String>,
}

impl IconTextRowView {
    /// Appends one caption line under the title. Call more than once for a
    /// multi-line subtitle; empty lines are skipped when building the view.
    pub fn subtitle(mut self, text: impl Into<String>) -> Self {
        self.subtitles.push(text.into());
        self
    }

    /// Appends several caption lines at once.
    pub fn subtitles(mut self, lines: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.subtitles.extend(lines.into_iter().map(Into::into));
        self
    }

    /// Logical-pixel size of a built-in icon. Clamped to `8..=256`.
    /// An explicit SVG [`View`] keeps its own declared size.
    pub fn icon_size(mut self, size: u32) -> Self {
        self.icon_size = size.clamp(8, 256);
        self
    }

    /// Optional `#RRGGBB` tint applied to the icon's `currentColor` paths.
    pub fn tint(mut self, color: impl Into<String>) -> Self {
        self.tint = Some(color.into());
        self
    }

    /// Lowers the builder into the ordinary view tree.
    pub fn into_view(self) -> View {
        let Self {
            icon,
            title,
            subtitles,
            icon_size,
            tint,
        } = self;
        let icon = match icon {
            IconTextRowIcon::Name(name) => {
                let fallback = || crate::icons::svg("info", icon_size).unwrap_or_default();
                let source = match &tint {
                    Some(color) => crate::icons::svg_with_color(&name, icon_size, color)
                        .unwrap_or_else(|_| {
                            crate::icons::svg(&name, icon_size).unwrap_or_else(fallback)
                        }),
                    None => crate::icons::svg(&name, icon_size).unwrap_or_else(fallback),
                };
                View::Svg {
                    source,
                    width: icon_size,
                    height: icon_size,
                    fit: ImageFit::Contain,
                    primary: None,
                    secondary: None,
                }
            }
            IconTextRowIcon::View(mut view) => {
                if let (Some(color), View::Svg { primary, .. }) = (&tint, &mut view) {
                    *primary = Some(color.clone());
                }
                view
            }
        };
        let mut lines = Vec::with_capacity(1 + subtitles.len());
        lines.push(View::Text(title).font_size(15).weight(TextWeight::Bold));
        lines.extend(
            subtitles
                .iter()
                .filter(|line| !line.is_empty())
                .map(|line| View::Caption(line.clone()).font_size(11)),
        );
        View::Stack {
            axis: StackAxis::Horizontal,
            spacing: 10,
            children: vec![
                icon,
                // No explicit width: the fixed grow layout fills the slot.
                View::VStack(lines).grow(1),
            ],
        }
    }
}

impl From<IconTextRowView> for View {
    fn from(builder: IconTextRowView) -> Self {
        builder.into_view()
    }
}

/// A standard icon + bold title + caption column row.
///
/// The leading glyph accepts either a built-in icon name or an arbitrary SVG
/// [`View`]; the title is bold and every `.subtitle(...)` adds a caption line.
/// The text column grows into the remaining space with no explicit width.
///
/// ```
/// use ame_ui::view::IconTextRow;
/// let row = IconTextRow("wifi", "Wi-Fi")
///     .subtitle("ctc-")
///     .subtitle("a-717946")
///     .icon_size(28);
/// let view: ame_ui::View = row.into();
/// ```
#[allow(non_snake_case)]
pub fn IconTextRow(icon: impl Into<IconTextRowIcon>, title: impl Into<String>) -> IconTextRowView {
    IconTextRowView {
        icon: icon.into(),
        title: title.into(),
        subtitles: Vec::new(),
        icon_size: 24,
        tint: None,
    }
}
