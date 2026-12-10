use super::*;

/// Action slots understood by a declarative timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineInteraction {
    Scrub,
    Navigate,
    MarkerAdd,
    MarkerMove,
    MarkerRangeChange,
    MarkerDelete,
    LoopChange,
    SelectionChange,
}

/// Named action IDs for the gestures a timeline exposes.
pub type TimelineActions = std::collections::BTreeMap<TimelineInteraction, String>;

/// A named marker drawn on a timeline ruler and track area.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineMarker {
    /// Marker position in axis units (seconds, or beats with
    /// [`TimelineView::beats_domain`]) from the timeline start.
    pub time: f64,
    /// Presentation label shown next to the marker flag.
    pub label: String,
    /// Optional end position for ranged markers (#112).
    pub end: Option<f64>,
    /// Optional hex color override (e.g. `"#38BDF8"`) (#112).
    pub color: Option<String>,
}

impl TimelineMarker {
    pub fn new(time: f64, label: impl Into<String>) -> Self {
        Self {
            time,
            label: label.into(),
            end: None,
            color: None,
        }
    }

    /// Creates a ranged marker spanning `time..=end` (#112).
    pub fn range(time: f64, end: f64, label: impl Into<String>) -> Self {
        Self {
            time,
            label: label.into(),
            end: Some(end.max(time)),
            color: None,
        }
    }

    pub fn with_end(mut self, end: f64) -> Self {
        self.end = Some(end.max(self.time));
        self
    }

    pub fn with_color(mut self, color: impl Into<String>) -> Self {
        self.color = Some(color.into());
        self
    }
}

/// Time axis presentation mode for a timeline: standard real time in seconds (M:SS),
/// musical beats/bars driven by BPM, or pure beats domain where all quantities
/// (playhead, duration, zoom \[px/beat\], offset \[beats\], markers, loop/selection)
/// are in musical beat space independent of tempo changes.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum TimelineTimeAxis {
    /// Standard seconds-based time axis.
    #[default]
    Seconds,
    /// Musical beats and bars axis driven by BPM and time signature (e.g. 4/4)
    /// where positions and durations are converted to/from seconds.
    Beats {
        bpm: f64,
        #[serde(default = "default_time_signature_numerator")]
        numerator: u32,
        #[serde(default = "default_time_signature_denominator")]
        denominator: u32,
    },
    /// Pure musical beats domain: playhead, duration, zoom (px/beat), offset (beats),
    /// markers (beat), and loop/selection regions (beats) operate directly in
    /// musical beat units without tempo-to-seconds conversion.
    BeatsDomain {
        #[serde(default = "default_time_signature_numerator")]
        numerator: u32,
        #[serde(default = "default_time_signature_denominator")]
        denominator: u32,
    },
}

fn default_time_signature_numerator() -> u32 {
    4
}

fn default_time_signature_denominator() -> u32 {
    4
}

/// Node-scoped timeline navigation state: zoom in logical pixels per axis
/// unit (seconds, or beats in `BeatsDomain`) and the pan offset in the same
/// unit. Lives in the view-state store so it survives rebuilds without
/// touching app bindings.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TimelineNavigation {
    pub zoom: f32,
    pub offset: f64,
}

/// Wire representation of a timeline marker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineMarkerSpec {
    pub time: f64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// Time-signature change point in musical beat space (`REQ-679`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TimeSignatureChange {
    pub beat: f64,
    pub numerator: u32,
    pub denominator: u32,
}

/// The default ruler strip height in logical pixels.
pub const DEFAULT_TIMELINE_RULER_HEIGHT: u32 = 24;
/// The default zoom in logical pixels per axis unit (seconds, or beats in
/// `BeatsDomain`).
pub const DEFAULT_TIMELINE_ZOOM: f32 = 60.0;

/// A time axis with ruler ticks, a scrubbable playhead, pan/zoom, markers,
/// a loop region, and a selection range. The playhead is controlled: it is a
/// Float state (or an `on_scrub` callback) and dragging the ruler updates it.
/// Pan and zoom are node-scoped and survive rebuilds.
pub struct TimelineView {
    pub(crate) playhead: f64,
    pub(crate) duration: f64,
    pub(crate) height: u32,
    pub(crate) ruler_height: u32,
    pub(crate) header_indent: u32,
    pub(crate) axis: TimelineTimeAxis,
    pub(crate) time_signature_changes: Vec<TimeSignatureChange>,
    pub(crate) zoom: Option<f32>,
    pub(crate) offset: Option<f64>,
    pub(crate) markers: Vec<TimelineMarker>,
    pub(crate) loop_region: Option<(f64, f64)>,
    pub(crate) loop_gesture_band: bool,
    pub(crate) selection: Option<(f64, f64)>,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) interaction_actions: TimelineActions,
    pub(crate) on_scrub: Option<Box<dyn FnMut(f64)>>,
    pub(crate) on_zoom: Option<Box<dyn FnMut(f32)>>,
    pub(crate) on_pan: Option<Box<dyn FnMut(f64)>>,
    pub(crate) on_navigation: Option<Box<dyn FnMut(f32, f64)>>,
    pub(crate) on_marker_move: Option<Box<dyn FnMut(usize, f64)>>,
    #[allow(clippy::type_complexity)]
    pub(crate) on_marker_range_change: Option<Box<dyn FnMut(usize, f64, f64)>>,
    pub(crate) on_marker_add: Option<Box<dyn FnMut(f64)>>,
    pub(crate) on_marker_delete: Option<Box<dyn FnMut(usize)>>,
    pub(crate) on_loop_region_change: Option<Box<dyn FnMut(f64, f64)>>,
    pub(crate) on_selection_change: Option<Box<dyn FnMut(f64, f64)>>,
}

impl TimelineView {
    /// Creates a timeline `height` logical pixels tall showing `duration`
    /// axis units (seconds by default, beats with [`Self::beats_domain`])
    /// with a `playhead` position.
    pub fn new(playhead: f64, duration: f64, height: u32) -> Self {
        Self {
            playhead,
            duration,
            height,
            ruler_height: DEFAULT_TIMELINE_RULER_HEIGHT,
            header_indent: 0,
            axis: TimelineTimeAxis::Seconds,
            time_signature_changes: Vec::new(),
            zoom: None,
            offset: None,
            markers: Vec::new(),
            loop_region: None,
            loop_gesture_band: false,
            selection: None,
            disabled: false,
            action_id: None,
            interaction_actions: TimelineActions::new(),
            on_scrub: None,
            on_zoom: None,
            on_pan: None,
            on_navigation: None,
            on_marker_move: None,
            on_marker_range_change: None,
            on_marker_add: None,
            on_marker_delete: None,
            on_loop_region_change: None,
            on_selection_change: None,
        }
    }

    /// Sets the ruler strip height (ticks and labels).
    pub fn ruler_height(mut self, ruler_height: u32) -> Self {
        self.ruler_height = ruler_height.clamp(16, 96);
        self
    }

    /// Sets the header column indent in logical pixels (e.g. 104px lane-header in DAW arrange views).
    /// Ruler ticks, grid lines, and playhead will start at `x + header_indent`.
    pub fn header_indent(mut self, indent: u32) -> Self {
        self.header_indent = indent;
        self
    }

    /// Sets the timeline axis mode (e.g. seconds or musical beats/bars).
    pub fn axis(mut self, axis: TimelineTimeAxis) -> Self {
        self.axis = axis;
        self
    }

    /// Configures musical beats/bars axis with BPM and time signature (default 4/4).
    pub fn beats(mut self, bpm: f64) -> Self {
        self.axis = TimelineTimeAxis::Beats {
            bpm: bpm.max(1.0),
            numerator: 4,
            denominator: 4,
        };
        self
    }

    /// Configures musical beats/bars axis with BPM, numerator, and denominator.
    pub fn time_signature(mut self, bpm: f64, numerator: u32, denominator: u32) -> Self {
        self.axis = TimelineTimeAxis::Beats {
            bpm: bpm.max(1.0),
            numerator: numerator.clamp(1, 64),
            denominator: denominator.clamp(1, 64),
        };
        self
    }

    /// Configures pure musical beats domain (independent of BPM/tempo), where
    /// playhead, duration, zoom (px/beat), offset (beats), markers, and loop/selection
    /// regions operate directly in musical beat space.
    pub fn beats_domain(mut self, numerator: u32, denominator: u32) -> Self {
        self.axis = TimelineTimeAxis::BeatsDomain {
            numerator: numerator.clamp(1, 64),
            denominator: denominator.clamp(1, 64),
        };
        self
    }

    /// Supplies a time-signature map `(beat, numerator, denominator)` for
    /// [`TimelineTimeAxis::BeatsDomain`], updating measure numbers and tick
    /// intervals across meter changes (`REQ-679`).
    pub fn time_signature_changes(
        mut self,
        changes: impl IntoIterator<Item = (f64, u32, u32)>,
    ) -> Self {
        let mut parsed: Vec<TimeSignatureChange> = changes
            .into_iter()
            .filter(|(beat, num, den)| beat.is_finite() && *beat >= 0.0 && *num >= 1 && *den >= 1)
            .map(|(beat, numerator, denominator)| TimeSignatureChange {
                beat,
                numerator: numerator.clamp(1, 64),
                denominator: denominator.clamp(1, 64),
            })
            .collect();
        parsed.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        self.time_signature_changes = parsed;
        self
    }

    /// Sets the controlled zoom in logical pixels per axis unit (seconds, or beats in beats-domain mode).
    pub fn zoom(mut self, zoom: f32) -> Self {
        self.zoom = Some(zoom);
        self
    }

    /// Declares an optional controlled zoom in logical pixels per axis unit (seconds, or beats in beats-domain mode).
    pub fn zoom_if(mut self, zoom: Option<f32>) -> Self {
        self.zoom = zoom;
        self
    }

    /// Sets the controlled pan offset in axis units (seconds, or beats in
    /// beats-domain mode).
    pub fn offset(mut self, offset: f64) -> Self {
        self.offset = Some(offset.max(0.0));
        self
    }

    /// Declares an optional controlled pan offset in axis units (seconds, or
    /// beats in beats-domain mode).
    pub fn offset_if(mut self, offset: Option<f64>) -> Self {
        self.offset = offset.map(|o| o.max(0.0));
        self
    }

    /// Declares ruler/track markers.
    pub fn markers(mut self, markers: impl IntoIterator<Item = TimelineMarker>) -> Self {
        self.markers = markers.into_iter().collect();
        self
    }

    /// Declares the loop region as `(start, end)` in axis units (seconds, or
    /// beats with [`Self::beats_domain`]).
    pub fn loop_region(mut self, start: f64, end: f64) -> Self {
        self.loop_region = Some((start.min(end), end.max(start)));
        self
    }

    /// Declares an optional loop region; `None` clears it. Used by language
    /// frontends whose region bindings resolve to nothing.
    pub fn loop_region_if(mut self, region: Option<(f64, f64)>) -> Self {
        self.loop_region = region.map(|(start, end)| (start.min(end), end.max(start)));
        self
    }

    /// Enables dragging in the track band to create a new loop region even when
    /// `loop_region` is `None` or outside an existing loop (`REQ-678`).
    pub fn loop_gesture_band(mut self, enabled: bool) -> Self {
        self.loop_gesture_band = enabled;
        self
    }

    /// Declares the selected range as `(start, end)` in axis units (seconds,
    /// or beats with [`Self::beats_domain`]).
    pub fn selection(mut self, start: f64, end: f64) -> Self {
        self.selection = Some((start.min(end), end.max(start)));
        self
    }

    /// Declares an optional selection range; `None` clears it.
    pub fn selection_if(mut self, range: Option<(f64, f64)>) -> Self {
        self.selection = range.map(|(start, end)| (start.min(end), end.max(start)));
        self
    }

    /// Prevents pointer scrubbing and panning while staying visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Names the scrub action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Names an interaction-specific action in the language-neutral tree.
    pub fn interaction_action(
        mut self,
        interaction: TimelineInteraction,
        id: impl Into<String>,
    ) -> Self {
        self.interaction_actions.insert(interaction, id.into());
        self
    }

    /// Receives each scrubbed playhead time while the pointer drags.
    pub fn on_scrub(mut self, action: impl FnMut(f64) + 'static) -> Self {
        self.on_scrub = Some(Box::new(action));
        self
    }

    /// Receives zoom updates (pixels per axis unit: seconds, or beats in
    /// beats-domain mode) from modifier-wheel zooming.
    pub fn on_zoom(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_zoom = Some(Box::new(action));
        self
    }

    /// Receives pan offset updates (axis units: seconds, or beats in
    /// beats-domain mode) from track dragging or wheel scrolling.
    pub fn on_pan(mut self, action: impl FnMut(f64) + 'static) -> Self {
        self.on_pan = Some(Box::new(action));
        self
    }

    /// Receives both zoom and offset whenever navigation changes.
    pub fn on_navigation(mut self, action: impl FnMut(f32, f64) + 'static) -> Self {
        self.on_navigation = Some(Box::new(action));
        self
    }

    /// Receives marker move edits `(marker_index, new_time)` when marker flags
    /// are dragged along the ruler. Positions are in axis units (seconds, or
    /// beats in beats-domain mode).
    pub fn on_marker_move(mut self, action: impl FnMut(usize, f64) + 'static) -> Self {
        self.on_marker_move = Some(Box::new(action));
        self
    }

    /// Receives ranged marker updates `(index, start, end)` when a ranged
    /// marker's band or end-edge handle is dragged (#112).
    pub fn on_marker_range_change(mut self, action: impl FnMut(usize, f64, f64) + 'static) -> Self {
        self.on_marker_range_change = Some(Box::new(action));
        self
    }

    /// Receives marker add requests `time` when the ruler's empty tick area is
    /// double-clicked, in axis units (seconds, or beats in beats-domain mode).
    /// The host owns the marker list: append a marker at `time` and rebuild.
    pub fn on_marker_add(mut self, action: impl FnMut(f64) + 'static) -> Self {
        self.on_marker_add = Some(Box::new(action));
        self
    }

    /// Receives marker delete requests `marker_index` when an existing marker
    /// flag on the ruler is double-clicked. The host owns the marker list:
    /// remove the marker at `marker_index` and rebuild.
    pub fn on_marker_delete(mut self, action: impl FnMut(usize) + 'static) -> Self {
        self.on_marker_delete = Some(Box::new(action));
        self
    }

    /// Receives loop region range updates `(start, end)` when the loop band or
    /// its boundary handles are dragged, in axis units (seconds, or beats in
    /// beats-domain mode). Boundary handles resize; dragging the painted band
    /// in the track area moves the whole region.
    pub fn on_loop_region_change(mut self, action: impl FnMut(f64, f64) + 'static) -> Self {
        self.on_loop_region_change = Some(Box::new(action));
        self
    }

    /// Receives selection range updates `(start, end)` when the selection band
    /// or its boundary handles are dragged, in axis units (seconds, or beats
    /// in beats-domain mode). Boundary handles resize; dragging the painted
    /// band in the track area moves the whole range.
    pub fn on_selection_change(mut self, action: impl FnMut(f64, f64) + 'static) -> Self {
        self.on_selection_change = Some(Box::new(action));
        self
    }
}

impl From<TimelineView> for View {
    fn from(timeline: TimelineView) -> Self {
        Self::Timeline(timeline)
    }
}
