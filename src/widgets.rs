//! Initial renderer for the built-in declarative widgets.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    time::Instant,
};

use cosmic_text::{
    Affinity, Attrs, Buffer, Color as TextColor, Cursor, Ellipsize, EllipsizeHeightLimit, Family,
    FontSystem, Metrics, Scroll, Shaping, SwashCache, Wrap,
};
use unicode_script::{Script, UnicodeScript};
use unicode_segmentation::UnicodeSegmentation;
use vello::{
    Scene,
    kurbo::{Affine, Rect, RoundedRect},
    peniko::{Color, Fill, ImageBrush, ImageData},
};

#[cfg(test)]
use vello::peniko::{Blob, ImageAlphaType, ImageFormat};

#[cfg(target_os = "macos")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Hiragino Sans";
#[cfg(target_os = "windows")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Yu Gothic UI";
#[cfg(target_os = "linux")]
pub const DEFAULT_UI_FONT_FAMILY: &str = "Noto Sans CJK JP";
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
pub const DEFAULT_UI_FONT_FAMILY: &str = "sans-serif";

pub const UI_FONT_FAMILY: &str = DEFAULT_UI_FONT_FAMILY;

/// Returns Cosmic-Text attributes for the system default UI font family.
pub fn ui_font_attrs() -> Attrs<'static> {
    Attrs::new().family(Family::Name(DEFAULT_UI_FONT_FAMILY))
}

pub(crate) fn ui_font_attrs_with(custom_font: Option<&str>) -> Attrs<'_> {
    if let Some(font) = custom_font {
        Attrs::new().family(Family::Name(font))
    } else {
        Attrs::new().family(Family::Name(DEFAULT_UI_FONT_FAMILY))
    }
}

use crate::{
    app::Viewport,
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    event::KeyModifiers,
    image::ImageDecoder,
    layout::{FlexStyle, LayoutSize, LayoutTree, length},
    state::{State, StateContext, ViewStateStore},
    svg::SvgRasterizer,
    theme::Theme,
    view::{
        BadgeTone, ButtonSize, ButtonTone, StackAxis, TextRole, TextSpan, TextSpanStyle,
        TextWeight, ViewId, ViewKind, ViewNode, ViewTree,
    },
};

fn finite_scroll_offset(offset: f32, max_offset: f32) -> f32 {
    if offset.is_finite() {
        offset.clamp(0.0, max_offset.max(0.0))
    } else {
        0.0
    }
}

fn elastic_overscroll(displacement: f32, viewport_extent: f32) -> f32 {
    if !displacement.is_finite() || !viewport_extent.is_finite() || viewport_extent <= 0.0 {
        return 0.0;
    }
    let limit = (viewport_extent * 0.28).clamp(24.0, 120.0);
    limit * (displacement / limit).tanh()
}

fn text_measurement_entry_bytes(key: &(String, u32, u32)) -> usize {
    key.0
        .len()
        .saturating_add(std::mem::size_of::<(f32, f32)>())
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct TextImageKey {
    text: String,
    font_size: u32,
    width: u32,
    height: u32,
    color: [u8; 4],
    wrap: u8,
    scroll_line: usize,
    scroll_vertical: u32,
    scroll_horizontal: u32,
}

fn markdown_plain_text(spans: &[TextSpan]) -> String {
    spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<String>()
}

fn script_bucket(script: Script, japanese_context: bool) -> Option<crate::font::FontScript> {
    use crate::font::FontScript;
    Some(match script {
        Script::Latin => FontScript::Latin,
        Script::Hiragana | Script::Katakana => FontScript::Japanese,
        Script::Han => {
            if japanese_context {
                FontScript::Japanese
            } else {
                FontScript::Chinese
            }
        }
        Script::Hangul => FontScript::Korean,
        Script::Arabic => FontScript::Arabic,
        Script::Hebrew => FontScript::Hebrew,
        Script::Cyrillic => FontScript::Cyrillic,
        Script::Greek => FontScript::Greek,
        Script::Devanagari => FontScript::Devanagari,
        Script::Thai => FontScript::Thai,
        Script::Common | Script::Inherited | Script::Unknown => return None,
        _ => return None,
    })
}

pub(super) fn font_profile_spans(
    spans: &[TextSpan],
    profile: &crate::font::FontProfile,
) -> Vec<TextSpan> {
    // Han is shared by Japanese and Chinese; kana in the same text run is a
    // deterministic signal that the run should use its Japanese Han face.
    let japanese_context = spans
        .iter()
        .flat_map(|span| span.text.chars())
        .any(|ch| matches!(ch.script(), Script::Hiragana | Script::Katakana));
    let mut output = Vec::new();
    for span in spans {
        let mut previous_key: Option<(Option<String>, u16)> = None;
        let mut run = String::new();
        let mut last_script = None;
        let flush =
            |run: &mut String, key: &Option<(Option<String>, u16)>, output: &mut Vec<TextSpan>| {
                if run.is_empty() {
                    return;
                }
                let Some((family, scale)) = key.as_ref() else {
                    return;
                };
                let mut styled = span.clone();
                styled.text = std::mem::take(run);
                styled.font_family.clone_from(family);
                styled.font_scale_per_mille = (*scale != 1000).then_some(*scale);
                output.push(styled);
            };
        for ch in span.text.chars() {
            let bucket = script_bucket(ch.script(), japanese_context).or(last_script);
            if let Some(strong) = script_bucket(ch.script(), japanese_context) {
                last_script = Some(strong);
            }
            let face = bucket.and_then(|script| profile.scripts.get(&script));
            let key = if span.font_family.is_some() {
                (
                    span.font_family.clone(),
                    span.font_scale_per_mille.unwrap_or(1000),
                )
            } else if let Some(face) = face {
                (Some(face.family.clone()), face.height_per_mille)
            } else {
                (None, span.font_scale_per_mille.unwrap_or(1000))
            };
            if previous_key.as_ref() != Some(&key) {
                flush(&mut run, &previous_key, &mut output);
                previous_key = Some(key);
            }
            run.push(ch);
        }
        flush(&mut run, &previous_key, &mut output);
    }
    output
}

fn markdown_cache_signature(spans: &[TextSpan]) -> String {
    // Keep the text-only fast path limited to runs whose shaping metrics are
    // entirely the platform default; explicit family/spacing must key caches.
    if spans.iter().all(|span| {
        span.style == TextSpanStyle::Plain
            && span.role.is_none()
            && span.target.is_none()
            && span.letter_spacing.is_none()
            && span.font_family.is_none()
    }) {
        markdown_plain_text(spans)
    } else {
        format!(
            "markdown:{}",
            serde_json::to_string(spans).unwrap_or_else(|_| markdown_plain_text(spans))
        )
    }
}

#[derive(Clone, Default, PartialEq)]
struct TextEditorState {
    observed_value: String,
    cursor: usize,
    anchor: usize,
    cursor_affinity: Affinity,
    anchor_affinity: Affinity,
    preedit: String,
    preedit_cursor: Option<(usize, usize)>,
    horizontal_scroll: f32,
    vertical_scroll: f32,
    preferred_x: Option<f32>,
    undo: Vec<TextEditSnapshot>,
    redo: Vec<TextEditSnapshot>,
    last_insert: Option<Instant>,
    last_insert_cursor: Option<usize>,
    password_revealed: bool,
    block_selection: Option<Vec<std::ops::Range<usize>>>,
    block_selection_anchor: Option<(f64, f64)>,
}

#[derive(Clone, PartialEq)]
struct TextEditSnapshot {
    value: String,
    cursor: usize,
    anchor: usize,
    cursor_affinity: Affinity,
    anchor_affinity: Affinity,
}

const TEXT_EDIT_HISTORY_LIMIT: usize = 100;
const TEXT_EDIT_HISTORY_BYTE_LIMIT: usize = 1024 * 1024;
const TEXT_EDIT_GROUP_INTERVAL: std::time::Duration = std::time::Duration::from_millis(750);

impl TextEditorState {
    fn synchronize_controlled_value(&mut self, value: &str) {
        if self.observed_value == value {
            return;
        }

        // A controlled value changed outside this editor (for example, when a
        // document is selected or a form is reset). Old undo entries and IME
        // composition belong to the previous value and must not leak across.
        self.observed_value = value.to_owned();
        self.cursor = value.len();
        self.anchor = self.cursor;
        self.cursor_affinity = Affinity::Before;
        self.anchor_affinity = Affinity::Before;
        self.preedit.clear();
        self.preedit_cursor = None;
        self.horizontal_scroll = 0.0;
        self.vertical_scroll = 0.0;
        self.preferred_x = None;
        self.undo.clear();
        self.redo.clear();
        self.last_insert = None;
        self.last_insert_cursor = None;
        self.password_revealed = false;
        self.block_selection = None;
        self.block_selection_anchor = None;
    }
}

fn push_text_history(history: &mut Vec<TextEditSnapshot>, snapshot: TextEditSnapshot) {
    if snapshot.value.len() > TEXT_EDIT_HISTORY_BYTE_LIMIT {
        return;
    }
    history.push(snapshot);
    while history.len() > TEXT_EDIT_HISTORY_LIMIT
        || history.iter().map(|entry| entry.value.len()).sum::<usize>()
            > TEXT_EDIT_HISTORY_BYTE_LIMIT
    {
        history.remove(0);
    }
}

#[derive(Clone)]
pub(crate) struct TextFieldBounds {
    id: ViewId,
    identity: crate::view::NodePath,
    value: String,
    multiline: bool,
    editable: bool,
    password: bool,
    allow_reveal: bool,
    font_size: f32,
    editor: State<TextEditorState>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: Vec<ClipBounds>,
    paint_transform: vello::kurbo::Affine,
}

#[derive(Clone)]
struct ScrollBounds {
    identity: crate::view::NodePath,
    motion: State<ScrollMotion>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    max_offset: f32,
    horizontal: bool,
    clips: Vec<ClipBounds>,
}

#[derive(Clone, Copy)]
struct ScrollAxisLock {
    horizontal: bool,
    last_event: Instant,
}

#[derive(Clone, Copy, Default, PartialEq)]
struct ScrollMotion {
    offset: f32,
    velocity: f32,
    /// Elastic visual displacement beyond the logical scroll range.
    overscroll: f32,
    spring_velocity: f32,
    overscroll_held: bool,
    last_max_offset: f32,
    last_command: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct AssetRenderKey {
    asset: AssetKey,
    width: u32,
    height: u32,
    fit: crate::view::ImageFit,
}

type AssetDecodeJob = Box<dyn FnOnce() + Send + 'static>;

struct AssetDecodePool {
    sender: Sender<AssetDecodeJob>,
}

impl AssetDecodePool {
    fn new(worker_count: usize) -> Self {
        let (sender, receiver) = mpsc::channel::<AssetDecodeJob>();
        let receiver = Arc::new(Mutex::new(receiver));
        for _ in 0..worker_count.max(1) {
            let receiver = Arc::clone(&receiver);
            std::thread::spawn(move || {
                loop {
                    let job = match receiver.lock() {
                        Ok(receiver) => receiver.recv(),
                        Err(_) => return,
                    };
                    match job {
                        Ok(job) => job(),
                        Err(_) => return,
                    }
                }
            });
        }
        Self { sender }
    }

    fn submit(&self, job: AssetDecodeJob) -> Result<(), ()> {
        self.sender.send(job).map_err(|_| ())
    }
}

struct NodeSceneCacheEntry {
    node: ViewNode,
    parent_origin: (u32, u32),
    layout_location: (u32, u32),
    size: (u32, u32),
    theme: Theme,
    scale_bits: u32,
    scene: Scene,
}

struct SplitPaneTween {
    target: f32,
    from: f32,
    started: Instant,
    duration: std::time::Duration,
    animation: crate::view::AnimationSpec,
    /// REQ-356 velocity-carrying spring state. Present when the easing is
    /// `Easing::SpringPhysics`; the driver owns continuous `x`/`v` and is
    /// integrated per frame instead of a time-normalized curve.
    spring: Option<crate::motion::spring::SpringDriver>,
    spring_clock: Instant,
    spring_settled: bool,
}

type OpacityTween = SplitPaneTween;

impl SplitPaneTween {
    fn new_scalar(
        target: f32,
        from: f32,
        started: Instant,
        duration: std::time::Duration,
        animation: crate::view::AnimationSpec,
    ) -> Self {
        let spring = spring_driver_from_spec(&animation, from, target);
        Self {
            target,
            from,
            started,
            duration,
            animation,
            spring_clock: started,
            spring_settled: spring.is_none(),
            spring,
        }
    }

    /// Advances the driver if present; returns the position. Non-spring
    /// tweens fall back to the time-normalized easing curve.
    fn sample(&mut self, now: Instant) -> f32 {
        // Delay: hold the starting value until the delay elapses, matching
        // the time-based path.
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        let raw_elapsed = now.saturating_duration_since(self.started);
        if raw_elapsed < delay {
            return self.from;
        }
        if let Some(driver) = self.spring.as_mut() {
            let dt = now.saturating_duration_since(self.spring_clock);
            self.spring_clock = now;
            // SpringDriver integrates exactly for large dt too, so no substepping needed.
            driver.advance(dt);
            if driver.config.is_settled(driver.state, self.target) {
                self.spring_settled = true;
            }
            if self.spring_settled {
                return self.target;
            }
            return driver.state.position;
        }
        let progress = (raw_elapsed.saturating_sub(delay).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = self
            .animation
            .sample_keyframes(progress)
            .unwrap_or_else(|| crate::view::apply_easing(self.animation.easing, progress));
        self.from + (self.target - self.from) * eased
    }

    /// Read-only position for sampler seams. Same math as `sample(now)` but
    /// never mutates and never advances the driver.
    fn position_at(&self, now: Instant) -> f32 {
        if let Some(driver) = &self.spring {
            if self.spring_settled {
                return self.target;
            }
            return driver.state.position;
        }
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        let elapsed = now
            .saturating_duration_since(self.started)
            .saturating_sub(delay);
        let progress = (elapsed.as_secs_f32() / self.duration.as_secs_f32()).clamp(0.0, 1.0);
        let eased = self
            .animation
            .sample_keyframes(progress)
            .unwrap_or_else(|| crate::view::apply_easing(self.animation.easing, progress));
        self.from + (self.target - self.from) * eased
    }

    /// Velocity of the spring driver; zero for time-based tweens.
    fn spring_velocity(&self) -> f32 {
        self.spring
            .as_ref()
            .map_or(0.0, |driver| driver.state.velocity)
    }

    /// Read-only position suitable for inspector/progress reporting. Uses the
    /// last integrated spring position; time-based tweens compute it from
    /// elapsed time instead of mutating sampler state.
    fn inspect_position(&self, now: Instant) -> f32 {
        self.position_at(now)
    }

    /// Force-settle deadline: springs never animate longer than `duration_ms`.
    fn is_finished(&self, now: Instant) -> bool {
        // Springs settle when all axes reach rest; time-based easings finish
        // when their deadline passes. `spring_settled` is only meaningful for
        // spring tweens — non-spring tweens always need the deadline check.
        if self.spring.is_some() && self.spring_settled {
            return true;
        }
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        now.saturating_duration_since(self.started)
            .saturating_sub(delay)
            >= self.duration
    }
}

/// Builds a spring driver for `easing == SpringPhysics`, else None.
fn spring_driver_from_spec(
    animation: &crate::view::AnimationSpec,
    from: f32,
    target: f32,
) -> Option<crate::motion::spring::SpringDriver> {
    let crate::view::Easing::SpringPhysics {
        stiffness,
        damping,
        mass_milli,
    } = animation.easing
    else {
        return None;
    };
    let config = crate::motion::spring::Spring {
        stiffness: stiffness.max(1) as f32,
        damping: damping as f32,
        mass: (mass_milli as f32 / 1000.0).max(1e-3),
        rest_position: 0.01,
        rest_speed: 0.01,
    };
    Some(crate::motion::spring::SpringDriver::new(
        config, from, target,
    ))
}

/// Wall-clock cost of the last frame's pipeline stages.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameStages {
    pub nodes_ms: f64,
    pub layout_ms: f64,
    pub paint_ms: f64,
}

/// Animated width/height targets for `Frame` views; `None` keeps that axis
/// content-sized.
struct FrameTween {
    target: [Option<f32>; 2],
    from: [Option<f32>; 2],
    started: Instant,
    duration: std::time::Duration,
    animation: crate::view::AnimationSpec,
    /// REQ-356 spring physics per axis; both axes carry their own driver.
    spring: Option<[Option<crate::motion::spring::SpringDriver>; 2]>,
    spring_clock: Instant,
    spring_settled: [bool; 2],
}

impl FrameTween {
    fn new_frame(
        target: [Option<f32>; 2],
        from: [Option<f32>; 2],
        started: Instant,
        duration: std::time::Duration,
        animation: crate::view::AnimationSpec,
    ) -> Self {
        let spring = match animation.easing {
            crate::view::Easing::SpringPhysics {
                stiffness,
                damping,
                mass_milli,
            } => Some(std::array::from_fn(|axis| {
                match (from[axis], target[axis]) {
                    (Some(from), Some(target)) => Some(crate::motion::spring::SpringDriver::new(
                        crate::motion::spring::Spring {
                            stiffness: stiffness.max(1) as f32,
                            damping: damping as f32,
                            mass: (mass_milli as f32 / 1000.0).max(1e-3),
                            rest_position: 0.01,
                            rest_speed: 0.01,
                        },
                        from,
                        target,
                    )),
                    _ => None,
                }
            })),
            _ => None,
        };
        Self {
            target,
            from,
            started,
            duration,
            spring_settled: spring
                .as_ref()
                .map(|drivers| [drivers[0].is_none(), drivers[1].is_none()])
                .unwrap_or([true, true]),
            spring_clock: started,
            spring,
            animation,
        }
    }

    fn spring_velocity_at(&self, axis: usize) -> f32 {
        self.spring.as_ref().map_or(0.0, |drivers| {
            drivers[axis]
                .as_ref()
                .map_or(0.0, |driver| driver.state.velocity)
        })
    }

    fn is_finished(&self, now: Instant) -> bool {
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        if now
            .saturating_duration_since(self.started)
            .saturating_sub(delay)
            >= self.duration
        {
            return true;
        }
        self.spring.as_ref().is_some_and(|drivers| {
            drivers
                .iter()
                .zip(self.spring_settled)
                .all(|(driver, settled)| settled || driver.is_none())
        })
    }

    fn sample(&mut self, now: Instant) -> [Option<f32>; 2] {
        let delay = std::time::Duration::from_millis(u64::from(self.animation.delay_ms));
        let raw_elapsed = now.saturating_duration_since(self.started);
        if raw_elapsed < delay {
            return self.from;
        }
        if let Some(drivers) = self.spring.as_mut() {
            let dt = now.saturating_duration_since(self.spring_clock);
            self.spring_clock = now;
            for (axis, driver) in drivers.iter_mut().enumerate() {
                if let Some(driver) = driver.as_mut() {
                    driver.advance(dt);
                    if driver
                        .config
                        .is_settled(driver.state, self.target[axis].unwrap_or(0.0))
                    {
                        self.spring_settled[axis] = true;
                    }
                }
            }
            return std::array::from_fn(|axis| match (self.from[axis], self.target[axis]) {
                (Some(_), Some(target)) => Some(if self.spring_settled[axis] {
                    target
                } else {
                    drivers[axis]
                        .as_ref()
                        .map_or(target, |driver| driver.state.position)
                }),
                (_, target) => target,
            });
        }
        let progress = (raw_elapsed.saturating_sub(delay).as_secs_f32()
            / self.duration.as_secs_f32())
        .clamp(0.0, 1.0);
        let eased = self
            .animation
            .sample_keyframes(progress)
            .unwrap_or_else(|| crate::view::apply_easing(self.animation.easing, progress));
        std::array::from_fn(|index| match (self.from[index], self.target[index]) {
            (Some(from), Some(target)) => Some(from + (target - from) * eased),
            (_, target) => target,
        })
    }
}

#[path = "widgets/backdrop_blur.rs"]
pub(crate) mod backdrop_blur;
#[path = "widgets/bounds.rs"]
pub(crate) mod bounds;
/// Find the innermost named cursor under `(x, y)` and return its name.
/// Union-find style: innermost match wins (pushed later → skipped first by
/// reverse iteration).
pub(crate) fn named_cursor_at(cursor_bounds: &[CursorBounds], x: f32, y: f32) -> Option<String> {
    cursor_bounds
        .iter()
        .rev()
        .find(|bounds| {
            x >= bounds.x
                && x < bounds.x + bounds.width
                && y >= bounds.y
                && y < bounds.y + bounds.height
        })
        .map(|bounds| bounds.name.clone())
}

pub(crate) use bounds::*;
#[path = "widgets/accessibility.rs"]
pub(super) mod accessibility;

#[path = "widgets/hover.rs"]
pub(crate) mod hover;
#[path = "widgets/interaction_helpers.rs"]
pub(crate) mod interaction_helpers;
pub(crate) use interaction_helpers::*;
#[path = "widgets/virtual_and_assets.rs"]
pub(crate) mod virtual_and_assets;
pub(crate) use virtual_and_assets::*;
#[path = "widgets/text_helpers.rs"]
pub(super) mod text_helpers;
use text_helpers::*;
#[path = "widgets/control_interactions.rs"]
pub(crate) mod control_interactions;
#[path = "widgets/drag_drop.rs"]
pub(crate) mod drag_drop;
#[path = "widgets/draw_pipeline.rs"]
pub(crate) mod draw_pipeline;
#[path = "widgets/focus.rs"]
pub(crate) mod focus;
#[path = "widgets/hit_index.rs"]
pub(crate) mod hit_index;
pub(crate) use hit_index::*;
#[path = "widgets/hit_test.rs"]
pub(super) mod hit_test;
use hit_test::*;
#[path = "widgets/cache.rs"]
pub(crate) mod cache;
#[path = "widgets/init.rs"]
pub(crate) mod init;
#[path = "widgets/target_queries.rs"]
pub(crate) mod target_queries;
pub(crate) use init::*;
#[path = "widgets/timeline_interaction.rs"]
pub(crate) mod timeline_interaction;
pub(crate) use cache::*;
#[path = "widgets/animation_sampling.rs"]
pub(crate) mod animation_sampling;
#[path = "widgets/inspector_helpers.rs"]
pub(crate) mod inspector_helpers;
#[path = "widgets/layout_motion.rs"]
pub(crate) mod layout_motion;
#[path = "widgets/presence.rs"]
pub(crate) mod presence;
#[path = "widgets/toast_overlay.rs"]
pub(crate) mod toast_overlay;
pub(crate) use inspector_helpers::*;
#[path = "widgets/bidi.rs"]
mod bidi;
#[path = "widgets/inspector_overlay.rs"]
pub(crate) mod inspector_overlay;
#[path = "widgets/menu.rs"]
mod menu;
#[path = "widgets/render.rs"]
mod render;
#[path = "widgets/text_edit.rs"]
mod text_edit;

/// Shapes text with cosmic-text and paints the first built-in widgets with Vello.
pub struct WidgetRenderer {
    theme: Theme,
    font_family: Option<String>,
    font_profile: Option<crate::font::FontProfile>,
    max_content_width: Option<f32>,
    font_system: FontSystem,
    swash_cache: SwashCache,
    parley_font_cx: parley::FontContext,
    parley_layout_cx: parley::LayoutContext<[u8; 4]>,
    button_bounds: Vec<ButtonBounds>,
    card_bounds: Vec<CardBounds>,
    button_hit_index: ButtonHitIndex,
    text_field_hit_index: RectHitIndex,
    scroll_hit_index: RectHitIndex,
    overlay_hit_index: RectHitIndex,
    split_pane_hit_index: RectHitIndex,
    split_pane_identity_index: IdentityIndex,
    scroll_identity_index: IdentityIndex,
    drag_source_hit_index: RectHitIndex,
    drag_source_identity_index: IdentityIndex,
    drop_target_hit_index: RectHitIndex,
    drop_target_identity_index: IdentityIndex,
    text_field_identity_index: IdentityIndex,
    inspector_hit_index: RectHitIndex,
    canvas_hit_index: RectHitIndex,
    canvas_by_id: HashMap<String, usize>,
    slider_hit_index: RectHitIndex,
    slider_identity_index: IdentityIndex,
    date_picker_hit_index: RectHitIndex,
    stepper_hit_index: RectHitIndex,
    pagination_hit_index: RectHitIndex,
    pagination_identity_index: IdentityIndex,
    color_picker_hit_index: RectHitIndex,
    color_picker_identity_index: IdentityIndex,
    select_hit_index: RectHitIndex,
    select_identity_index: IdentityIndex,
    selection_hit_index: RectHitIndex,
    hovered_button_identities: HashSet<crate::view::NodePath>,
    hovered_card: Option<crate::view::NodePath>,
    hover_action_bounds: Vec<HoverActionBounds>,
    pub(crate) cursor_bounds: Vec<CursorBounds>,
    active_hover_actions: HashMap<crate::view::NodePath, ActiveHoverAction>,
    pending_hover_actions: Vec<(ViewId, String)>,
    card_hover_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    hovered_rating_values: HashMap<crate::view::NodePath, u8>,
    rating_drag_group: Option<crate::view::NodePath>,
    rating_drag_value: Option<u8>,
    hover_machine: crate::hover_machine::HoverMachine,
    /// Shift-held slider scrub uses 0.1x sensitivity (REQ-400).
    slider_fine_scrub: bool,
    selection_machine: crate::selection_machine::SelectionMachine,
    overlay_dismiss_bounds: Vec<OverlayDismissBounds>,
    gesture_surface_bounds: Vec<GestureSurfaceBounds>,
    backdrop_blur_bounds: Vec<BackdropBlurBounds>,
    backdrop_blur_images: std::collections::HashMap<ViewId, vello::peniko::ImageData>,
    backdrop_skip_pass: bool,
    pending_overlay_dismiss: Option<crate::view::NodePath>,
    // Keep one focus checkpoint per visible modal so nested dialogs return
    // focus to their parent, then eventually to the control behind the stack.
    modal_focus_returns: Vec<(crate::view::NodePath, Option<ModalFocusTarget>)>,
    painted_modal_paths: Vec<crate::view::NodePath>,
    slider_bounds: Vec<SliderBounds>,
    color_picker_bounds: Vec<ColorPickerBounds>,
    accordion_expanded: HashMap<crate::view::NodePath, bool>,
    stepper_bounds: Vec<StepperBounds>,
    timeline_bounds: Vec<TimelineBounds>,
    active_timeline: Option<(crate::view::NodePath, TimelineDragMode)>,
    /// Last primary press on a timeline `(at, x, y, identity)` for
    /// double-click marker add/delete detection (500ms / 4px window).
    last_timeline_press: Option<(Instant, f64, f64, crate::view::NodePath)>,
    date_picker_bounds: Vec<DatePickerBounds>,
    accordion_bounds: Vec<AccordionBounds>,
    pagination_bounds: Vec<PaginationBounds>,
    select_bounds: Vec<SelectBounds>,
    context_menu_bounds: Vec<ContextMenuBounds>,
    palette_bounds: Vec<CommandPaletteBounds>,
    font_picker_bounds: Vec<FontPickerBounds>,
    gradient_picker_bounds: Vec<GradientPickerBounds>,
    /// The active gradient drag: the stop index being moved.
    active_gradient_drag: Option<(crate::view::NodePath, usize)>,
    curve_editor_bounds: Vec<CurveEditorBounds>,
    /// The easing preset buttons painted at the bottom of each curve editor
    /// slot. Hit-tested by `menu::click_curve_preset`.
    curve_preset_bounds: Vec<CurvePresetBounds>,
    /// The active curve point drag: the point index being moved.
    active_curve_drag: Option<(crate::view::NodePath, usize)>,
    /// Cached font family names; invalidated when fonts are loaded.
    font_picker_cache: Option<Vec<String>>,
    /// Query typed into an open searchable select menu, plus the
    /// highlighted row within its filtered list. `select_search_preedit`
    /// holds the current IME composition inline (REQ-393).
    select_search_query: String,
    select_search_preedit: String,
    select_menu_cursor: usize,
    /// The palette whose query row owns keyboard input.
    active_palette: Option<crate::view::NodePath>,
    palette_preedit: String,
    /// Measured variable-height virtual-list row heights keyed by
    /// `(list identity, global row index)`; unmeasured rows use the estimate.
    virtual_row_heights: HashMap<(crate::view::NodePath, usize), f32>,
    virtual_item_widths: HashMap<(crate::view::NodePath, usize), f32>,
    canvas_bounds: Vec<(String, crate::app::CanvasBounds)>,
    /// Recorded host scenes per canvas slot, keyed by canvas ID, replayed
    /// while the slot is clean and its geometry is unchanged.
    canvas_scene_cache: HashMap<String, (crate::app::CanvasBounds, vello::Scene)>,
    canvas_scenes_reused: usize,
    selection_bounds: Vec<SelectionBounds>,
    table_cell_bounds: Vec<TableCellBounds>,
    table_virtual_list_paths: HashSet<crate::view::NodePath>,
    table_cell_paths: HashSet<crate::view::NodePath>,
    table_column_resize_bounds: Vec<TableColumnResizeBounds>,
    split_pane_bounds: Vec<SplitPaneBounds>,
    active_split_pane: Option<crate::view::NodePath>,
    split_pane_drag_origin: Option<(crate::view::NodePath, f32)>,
    /// Recent ratio samples for the in-flight SplitPane divider drag, used to
    /// estimate flick velocity at release time (REQ-356 phase 3).
    split_pane_flick_samples: Vec<(std::time::Instant, f32)>,
    /// Flick velocity (ratio per second) of the most recent SplitPane drag
    /// release; consumed once by the next spring-physics SplitPane tween.
    split_pane_flick_velocity: Option<f32>,
    active_table_column_drag: Option<(ViewId, u32, f64, f32)>,
    split_pane_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    opacity_tweens: HashMap<crate::view::NodePath, OpacityTween>,
    scale_tweens: HashMap<crate::view::NodePath, SplitPaneTween>,
    frame_tweens: HashMap<crate::view::NodePath, FrameTween>,
    layout_motion_tweens: HashMap<crate::view::NodePath, layout_motion::LayoutMotionTween>,
    /// Layout tweens for nodes that left the current tree mid-animation,
    /// retained with a grace horizon so a windowed virtual list can re-insert
    /// the same stable row and keep its velocity instead of restarting from
    /// rest (REQ-358 residual, depends on REQ-356 spring motion).
    vanished_motion_tweens: HashMap<
        crate::view::NodePath,
        (
            [f32; 4],
            layout_motion::LayoutMotionTween,
            std::time::Instant,
        ),
    >,
    previous_layout_bounds: HashMap<crate::view::NodePath, [f32; 4]>,
    layout_motion_enabled: bool,
    drag_source_bounds: Vec<DragSourceBounds>,
    drop_target_bounds: Vec<DropTargetBounds>,
    drag_machine: crate::drag_machine::DragMachine,
    external_file_drag: Option<ExternalFileDrag>,
    keyboard_drag: Option<KeyboardDrag>,
    open_select: Option<crate::view::NodePath>,
    open_context_menu: Option<OpenContextMenu>,
    select_menu_scroll: usize,
    text_field_bounds: Vec<TextFieldBounds>,
    focus_order: Vec<FocusTarget>,
    scroll_bounds: Vec<ScrollBounds>,
    pending_virtual_navigation: Option<(i32, KeyModifiers, crate::platform::DesktopPlatform)>,
    active_clips: Vec<ClipBounds>,
    inspector_enabled: bool,
    accessibility_enabled: bool,
    inspector_nodes: Vec<InspectorNodeBounds>,
    inspector_pointer: Option<(f32, f32)>,
    /// Presentation transform currently applied to painted output. Recording
    /// paths multiply node corners with this to capture visual bounds.
    paint_transform: Affine,
    /// Wall-clock cost of the last full frame's stages, for benchmarks.
    last_frame_stages: FrameStages,
    /// Last known logical pointer position for pointer-reactive effects such
    /// as pointer lighting; `None` whenever the pointer leaves the window.
    pointer_position: Option<(f64, f64)>,
    inspector_hovered: Option<crate::view::NodePath>,
    inspector_selected: Option<crate::view::NodePath>,
    inspector_scroll: usize,
    inspector_panel: Option<InspectorPanelBounds>,
    inspector_visible_rows: Vec<crate::view::NodePath>,
    active_scroll_paths: Vec<crate::view::NodePath>,
    scale_factor: f32,
    viewport_insets: crate::view::EdgeInsets,
    followup_redraw_requested: bool,
    text_wrap_width: f32,
    text_measurements: HashMap<(String, u32, u32), (f32, f32)>,
    text_measurement_order: VecDeque<(String, u32, u32)>,
    text_measurement_cache_bytes: usize,
    text_buffers: HashMap<(String, u32), Buffer>,
    text_buffer_recency: HashMap<(String, u32), u64>,
    text_buffer_clock: u64,
    text_images: HashMap<TextImageKey, ImageData>,
    text_image_cache_bytes: usize,
    text_image_recency: HashMap<TextImageKey, u64>,
    text_image_clock: u64,
    focused_text_field: Option<crate::view::NodePath>,
    caret_visible: bool,
    focused_button: Option<crate::view::NodePath>,
    focused_slider: Option<crate::view::NodePath>,
    focused_timeline: Option<crate::view::NodePath>,
    focused_split_pane: Option<crate::view::NodePath>,
    focused_drag_source: Option<crate::view::NodePath>,
    /// Identity of the focused Pagination row (←/→ steps the page), if any.
    focused_pagination: Option<crate::view::NodePath>,
    press: crate::press_machine::PressState,
    active_slider: Option<crate::view::NodePath>,
    slider_drag_origin: Option<(crate::view::NodePath, f32)>,
    active_color_picker: Option<(crate::view::NodePath, ColorPickerRegion)>,
    layout_nodes: HashMap<ViewId, taffy::NodeId>,
    retained_layout_nodes: HashMap<crate::view::NodePath, (taffy::NodeId, u64)>,
    /// Bumped once per full create walk so stale retained nodes can be
    /// pruned without a second per-node HashSet insert.
    layout_walk_generation: u64,
    virtual_ranges: HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    last_virtual_ranges: HashMap<crate::view::NodePath, std::ops::Range<usize>>,
    requested_virtual_ranges: HashMap<String, std::ops::Range<usize>>,
    virtual_content_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_leading_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    virtual_trailing_nodes: HashMap<crate::view::NodePath, taffy::NodeId>,
    layout_tree: LayoutTree,
    layout_tree_valid: bool,
    layout_shell: Option<taffy::NodeId>,
    layout_root: Option<taffy::NodeId>,
    cached_scene: Scene,
    scene_cache_valid: bool,
    last_painted_tree: Option<ViewTree>,
    last_painted_viewport: Option<Viewport>,
    /// Exit/presence retention state (REQ-357 phase 1); None when not enabled.
    presence_enabled: bool,
    presence_records: Vec<crate::widgets::presence::PresenceRecord>,
    /// REQ-357 phase 2: re-entered nodes fading back in, keyed by NodePath.
    reentry_records: HashMap<crate::view::NodePath, crate::widgets::presence::ReentryRecord>,
    /// Built-in overlay toasts proposed via `AmeEvent::ToastProposed` and
    /// delivered to the window pump; drawn by `WidgetRenderer::draw_toast_overlay`.
    global_toasts: Vec<crate::widgets::toast_overlay::ToastVisual>,
    /// In-memory inbox of notifications this window painted (newest last).
    notification_history:
        std::collections::VecDeque<crate::widgets::toast_overlay::NotificationInboxEntry>,
    notification_next_id: u64,
    notification_center_open: bool,
    notification_toggle_bounds: Option<[f32; 4]>,
    notification_clear_all_bounds: Option<[f32; 4]>,
    notification_dismiss_bounds: Vec<[f32; 4]>,
    notification_dismiss_ids: Vec<u64>,
    notification_retry_bounds: Vec<([f32; 4], String)>,
    notification_cancel_bounds: Vec<([f32; 4], String)>,
    notification_chip_bounds: Vec<([f32; 4], u8)>,
    notification_panel_focus: Option<usize>,
    notification_panel_focusables: Vec<crate::widgets::toast_overlay::NotificationFocusItem>,
    notification_tone_filter: u8,
    notification_ack_all_bounds: Option<[f32; 4]>,
    last_painted_scale_bits: Option<u32>,
    last_painted_theme: Option<Theme>,
    svg_rasterizer: SvgRasterizer,
    image_decoder: ImageDecoder,
    active_animated_images: bool,
    requested_assets: HashSet<AssetKey>,
    pending_asset_requests: Vec<AssetKey>,
    asset_decode_sender: Sender<(AssetRenderKey, Result<ImageData, String>)>,
    asset_decode_receiver: Receiver<(AssetRenderKey, Result<ImageData, String>)>,
    asset_decode_pool: AssetDecodePool,
    asset_images: HashMap<AssetRenderKey, ImageData>,
    asset_image_order: VecDeque<AssetRenderKey>,
    asset_image_bytes: usize,
    asset_decode_in_flight: HashSet<AssetRenderKey>,
    asset_decode_failures: HashSet<AssetRenderKey>,
    cacheable_scene_paths: HashSet<crate::view::NodePath>,
    active_asset_keys: Arc<HashSet<AssetKey>>,
    node_scene_cache: HashMap<crate::view::NodePath, NodeSceneCacheEntry>,
    node_scene_recency: HashMap<crate::view::NodePath, u64>,
    node_scene_clock: u64,
    #[cfg(test)]
    retained_scene_hits: usize,
    asset_only_invalidation: bool,
    preserve_interaction_metadata: bool,
    /// Recursion depth guard against pathological trees; incremented in paint_node
    paint_depth: u32,
    last_scroll_event: Option<Instant>,
    scroll_axis_lock: Option<ScrollAxisLock>,

    last_drag_autoscroll_tick: Option<Instant>,
    last_animation_tick: Option<Instant>,
    // An injected clock keeps animations and delayed tooltip display
    // deterministic in headless scenarios; native rendering uses wall time.
    animation_time_override: Option<Instant>,
    reduced_motion: bool,
    high_contrast: bool,
    full_bleed: bool,
    scroll_physics: crate::platform::ScrollPhysics,
    selection_anchors: HashMap<String, String>,
}

/// Observable state of one opaque app-owned image asset in the widget renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetRenderStatus {
    Requested,
    Loading,
    Ready,
    Failed,
}

#[cfg(test)]
#[path = "widgets/tests.rs"]
mod tests;

/// Whether the tree contains at least one `BackdropBlur` panel anywhere
/// (cheap iterative walk; panels are skipped whole in the capture pass).
pub(crate) fn tree_contains_backdrop_blur(tree: &crate::view::ViewTree) -> bool {
    fn walk(node: &crate::view::ViewNode) -> bool {
        matches!(&node.kind, crate::view::ViewKind::BackdropBlur { .. })
            || node.children.iter().any(walk)
    }
    walk(&tree.root)
}

/// Renders `scene` (physical pixels, pre-scaled by the caller) into an
/// offscreen Rgba8 target and returns the pixels straight out.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_scene_offscreen(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    engine: &mut crate::core::engine::Engine,
    scene: &vello::Scene,
    width: u32,
    height: u32,
    background: vello::peniko::Color,
) -> Result<image::RgbaImage, String> {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-ui backdrop blur capture"),
        size: vello::wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING | vello::wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    engine
        .render_to_texture(device, queue, scene, &view, width, height, background)
        .map_err(|error| format!("capture render failed: {error}"))?;
    Ok(image::RgbaImage::from_raw(
        width,
        height,
        read_snapshot_texture_to_vec(device, queue, &texture, width, height)?,
    )
    .ok_or_else(|| "readback pixel shape mismatch".to_owned())?)
}

/// Copies a texture into a CPU-accessible buffer and returns tightly packed RGBA bytes.
fn read_snapshot_texture_to_vec(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    texture: &vello::wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    use vello::wgpu::{self};
    let row_bytes = width * 4;
    let padded =
        row_bytes.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ame-ui backdrop blur readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("ame-ui backdrop blur copy"),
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
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (sender, receiver) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = sender.send(result);
    });
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|error| format!("capture poll failed: {error}"))?;
    receiver
        .recv()
        .map_err(|error| format!("capture message failed: {error}"))?
        .map_err(|error| format!("capture map failed: {error}"))?;
    let data = slice
        .get_mapped_range()
        .map_err(|error| format!("capture map failed: {error}"))?;
    let mut out = Vec::with_capacity(row_bytes as usize * height as usize);
    for row in 0..height as usize {
        let start = row * padded as usize;
        let src = &data[start..start + row_bytes as usize];
        out.extend_from_slice(src);
    }
    drop(data);
    buffer.unmap();
    Ok(out)
}
