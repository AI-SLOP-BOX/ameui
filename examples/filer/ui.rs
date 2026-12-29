//! Declarative AmeUI views for the filer flagship.
//!
//! This module is pure view construction: it receives an owned snapshot of the
//! controller state plus the resolved design tokens and returns one `View`.
//! No filesystem access, no process spawning and no engine calls happen here.
//! Thumbnails are plain `AssetImage` nodes keyed by the stable hash produced by
//! `ame_ui::filer_thumbnails::thumb_key`; a kind glyph is the fallback.

use std::path::PathBuf;

use ame_ui::{
    design_theme::{ResolvedTheme, Rgba},
    filer_model::{FileKind, SortColumn, SortMode},
    view::{
        AssetImageWithFit, ButtonView, CrossAlignment, ImageFit, SoftShadowSpec, StackAxis,
        TextFieldView, View, for_each,
    },
};

use crate::FilerControllers;

/// One list row, already formatted by the controller. Owned so `for_each`
/// callbacks can capture it without borrowing the app.
#[derive(Clone, Debug)]
pub struct RowView {
    pub index: usize,
    pub name: String,
    pub path: PathBuf,
    pub kind: FileKind,
    pub extension: String,
    pub size_label: String,
    pub modified_label: String,
    pub selected: bool,
    pub focused: bool,
    pub thumb: Option<String>,
}

/// Quick Look-style details for the current selection.
#[derive(Clone, Debug)]
pub struct PreviewView {
    pub name: String,
    pub kind: FileKind,
    pub size_label: String,
    pub modified_label: String,
    pub path: String,
    pub thumb: Option<String>,
}

/// One clickable breadcrumb segment (the first entry is the filesystem root).
#[derive(Clone, Debug)]
pub struct Crumb {
    pub label: String,
    pub path: PathBuf,
}

/// Everything `build_view` needs, computed once per frame by the App.
#[derive(Clone, Debug)]
pub struct FilerUi {
    pub crumbs: Vec<Crumb>,
    pub rows: Vec<RowView>,
    pub preview: Option<PreviewView>,
    pub result_count: usize,
    pub selected_count: usize,
    pub sort: SortMode,
    pub query: String,
    pub show_hidden: bool,
    pub can_back: bool,
    pub can_forward: bool,
    pub last_open: Option<String>,
    pub live: bool,
    /// Result of the last real file operation (copy/move/rename/trash/new
    /// folder), shown in the footer so the user can see an action took effect.
    pub last_action: String,
    /// Active clipboard/modal operation label (`none`, `copy`, `cut`, ...).
    pub pending_op: &'static str,
}

/// `#RRGGBB` for the token colors consumed by `CardStyled` / `ButtonView`.
fn hex(color: Rgba) -> String {
    let byte = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    )
}

/// Blend `fg` over `bg` at `alpha` and return a `#RRGGBB` string. `surface_styled`
/// only accepts opaque hex, so translucent hairlines/tints are pre-composited.
fn blend(fg: Rgba, bg: Rgba, alpha: f32) -> String {
    let a = alpha.clamp(0.0, 1.0);
    let mix = |front: f32, back: f32| front * a + back * (1.0 - a);
    hex(Rgba::new(
        mix(fg.r, bg.r),
        mix(fg.g, bg.g),
        mix(fg.b, bg.b),
        1.0,
    ))
}

/// Low-alpha white hairline: ~7% white over the panel reads as a divider, not
/// a bright gray border.
fn hairline(theme: &ResolvedTheme) -> String {
    blend(Rgba::new(1.0, 1.0, 1.0, 1.0), theme.panel, 0.07)
}

/// Opaque, layered surface: a quiet panel with a hairline border. No
/// `View::backdrop_blur` — it blanks the view on the current host.
fn panel(children: Vec<View>, theme: &ResolvedTheme, radius: f32) -> View {
    View::surface_styled(
        children,
        Some(hex(theme.panel)),
        Some(hairline(theme)),
        Some(radius),
        Some(true),
    )
}

/// Keycap + label pair used by the footer hint strip.
fn keycap(key: &str, label: &str, theme: &ResolvedTheme) -> View {
    View::AlignedStack {
        axis: StackAxis::Horizontal,
        spacing: 4,
        align_items: CrossAlignment::Center,
        children: vec![
            View::surface_styled(
                [View::Caption(key.to_owned()).font_size(11)],
                Some(hex(theme.panel)),
                Some(hex(theme.border)),
                Some(4.0),
                Some(true),
            ),
            View::Caption(label.to_owned()).font_size(11),
        ],
    }
}

/// Thumbnail tile surface with **zero** inner padding. `surface_styled`
/// inherits the theme's 16px panel padding (13px at Compact density), which
/// squeezes a 36px glyph into a ~10px strip; the explicit card keeps the
/// hairline border and full-size icon treatment intact.
fn tile_surface(children: Vec<View>, theme: &ResolvedTheme) -> View {
    View::CardStyled {
        children,
        padding: Some(0),
        spacing: Some(0),
        hover_color: None,
        hover_border_color: None,
        hover_duration_ms: None,
        hover_easing: None,
        hover_elevation: None,
        hover_strength: None,
        hover_scale: None,
        background_color: Some(hex(theme.panel)),
        border_color: Some(hairline(theme)),
        radius: Some(6.0),
        corner_radii: None,
        border: Some(true),
        border_width: None,
        corner_smoothing: None,
        shadows: None,
    }
}

/// A 1px-hairline, lightly-shadowed thumbnail tile with glyph fallback.
fn thumb_frame(
    asset: Option<String>,
    kind: FileKind,
    size: u32,
    revision: u64,
    theme: &ResolvedTheme,
) -> View {
    let image = match asset {
        Some(id) => AssetImageWithFit(id, revision, size, size, ImageFit::Cover),
        None => View::Text(kind.glyph().to_string()).font_size((size * 2 / 3).max(12)),
    };
    tile_surface(
        vec![View::Opacity {
            opacity: 1.0,
            animation: None,
            child: Box::new(image),
        }],
        theme,
    )
    .soft_shadow(SoftShadowSpec::new([0.0, 2.0], 5.0, 44, 7.0, 16))
    .frame(Some(size), Some(size))
}

/// Clickable sort header. The active column is brightened and gains an arrow.
fn sort_header(
    label: &'static str,
    column: SortColumn,
    sort: SortMode,
    ctl: &FilerControllers,
) -> View {
    let active = sort.column == column;
    let direction = if active {
        if sort.ascending { " ↑" } else { " ↓" }
    } else {
        ""
    };
    let button = ButtonView::new(format!("{label}{direction}"))
        .small()
        .action_id(format!("filer.sort.{column:?}"))
        .on_press({
            let ctl = ctl.clone();
            move |_| ctl.set_sort_column(column)
        });
    let button = if active {
        button.primary()
    } else {
        button.ghost()
    };
    button.into()
}

/// Breadcrumb strip with `›` separators, all vertically centered.
fn breadcrumb_view(ui: &FilerUi, ctl: &FilerControllers, theme: &ResolvedTheme) -> View {
    let mut children: Vec<View> = Vec::new();
    for (index, crumb) in ui.crumbs.iter().enumerate() {
        if index > 0 {
            children.push(View::Caption("›".to_owned()).font_size(15));
        }
        let last = index + 1 == ui.crumbs.len();
        let path = crumb.path.clone();
        let button = ButtonView::new(crumb.label.clone())
            .small()
            .action_id(format!("filer.crumb.{index}"))
            .on_press({
                let ctl = ctl.clone();
                move |_| ctl.navigate(path.clone())
            });
        let button = if last {
            // Current-segment pill: a tinted fill and hairline from the theme accent,
            // with the ghost label left white for readable contrast.
            View::surface_styled(
                [button.ghost().into()],
                Some(blend(theme.accent, theme.panel, 0.14)),
                Some(blend(theme.accent, theme.panel, 0.38)),
                Some(theme.pill_radius),
                Some(true),
            )
        } else {
            button.ghost().into()
        };
        children.push(button);
    }
    View::AlignedStack {
        axis: StackAxis::Horizontal,
        spacing: 4,
        align_items: CrossAlignment::Center,
        children,
    }
}

/// One selectable list row. The whole row is a ghost button; selection fill is
/// a separate surface so the two visual signals never overwrite each other.
fn row_view(row: RowView, ctl: FilerControllers, theme: &ResolvedTheme) -> View {
    let RowView {
        index,
        name,
        kind,
        extension,
        size_label,
        modified_label,
        selected,
        focused,
        thumb,
        ..
    } = row.clone();
    let content = View::HStack(vec![
        thumb_frame(thumb, kind, 36, 0, theme),
        View::Stack {
            axis: StackAxis::Vertical,
            spacing: 2,
            children: vec![
                View::Text(name.clone()).font_size(15),
                View::Caption(extension).font_size(11),
            ],
        },
        View::Spacer,
        View::Caption(size_label)
            .font_size(12)
            .frame(Some(76), None),
        View::Caption(modified_label)
            .font_size(12)
            .frame(Some(120), None),
    ]);
    let button = ButtonView::new(name)
        .ghost()
        .action_id(format!("filer.row.{index}"))
        .on_press(move |_| ctl.select_index(index))
        .content(content);
    View::surface_styled(
        [button.into()],
        if selected {
            Some(hex(theme.selection))
        } else {
            None
        },
        if focused {
            Some(hex(theme.accent))
        } else {
            None
        },
        Some(8.0),
        Some(selected || focused),
    )
}

/// Right-hand Quick Look pane.
fn preview_view(ui: &FilerUi, ctl: &FilerControllers, theme: &ResolvedTheme) -> View {
    let body = match &ui.preview {
        Some(preview) => {
            let mut children = vec![
                View::Text("Preview".to_owned()).font_size(15),
                panel(
                    vec![View::Opacity {
                        opacity: 0.95,
                        animation: None,
                        child: Box::new(match preview.thumb.clone() {
                            Some(id) => AssetImageWithFit(id, 1, 232, 168, ImageFit::Contain),
                            None => View::Text(preview.kind.glyph().to_string()).font_size(56),
                        }),
                    }],
                    theme,
                    10.0,
                )
                .frame(Some(256), Some(180)),
                View::Text(preview.name.clone()).font_size(16),
                View::Caption(format!(
                    "{}  ·  {}",
                    preview.kind.as_str(),
                    preview.size_label
                )),
                View::Caption(format!("Modified {}", preview.modified_label)),
                View::Caption(preview.path.clone()).font_size(11),
            ];
            if let Some(last) = &ui.last_open {
                children.push(View::Caption(format!("Opened: {last}")).font_size(11));
            }
            children
        }
        None => vec![
            View::Text("Preview".to_owned()).font_size(15),
            panel(
                vec![View::Caption("Select a file to see its details".to_owned())],
                theme,
                10.0,
            )
            .frame(Some(256), Some(180)),
        ],
    };
    let mut children = body;
    children.push(View::Spacer);
    children.push(keycap(
        "↵",
        if ui.live {
            "Open (live)"
        } else {
            "Open (dry run)"
        },
        theme,
    ));
    let _ = ctl;
    panel(children, theme, 14.0).frame(Some(288), Some(452))
}

/// Assemble the complete filer window view.
pub fn build_view(ui: FilerUi, ctl: FilerControllers, theme: ResolvedTheme) -> View {
    let mut back = ButtonView::new("‹")
        .small()
        .ghost()
        .action_id("filer.nav.back")
        .on_press({
            let ctl = ctl.clone();
            move |_| ctl.go_back()
        });
    if !ui.can_back {
        back = back.disabled(true);
    }
    let mut forward = ButtonView::new("›")
        .small()
        .ghost()
        .action_id("filer.nav.forward")
        .on_press({
            let ctl = ctl.clone();
            move |_| ctl.go_forward()
        });
    if !ui.can_forward {
        forward = forward.disabled(true);
    }
    let hidden_label = if ui.show_hidden {
        "Hidden: on"
    } else {
        "Hidden: off"
    };
    let hidden = ButtonView::new(hidden_label)
        .small()
        .secondary()
        .action_id("filer.hidden.toggle")
        .on_press({
            let ctl = ctl.clone();
            move |_| ctl.toggle_hidden()
        });

    let toolbar = panel(
        vec![View::HStack(vec![
            back.into(),
            forward.into(),
            View::Text("Ame Filer".to_owned()).font_size(17),
            View::Caption("a native file manager built with AmeUI".to_owned()).font_size(11),
            View::Spacer,
            hidden.into(),
        ])],
        &theme,
        14.0,
    )
    .frame(None, Some(48));

    let search = View::TextField(
        TextFieldView::new(ui.query.clone(), "Search files by name…")
            .change_action_id("filer.search.changed")
            .with_debounce_ms(80)
            .on_change({
                let query = ctl.query.clone();
                move |value| query.set(value)
            }),
    )
    .frame(None, Some(32));

    let search_row = View::HStack(vec![
        search,
        View::Caption(format!("{} items", ui.result_count))
            .font_size(12)
            .frame(Some(72), None),
    ]);

    let header_row = View::AlignedStack {
        axis: StackAxis::Horizontal,
        spacing: 4,
        align_items: CrossAlignment::Center,
        children: vec![
            sort_header("Name", SortColumn::Name, ui.sort, &ctl).frame(Some(320), None),
            sort_header("Size", SortColumn::Size, ui.sort, &ctl).frame(Some(76), None),
            sort_header("Modified", SortColumn::Modified, ui.sort, &ctl).frame(Some(120), None),
            sort_header("Kind", SortColumn::Kind, ui.sort, &ctl),
            View::Spacer,
            View::Caption(format!(
                "{:?} · {}",
                ui.sort.column,
                if ui.sort.ascending { "asc" } else { "desc" }
            ))
            .font_size(11),
        ],
    };

    let list_body = if ui.rows.is_empty() {
        View::Center(vec![View::Caption(if ui.query.trim().is_empty() {
            "This folder is empty.".to_owned()
        } else {
            format!("No files match “{}”.", ui.query.trim())
        })])
        .frame(None, Some(424))
    } else {
        View::ScrollView {
            height: 424,
            follow_bottom: false,
            scroll_to: None,
            children: vec![for_each(
                ui.rows.clone(),
                |row| row.path.to_string_lossy().into_owned(),
                |row| row_view(row, ctl.clone(), &theme),
            )],
        }
    };

    let list_panel = panel(vec![list_body], &theme, 14.0);

    let footer = View::AlignedStack {
        axis: StackAxis::Horizontal,
        spacing: 12,
        align_items: CrossAlignment::Center,
        children: vec![
            View::Caption(format!(
                "{} selected  ·  {} files",
                ui.selected_count, ui.result_count
            ))
            .font_size(12),
            // Real-operation feedback: without this, copy/paste/rename/trash
            // only changed debug JSON and the user could not tell the action
            // took effect — a daily-use blocker.
            View::Caption(if ui.last_action.is_empty() {
                format!("operation: {}", ui.pending_op)
            } else {
                ui.last_action.clone()
            })
            .font_size(11),
            keycap("↑↓", "navigate", &theme),
            keycap("↵", "open", &theme),
            keycap("⌫", "back", &theme),
            keycap("⌥←→", "history", &theme),
            View::Spacer,
            View::Caption(format!(
                "sort: {:?} {}",
                ui.sort.column,
                if ui.sort.ascending { "↑" } else { "↓" }
            ))
            .font_size(11),
            View::Caption(
                if ui.live {
                    "backend: live"
                } else {
                    "backend: dry-run"
                }
                .to_owned(),
            )
            .font_size(11),
        ],
    };

    View::Padding {
        insets: ame_ui::view::EdgeInsets::all(10),
        child: Box::new(View::Stack {
            axis: StackAxis::Vertical,
            spacing: 6,
            children: vec![
                toolbar,
                breadcrumb_view(&ui, &ctl, &theme),
                search_row,
                header_row,
                View::HStack(vec![
                    View::Grow {
                        weight: 1,
                        child: Box::new(list_panel),
                    },
                    preview_view(&ui, &ctl, &theme),
                ]),
                footer,
            ],
        }),
    }
}
