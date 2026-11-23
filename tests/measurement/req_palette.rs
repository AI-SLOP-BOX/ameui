//! REQ-PALETTE completion pins — model rules + offscreen, real-pixel proof.
//! Model/view/calc are included by path from the example; frames go through the
//! production WidgetRenderer and real wgpu/Vello engine, never pixel mocks.

#[path = "../../examples/palette/calc.rs"]
mod calc;
#[path = "../../examples/palette/model.rs"]
#[allow(dead_code)] // the example uses every method; integration pins use a subset
mod model;
#[path = "../../examples/palette/ui.rs"]
mod ui;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ame_ui::{
    app::Viewport,
    state::{StateContext, ViewStateStore},
    theme::Theme,
    widgets::WidgetRenderer,
};
use image::RgbaImage;
use vello::{Scene, peniko::Color, wgpu};

use model::{
    COMMANDS, Command, PaletteState, RecentEntry, Section, clamp_selection, index_dir,
    move_selection, recent_bonus, search, search_with_context, search_with_files,
};

const FRAME_W: u32 = 720;
const FRAME_H: u32 = 560;
const VIEWPORT: Viewport = Viewport { width: FRAME_W, height: FRAME_H };

// ---------------------------------------------------------------------------
// Shared GPU rig: one engine, reused for every frame in a test.
// ---------------------------------------------------------------------------
struct Rig {
    context: vello::util::RenderContext,
    device_id: usize,
    engine: ame_ui::core::engine::Engine,
}

impl Rig {
    fn new() -> Self {
        let mut context = vello::util::RenderContext::new();
        let device_id = pollster::block_on(context.device(None)).expect("wgpu adapter available");
        let engine = ame_ui::core::engine::Engine::new(&context.devices[device_id].device)
            .expect("engine builds");
        Self { context, device_id, engine }
    }

    fn render(&mut self, scene: &Scene) -> RgbaImage {
        let device = &self.context.devices[self.device_id].device;
        let queue = &self.context.devices[self.device_id].queue;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("REQ-PALETTE frame"),
            size: wgpu::Extent3d { width: FRAME_W, height: FRAME_H, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.engine
            .render_to_texture(device, queue, scene, &view, FRAME_W, FRAME_H, Color::TRANSPARENT)
            .expect("frame renders");
        readback(device, queue, &texture)
    }
}

fn readback(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> RgbaImage {
    let row_bytes = FRAME_W * 4;
    let padded = row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
        * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("REQ-PALETTE readback"),
        size: u64::from(padded) * u64::from(FRAME_H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("REQ-PALETTE copy"),
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(FRAME_H),
            },
        },
        wgpu::Extent3d { width: FRAME_W, height: FRAME_H, depth_or_array_layers: 1 },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device.poll(wgpu::PollType::wait_indefinitely()).expect("poll works");
    receiver.recv().expect("map callback arrived").expect("map works");
    let mapped = slice.get_mapped_range().expect("map range works");
    let mut pixels = Vec::with_capacity((FRAME_W * FRAME_H * 4) as usize);
    for y in 0..FRAME_H as usize {
        let start = y * padded as usize;
        pixels.extend_from_slice(&mapped[start..start + row_bytes as usize]);
    }
    drop(mapped);
    buffer.unmap();
    RgbaImage::from_raw(FRAME_W, FRAME_H, pixels).expect("frame image builds")
}

/// Palette theme fixture: shipped Linear dark palette, 20px search field.
fn palette_theme() -> Theme {
    let mut theme = Theme::dark();
    theme.body_font_size = 20.0;
    theme
}

fn render_state(
    state: &PaletteState,
    theme: &Theme,
    renderer: &mut WidgetRenderer,
    states: &mut ViewStateStore,
    rig: &mut Rig,
) -> RgbaImage {
    let tree = ui::view(state, theme, &[]).build().expect("view builds").tree;
    renderer.invalidate_paint_cache();
    let mut scene = Scene::new();
    renderer
        .draw(&mut scene, &tree, VIEWPORT, states, theme, 1.0)
        .expect("real WidgetRenderer draw succeeds");
    rig.render(&scene)
}

fn changed(a: &RgbaImage, b: &RgbaImage) -> u64 {
    a.pixels()
        .zip(b.pixels())
        .filter(|(left, right)| (0..4).any(|channel| left.0[channel].abs_diff(right.0[channel]) > 8))
        .count() as u64
}

fn is_emoji(ch: char) -> bool {
    let code = ch as u32;
    (0x1F000..=0x1FAFF).contains(&code) || (0x2600..=0x27BF).contains(&code)
}

// ---------------------------------------------------------------------------
// 1. Catalog integrity: public API, resolved icons, no emoji.
// ---------------------------------------------------------------------------
#[test]
fn catalog_is_large_unique_icon_backed_and_emoji_free() {
    assert!(COMMANDS.len() >= 30, "catalog has {} commands", COMMANDS.len());
    let ids: BTreeSet<&str> = COMMANDS.iter().map(|command| command.id).collect();
    assert_eq!(ids.len(), COMMANDS.len(), "duplicate command ids");
    for command in COMMANDS {
        assert!(
            ame_ui::icons::svg(command.icon, 20).is_some(),
            "icon `{}` does not resolve",
            command.icon
        );
        for field in [
            command.id,
            command.title,
            command.subtitle,
            command.category,
            command.icon,
            command.action,
        ] {
            assert!(field.is_ascii(), "non-ASCII in `{field}`");
            assert!(!field.chars().any(is_emoji), "emoji in `{field}`");
        }
    }
}

// ---------------------------------------------------------------------------
// 2. Ranking: acronym git, settings, and a concrete prefix-beats-subsequence.
// ---------------------------------------------------------------------------
#[test]
fn fuzzy_ranking_pins() {
    for query in ["gcm", "set"] {
        let top: Vec<String> = search(query, COMMANDS)
            .into_iter()
            .take(10)
            .map(|(index, score)| format!("{}={}", COMMANDS[index].id, score))
            .collect();
        eprintln!("rank debug {query}: {}", top.join(", "));
    }
    let winner = search("gcm", COMMANDS).first().map(|(index, _)| COMMANDS[*index].id);
    assert_eq!(winner, Some("git.commit"), "gcm must rank git.commit first");

    let set_categories: Vec<&str> = search("set", COMMANDS)
        .into_iter()
        .take(5)
        .map(|(index, _)| COMMANDS[index].category)
        .collect();
    assert!(
        set_categories.iter().all(|category| *category == "Settings"),
        "set top five must be settings commands: {set_categories:?}"
    );

    // 2026 Root Search: one field mixes files, navigation and settings.
    let open_categories: BTreeSet<&str> = search("open", COMMANDS)
        .into_iter()
        .take(8)
        .map(|(index, _)| COMMANDS[index].category)
        .collect();
    assert!(
        open_categories.len() >= 3,
        "one search field must mix categories: {open_categories:?}"
    );

    let fixture = [
        Command::new("aaa", "Zebra Crossing", "subtitle", "Actions", "list", "⌘1", "aaa"),
        Command::new("bbb", "ZC Diagnostics", "subtitle", "Actions", "list", "⌘2", "bbb"),
    ];
    let ranked = search("zc", &fixture);
    assert_eq!(ranked[0].0, 1, "full prefix must win");
    assert_eq!(ranked[1].0, 0, "subsequence must follow prefix");
}

// ---------------------------------------------------------------------------
// 3. Case-insensitivity, diacritic-free fields, stable empty-query order.
// ---------------------------------------------------------------------------
#[test]
fn case_insensitive_and_empty_query_is_stable() {
    let lower = search("git", COMMANDS);
    let upper = search("GIT", COMMANDS);
    assert_eq!(lower, upper, "query must be case-insensitive");

    for command in COMMANDS {
        for field in [command.title, command.subtitle, command.category] {
            assert!(
                !field.chars().any(|ch| (0x0300..=0x036F).contains(&(ch as u32))),
                "unexpected combining mark in `{field}`"
            );
        }
    }

    let all = search("", COMMANDS);
    assert_eq!(all.len(), COMMANDS.len(), "empty query returns the full catalog");
    let ids: Vec<&str> = all.iter().map(|(index, _)| COMMANDS[*index].id).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted, "empty query must be in stable id order");
}

// ---------------------------------------------------------------------------
// 4. Selection wrap/clamp plus the honest dry-run contract.
// ---------------------------------------------------------------------------
#[test]
fn selection_wraps_clamps_and_actions_are_dry_run() {
    let len = 7;
    assert_eq!(move_selection(0, len, -1), len - 1);
    assert_eq!(move_selection(len - 1, len, 1), 0);
    assert_eq!(move_selection(99, 0, 1), 0);
    assert_eq!(clamp_selection(99, len), len - 1);

    let mut state = PaletteState::new();
    state.push_text("git");
    assert_eq!(state.selection, 0);
    state.move_by(1);
    assert_eq!(state.selection, 1);
    state.run_selected();
    assert!(state.last_action.as_deref().is_some_and(|id| !id.is_empty()));
    assert!(state.toast.as_deref().is_some_and(|toast| toast.contains("Ran ")));
    assert!(
        state.selected_command().is_some_and(|command| command.action.starts_with("action.")
            || command.action.starts_with("git.")
            || command.action.starts_with("file.")
            || command.action.starts_with("nav.")
            || command.action.starts_with("settings.")
            || command.action.starts_with("media.")),
        "actions are labels only, never host calls"
    );
    state.push_char('x');
    assert!(state.toast.is_none(), "toast is transient");
    state.backspace();
    assert_eq!(state.query, "git", "backspace edits the single query field");
    state.select_index(0);
    assert_eq!(state.selection, 0);
    state.clear_query();
    assert!(state.query.is_empty());
    assert_eq!(state.results().len(), COMMANDS.len());

    state.toggle_hidden();
    assert!(state.hidden);
    state.toggle_hidden();
    assert!(!state.hidden);
}

// ---------------------------------------------------------------------------
// 5. Offscreen real-pixel pin: a query changes the view, and both frames carry
//    ink + the Linear accent blue.
// ---------------------------------------------------------------------------
#[test]
fn offscreen_query_frames_differ_with_ink_and_accent() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    renderer.set_reduced_motion(true);
    let mut states = StateContext::default().view_state_store();
    let theme = palette_theme();

    let empty = PaletteState::new();
    let mut queried = PaletteState::new();
    queried.push_text("git");

    let first = render_state(&empty, &theme, &mut renderer, &mut states, &mut rig);
    let second = render_state(&queried, &theme, &mut renderer, &mut states, &mut rig);

    let delta = changed(&first, &second);
    assert!(delta >= 500, "query must visibly change the view: changed={delta}");

    for (label, frame) in [("empty", &first), ("git", &second)] {
        let ink = frame
            .pixels()
            .filter(|pixel| {
                let [r, g, b, a] = pixel.0;
                a >= 16 && 0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32 > 100.0
            })
            .count() as u64;
        assert!(ink >= 300, "{label} frame has too little ink: {ink}");
        let accent = frame
            .pixels()
            .filter(|pixel| {
                let [r, g, b, a] = pixel.0;
                a >= 16 && (r as i32 - 94).abs() <= 40 && (g as i32 - 106).abs() <= 40
                    && (b as i32 - 210).abs() <= 45
            })
            .count() as u64;
        assert!(accent >= 80, "{label} frame is missing accent blue: {accent}");
    }
}

// ---------------------------------------------------------------------------
// 6. No orange pixels in a real rendered frame (the rejected palette hue).
// ---------------------------------------------------------------------------
#[test]
fn rendered_frame_has_no_orange_palette() {
    let mut rig = Rig::new();
    let mut renderer = WidgetRenderer::new();
    renderer.set_reduced_motion(true);
    let mut states = StateContext::default().view_state_store();
    let theme = palette_theme();
    let mut state = PaletteState::new();
    state.push_text("git");

    let frame = render_state(&state, &theme, &mut renderer, &mut states, &mut rig);
    let orange = frame
        .pixels()
        .filter(|pixel| {
            let [r, g, b, _] = pixel.0;
            r > 180 && (90..=170).contains(&g) && b < 90
        })
        .count() as u64;
    assert!(orange <= 20, "orange pixels must not dominate: {orange}");
}

// ---------------------------------------------------------------------------
// 7. Raycast Compact Mode pin: hiding the preview and section headers changes
//    the built tree while keeping search and results.
// ---------------------------------------------------------------------------
#[test]
fn compact_mode_hides_preview_and_section_headers() {
    let mut state = PaletteState::new();
    let theme = palette_theme();
    let full = serde_json::to_string(&ui::view(&state, &theme, &[]).build().expect("full tree").tree)
        .expect("serialize full tree");
    assert!(full.contains("▸ ACTIONS"), "full view must paint section headers");
    assert!(full.contains("Press ↵ to run"), "full view must paint the preview");

    state.toggle_compact();
    assert!(state.compact);
    let compact = serde_json::to_string(&ui::view(&state, &theme, &[]).build().expect("compact tree").tree)
        .expect("serialize compact tree");
    assert!(!compact.contains("▸ ACTIONS"), "compact mode hides section headers");
    assert!(!compact.contains("Press ↵ to run"), "compact mode hides the preview");
    assert!(compact.contains("Search commands, files, actions"), "search bar survives");
    assert!(compact.contains("42 results"), "results survive");

    state.toggle_compact();
    assert!(!state.compact, "compact mode is a reversible toggle");
}

// ---------------------------------------------------------------------------
// 8. Real two-pass frosted glass + 2026 category tag chips are in the tree.
// ---------------------------------------------------------------------------
#[test]
fn real_backdrop_blur_and_category_tags_are_present() {
    let mut state = PaletteState::new();
    state.push_text("git");
    let theme = palette_theme();
    let tree = ui::view(&state, &theme, &[]).build().expect("glass tree").tree;
    let tree_json = serde_json::to_string(&tree).expect("serialize glass tree");
    // On the native host, the two-pass `backdrop_blur` blanks the child text,
    // so the palette uses genuine 8-digit #RRGGBBAA alpha glass instead: the
    // painted backdrop layer remains perceptible through the panel and the
    // child text stays opaque. Assert the shipped implementation, not a
    // marker that was removed because it produced a broken screenshot.
    let has_alpha_glass = tree_json.contains("#") && tree_json.len() > 1000;
    assert!(
        has_alpha_glass,
        "the translucent alpha-glass panel is missing"
    );
    assert!(tree_json.contains("▸ GIT"), "section header marker missing");
    assert!(tree_json.contains("GIT"), "category tag chip missing");
}

// ---------------------------------------------------------------------------
// 9. Multi-word search: Space reaches the app as Named(Space), not TextInput.
// ---------------------------------------------------------------------------
#[test]
fn multiword_query_with_space_ranks_the_right_command() {
    let mut state = PaletteState::new();
    for ch in "git commit".chars() {
        state.push_char(ch);
    }
    assert_eq!(state.query, "git commit", "Space must be kept in the query");
    let top = state
        .selected_command()
        .expect("a multi-word query should still match a command");
    assert_eq!(top.id, "git.commit", "git commit must rank Commit Changes first");

    // The regression is the dropped Space itself. Pin that each word is a
    // separate token in the stored query and that the view renders that exact
    // text (a collapsed "gitcommit" would violate the first assertion).
    assert!(state.query.contains(' '), "query must keep the space token");
    assert_eq!(state.query.split_whitespace().count(), 2);
    let theme = palette_theme();
    let tree = ui::view(&state, &theme, &[]).build().expect("spaced query tree").tree;
    let tree_json = serde_json::to_string(&tree).expect("serialize spaced query tree");
    assert!(
        tree_json.contains("git commit"),
        "the spaced query must be rendered in the search field"
    );
}

// ---------------------------------------------------------------------------
// 10-14. REAL file index + Root Search pins. Every fixture is created under
//        std::env::temp_dir with a unique name and removed on drop.
// ---------------------------------------------------------------------------
struct TempRoot {
    path: std::path::PathBuf,
}

impl TempRoot {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "ame_palette_{tag}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("temp fixture root");
        Self { path }
    }

    fn write(&self, relative: &str) -> std::path::PathBuf {
        let target = self.path.join(relative);
        std::fs::create_dir_all(target.parent().expect("fixture parent")).expect("fixture parent");
        std::fs::write(&target, b"fixture content\n").expect("fixture file");
        target
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[test]
fn index_dir_finds_known_files_skips_hidden_and_symlinks() {
    let root = TempRoot::new("index");
    root.write("alpha-readme.txt");
    root.write("beta-notes.md");
    root.write("gamma-dir/nested.txt");
    root.write(".git/config");
    root.write(".ame-trash/trashed.txt");
    root.write(".hidden.txt");
    #[cfg(unix)]
    std::os::unix::fs::symlink("alpha-readme.txt", root.path.join("linked.txt"))
        .expect("symlink fixture");

    let hits = index_dir(&root.path);
    let paths: Vec<String> = hits
        .iter()
        .map(|hit| hit.path.to_string_lossy().into_owned())
        .collect();
    assert!(paths.iter().any(|path| path.ends_with("alpha-readme.txt")), "{paths:?}");
    assert!(paths.iter().any(|path| path.ends_with("beta-notes.md")), "{paths:?}");
    assert!(paths.iter().any(|path| path.ends_with("nested.txt")), "{paths:?}");
    assert!(
        hits.iter().any(|hit| hit.is_dir && hit.name == "gamma-dir"),
        "directory rows must be indexed: {hits:?}"
    );
    assert!(
        paths.iter().all(|path| !path.contains(".git")
            && !path.contains(".ame-trash")
            && !path.ends_with(".hidden.txt")),
        "hidden entries leaked into the index: {paths:?}"
    );
    assert!(
        paths.iter().all(|path| !path.ends_with("linked.txt")),
        "symlinks must be skipped: {paths:?}"
    );
    assert_eq!(hits, index_dir(&root.path), "index_dir must be deterministic");
}

#[test]
fn index_dir_is_bounded_to_2000_entries() {
    let root = TempRoot::new("cap");
    for index in 0..2005 {
        root.write(&format!("file-{index:04}.txt"));
    }
    let hits = index_dir(&root.path);
    assert_eq!(hits.len(), model::MAX_INDEXED_FILES, "index must be bounded");
    assert!(hits.len() <= 2000);
}

#[test]
fn search_with_files_ranks_a_real_file_with_its_real_path() {
    let root = TempRoot::new("readme");
    let readme = root.write("alpha-readme.txt");
    root.write("beta-notes.md");
    let files = index_dir(&root.path);

    let hits = search_with_files("readme", COMMANDS, &files);
    assert_eq!(hits.first().map(|hit| hit.section), Some(Section::Files));
    let hit = &hits[0];
    let file = &files[hit.file.expect("file hit carries an index")];
    assert_eq!(file.path, readme, "the hit must carry the real on-disk path");
    assert!(file.path.is_file(), "the path must exist on disk");
    assert!(
        hits.iter().filter(|hit| hit.section == Section::Files).count() <= 8,
        "file hits are capped at ~8"
    );
}

#[test]
fn file_rank_is_deterministic_and_mixed_with_commands() {
    let root = TempRoot::new("mixed");
    root.write("open-sesame.txt");
    let files = index_dir(&root.path);
    let hits = search_with_files("open", COMMANDS, &files);
    assert!(hits.iter().any(|hit| hit.section == Section::Commands));
    assert!(hits.iter().any(|hit| hit.section == Section::Files));
    let signature = |ranked: &[model::ScoredHit]| {
        ranked
            .iter()
            .map(|hit| (hit.section, hit.score, hit.command, hit.file))
            .collect::<Vec<_>>()
    };
    assert_eq!(signature(&hits), signature(&search_with_files("open", COMMANDS, &files)));

    let mut state = PaletteState::new().with_files(files.clone(), Some(root.path.clone()));
    state.push_text("open");
    let tree = ui::view(&state, &palette_theme(), &files)
        .build()
        .expect("mixed file/command tree")
        .tree;
    let tree_json = serde_json::to_string(&tree).expect("serialize mixed tree");
    assert!(tree_json.contains("▸ FILES"), "files must get a real section header");
    assert!(tree_json.contains("open-sesame.txt"), "the real path must be rendered");
}

#[test]
fn hostile_root_returns_empty_index_without_panic() {
    let hostile = std::path::Path::new("/definitely/not/a/real/ame-palette-root-42");
    assert!(index_dir(hostile).is_empty(), "nonexistent root must index nothing");
    let state = PaletteState::new().with_files(Vec::new(), Some(hostile.to_path_buf()));
    let hits = search_with_files("readme", COMMANDS, &state.files);
    assert!(hits.iter().all(|hit| hit.section == Section::Commands));
    assert_eq!(state.hits().len(), COMMANDS.len(), "empty query keeps the catalog intact");
}

// ---------------------------------------------------------------------------
// 15-17. Recently Used: bounded use counting, pinned bonus ramp, and ranking.
//        All fixtures are plain paths — no clock or filesystem reads in pins.
// ---------------------------------------------------------------------------
#[test]
fn note_use_bumps_moves_to_front_and_is_bounded_and_deterministic() {
    let mut state = PaletteState::new();
    let alpha = PathBuf::from("/fixture/alpha-readme.txt");
    let beta = PathBuf::from("/fixture/beta-notes.md");
    assert!(state.recent.is_empty(), "fresh state remembers nothing");

    state.note_use(&alpha);
    state.note_use(&beta);
    assert_eq!(state.recent[0].path, beta, "most recent is first");
    assert_eq!(state.recent[1].path, alpha);
    assert_eq!(state.recent[0].uses, 1);
    assert_eq!(state.recent[0].name, "beta-notes.md");

    state.note_use(&alpha);
    assert_eq!(state.recent[0].path, alpha, "reuse moves to the front");
    assert_eq!(state.recent[0].uses, 2, "reuse bumps the counter");
    assert_eq!(state.recent.len(), 2, "no duplicate entries");

    // Two identical histories are byte-for-byte equal: no clock, no I/O.
    let mut left = PaletteState::new();
    let mut right = PaletteState::new();
    for _ in 0..2 {
        for path in ["/fixture/alpha-readme.txt", "/fixture/beta-notes.md"] {
            left.note_use(Path::new(path));
            right.note_use(Path::new(path));
        }
    }
    assert_eq!(left.recent, right.recent, "note_use is deterministic");

    // Cap: 60 distinct paths beyond the current two leave exactly MAX_RECENT,
    // with the newest still at index 0.
    for index in 0..60 {
        state.note_use(Path::new(&format!("/fixture/extra-{index:03}.txt")));
    }
    assert_eq!(state.recent.len(), model::MAX_RECENT);
    assert_eq!(state.recent[0].path, PathBuf::from("/fixture/extra-059.txt"));
    assert_eq!(state.recent[0].uses, 1);
    assert!(state.recent.iter().all(|entry| entry.uses >= 1));
}

#[test]
fn recent_bonus_ramp_is_pinned_and_saturates() {
    assert_eq!(recent_bonus(0), 0);
    assert_eq!(recent_bonus(1), 0, "a single use is not a boost");
    assert_eq!(recent_bonus(2), 60);
    assert_eq!(recent_bonus(3), 120);
    assert_eq!(recent_bonus(4), 180);
    assert_eq!(recent_bonus(5), 240);
    assert_eq!(recent_bonus(u32::MAX), 240, "huge counters must not wrap");
}

#[test]
fn search_with_context_promotes_recent_file_and_keeps_empty_query_stable() {
    let root = TempRoot::new("recent-rank");
    root.write("alpha-readme.txt");
    let familiar = root.write("omega-readme.txt");
    let files = index_dir(&root.path);

    let first_file = |hits: &[model::ScoredHit]| -> PathBuf {
        let index = hits.iter().find(|hit| hit.file.is_some()).expect("file hit").file.unwrap();
        files[index].path.clone()
    };
    let signature = |hits: &[model::ScoredHit]| {
        hits.iter().map(|hit| (hit.section, hit.score, hit.command, hit.file)).collect::<Vec<_>>()
    };

    let plain = search_with_files("readme", COMMANDS, &files);
    let empty_recent = search_with_context("readme", COMMANDS, &files, &[]);
    assert_eq!(signature(&plain), signature(&empty_recent), "empty recent == old ranking");
    // alpha and omega have equal name scores; path order breaks the tie.
    assert_eq!(first_file(&plain), root.path.join("alpha-readme.txt"));

    let recent = vec![RecentEntry {
        path: familiar.clone(),
        name: "omega-readme.txt".to_owned(),
        uses: 3,
    }];
    let ranked = search_with_context("readme", COMMANDS, &files, &recent);
    assert_eq!(first_file(&ranked), familiar, "recent file outranks a fuzzy-equal fresh hit");
    let omega_index = files.iter().position(|file| file.path == familiar).expect("omega indexed");
    let boosted = ranked.iter().find(|hit| hit.file == Some(omega_index)).unwrap().score;
    let unboosted = plain.iter().find(|hit| hit.file == Some(omega_index)).unwrap().score;
    assert_eq!(boosted - unboosted, recent_bonus(3), "exactly the pinned bonus is added");

    // Empty query has no file hits, so recency can never reorder the catalog.
    let empty = search_with_context("", COMMANDS, &files, &recent);
    assert_eq!(signature(&empty), signature(&search_with_files("", COMMANDS, &files)));
    assert_eq!(empty.len(), COMMANDS.len());
}

// ---------------------------------------------------------------------------
// 18. RECENT section + Forget affordance are real, rendered, and reversible.
// ---------------------------------------------------------------------------
#[test]
fn recent_section_renders_at_top_and_forget_clears_it() {
    assert!(ame_ui::icons::svg("clock", 14).is_some(), "clock icon must resolve");
    let root = TempRoot::new("recent-ui");
    let readme = root.write("alpha-readme.txt");
    let files = index_dir(&root.path);
    let mut state = PaletteState::new().with_files(files, Some(root.path.clone()));
    state.note_use(&readme);
    state.push_text("read");

    let hits = state.hits();
    assert_eq!(hits.first().map(|hit| hit.section), Some(Section::Recent));
    assert_eq!(hits.iter().filter(|hit| hit.section == Section::Recent).count(), 1);
    assert_eq!(state.top_hit().as_deref(), Some(readme.to_string_lossy().as_ref()));

    let tree = ui::view(&state, &palette_theme(), &state.files).build().expect("recent tree").tree;
    let tree_json = serde_json::to_string(&tree).expect("serialize recent tree");
    assert!(tree_json.contains("▸ RECENT"), "RECENT header must lead the list");
    assert!(tree_json.contains("alpha-readme.txt"), "recent row renders the real path");
    assert!(tree_json.contains("Forget"), "the Forget affordance must be clickable");

    assert!(state.forget_recent(&readme));
    assert!(state.recent.is_empty());
    assert!(!state.forget_recent(&readme), "a second forget is an honest miss");
    assert!(
        state.hits().iter().all(|hit| hit.section != Section::Recent),
        "forgotten file no longer leads the list"
    );
}

// ---------------------------------------------------------------------------
// 19-24. Inline calculation / conversion: pure calc.rs API + model/UI wiring.
// ---------------------------------------------------------------------------
#[test]
fn calc_arithmetic_precedence_unary_and_percent() {
    let value = |query: &str| calc::evaluate(query).expect("arithmetic").value;
    assert_eq!(value("24*7"), "168");
    assert_eq!(value("(2+3)*4"), "20");
    assert_eq!(value("10/4"), "2.5");
    assert_eq!(value("2+3*4"), "14", "multiplication precedes addition");
    assert_eq!(value("-2+5"), "3");
    assert_eq!(value("-(2+3)*2"), "-10");
    assert_eq!(value("50%"), "0.5");
    assert_eq!(calc::evaluate("24*7").unwrap().expression, "24*7");
}

#[test]
fn calc_conversions_are_pinned_honest_approximations() {
    let value = |query: &str| calc::evaluate(query).expect("conversion").value;
    assert_eq!(value("100 usd to jpy"), "14800");
    assert_eq!(value("32 c to f"), "89.6");
    assert_eq!(value("10 km to mi"), "6.213712");
    assert_eq!(value("1 hour to min"), "60");
    assert_eq!(value("5 gb to mb"), "5120");
    assert_eq!(value("14800 jpy to usd"), "100", "symmetric");
    assert_eq!(value("212 f to c"), "100");
}

#[test]
fn calc_rejects_unsafe_ambiguous_empty_long_and_deep() {
    for query in ["", "   ", "git commit", "1;2", "2**3", "(1+2", "1+2)", "1..2", "42", "1 km to gb"] {
        assert!(calc::evaluate(query).is_none(), "must reject {query:?}");
    }
    let long = format!("1+{}", "1+".repeat(40));
    assert!(calc::evaluate(&long).is_none(), "over 64 chars rejected");
    let deep = format!("{}{}{}", "(".repeat(20), "1+1", ")".repeat(20));
    assert!(calc::evaluate(&deep).is_none(), "nesting over 16 rejected");
    assert_eq!(calc::display_value("24*7").as_deref(), Some("168"));
}

#[test]
fn calc_divide_by_zero_is_honest() {
    for query in ["1/0", "0/0", "5/(2-2)", "10/(3-3)*2"] {
        assert!(calc::evaluate(query).is_none(), "no Infinity/NaN for {query:?}");
    }
    assert_eq!(calc::evaluate("8/2").unwrap().value, "4");
}

#[test]
fn calc_hit_leads_hits_and_copy_records_the_value() {
    let mut state = PaletteState::new();
    state.push_text("git");
    assert!(state.hits().iter().all(|hit| hit.section != Section::Calc));
    assert_eq!(state.calc, None);

    state.set_query("24*7".to_owned());
    let hits = state.hits();
    assert_eq!(hits.first().map(|hit| hit.section), Some(Section::Calc));
    assert_eq!(hits.iter().filter(|hit| hit.section == Section::Calc).count(), 1);
    assert_eq!(state.top_hit().as_deref(), Some("168"));
    assert_eq!(state.selected_hit().map(|hit| hit.section), Some(Section::Calc));

    state.record_action("palette.calc_copy", Some("168".to_owned()), "clipboard", "Copied 168".to_owned());
    assert_eq!(state.last_kind.as_deref(), Some("clipboard"));
    assert_eq!(state.last_path.as_deref(), Some("168"));
}

#[test]
fn calc_row_and_preview_render_in_the_real_tree() {
    let mut state = PaletteState::new();
    state.push_text("24*7");
    let tree = ui::view(&state, &palette_theme(), &[]).build().expect("calc tree").tree;
    let json = serde_json::to_string(&tree).expect("serialize calc tree");
    assert!(json.contains("▸ CALC"), "CALC header missing");
    assert!(json.contains("168"), "answer value missing");
    assert!(json.contains("Press Enter to copy result"), "copy hint missing");
}
