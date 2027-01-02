//! Serializable, DSL-friendly declaration of a multi-channel level meter.
//!
//! [`crate::level_meter::LevelMeter`] is a pure algorithm slice: it turns raw
//! levels plus a monotonic clock into invariant layout rects and moving painted
//! value rects, but it knows nothing about views, scenes or `.ame`. This module
//! is the wire-safe declaration layer a `View` / `.ame` screen carries. The
//! renderer feeds the declared levels to the evaluator and paints the real
//! channel / fill / peak / tick geometry it returns.

use serde::{Deserialize, Serialize};

use crate::view::View;

fn default_channels() -> usize {
    2
}

fn default_ticks() -> usize {
    crate::level_meter::DEFAULT_TICKS
}

fn default_hold_ms() -> u64 {
    crate::level_meter::DEFAULT_HOLD_MS
}

fn default_ceiling() -> f32 {
    crate::level_meter::DEFAULT_CEILING
}

fn default_min_db() -> f32 {
    crate::widgets::audio_meter::DB_FLOOR / 2.0
}

fn default_max_db() -> f32 {
    0.0
}

/// How raw level amplitudes map onto the normalized meter range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterScale {
    /// Linear amplitude normalized directly by `ceiling`.
    #[default]
    Linear,
    /// Convert amplitude to decibels via `audio_meter::linear_to_db` and map
    /// `[min_db, max_db]` onto `0..=1` via `db_to_normalized` (REQ-467).
    Decibel,
}

/// Wire-safe mirror of [`crate::level_meter::Orientation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterOrientation {
    /// Channels side by side, fill grows bottom-to-top.
    #[default]
    Vertical,
    /// Channels stacked top-to-bottom, fill grows left-to-right.
    Horizontal,
}

impl MeterOrientation {
    /// Convert to the evaluator's own orientation type.
    pub const fn to_core(self) -> crate::level_meter::Orientation {
        match self {
            Self::Vertical => crate::level_meter::Orientation::Vertical,
            Self::Horizontal => crate::level_meter::Orientation::Horizontal,
        }
    }
}

/// Where a level meter reads its channel levels from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeterSource {
    /// Levels are supplied by the view declaration (`levels` / its binding).
    #[default]
    Static,
    /// Levels come from the host audio callback pipeline
    /// (`audio::meter_pipeline::live_audio_snapshot`), published by
    /// `AudioMeterPipeline::publish` (REQ-467, #3178).
    Live,
}

/// Serializable level-meter payload carried by `ViewKind::LevelMeter`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelMeterSpec {
    /// Number of channels (clamped to `1..=32` at validation).
    #[serde(default = "default_channels")]
    pub channels: usize,
    /// Fill direction / channel arrangement.
    #[serde(default)]
    pub orientation: MeterOrientation,
    /// Number of scale ticks along the length axis (`0..=128`).
    #[serde(default = "default_ticks")]
    pub ticks: usize,
    /// Peak-hold window in milliseconds (`0..=3_600_000`).
    #[serde(default = "default_hold_ms")]
    pub hold_ms: u64,
    /// Raw level considered full scale; must be finite and positive.
    #[serde(default = "default_ceiling")]
    pub ceiling: f32,
    /// Linear amplitude or decibel scale mapping (REQ-467).
    #[serde(default)]
    pub scale: MeterScale,
    /// Host audio callback source (`source: live`) or static declared levels.
    #[serde(default)]
    pub source: MeterSource,
    /// Lower end of the decibel window (only used by `MeterScale::Decibel`).
    #[serde(default = "default_min_db")]
    pub min_db: f32,
    /// Upper end of the decibel window (only used by `MeterScale::Decibel`).
    #[serde(default = "default_max_db")]
    pub max_db: f32,
    /// Caller-supplied raw levels, one per channel. Missing entries are zero.
    #[serde(default)]
    pub levels: Vec<f32>,
    /// Monotonic clock in milliseconds used for peak-hold decisions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<u64>,
    /// Binding name that drives `levels` (REQ-539). The closure used by
    /// [`Self::resolve_dynamic`] may return one value for the plain name or
    /// per-channel values keyed as `"<name>.0"`, `"<name>.1"`, ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levels_binding: Option<String>,
    /// Binding name that drives `now` (REQ-539).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_binding: Option<String>,
}

impl Default for LevelMeterSpec {
    fn default() -> Self {
        Self {
            channels: default_channels(),
            orientation: MeterOrientation::Vertical,
            ticks: default_ticks(),
            hold_ms: default_hold_ms(),
            ceiling: default_ceiling(),
            scale: MeterScale::Linear,
            source: MeterSource::Static,
            min_db: default_min_db(),
            max_db: default_max_db(),
            levels: Vec::new(),
            now: None,
            levels_binding: None,
            now_binding: None,
        }
    }
}

impl LevelMeterSpec {
    /// Declare a meter with `channels` channels and no signal yet.
    pub fn new(channels: usize) -> Self {
        Self {
            channels,
            ..Self::default()
        }
    }

    /// Supply the raw level of every channel.
    pub fn with_levels(mut self, levels: impl Into<Vec<f32>>) -> Self {
        self.levels = levels.into();
        self.levels_binding = None;
        self
    }

    /// Record a binding that drives `levels` and bake its current values.
    pub fn with_levels_binding(
        mut self,
        name: impl Into<String>,
        levels: impl Into<Vec<f32>>,
    ) -> Self {
        self.levels = levels.into();
        self.levels_binding = Some(name.into());
        self
    }

    /// Record a binding that drives `now` and bake its current value.
    pub fn with_now_binding(mut self, name: impl Into<String>, now: u64) -> Self {
        self.now = Some(now);
        self.now_binding = Some(name.into());
        self
    }

    /// Choose horizontal (left-to-right) channel layout.
    pub fn horizontal(mut self) -> Self {
        self.orientation = MeterOrientation::Horizontal;
        self
    }

    /// Map amplitudes through decibels over `[min_db, max_db]` (REQ-467).
    pub fn with_decibel_scale(mut self, min_db: f32, max_db: f32) -> Self {
        self.scale = MeterScale::Decibel;
        self.min_db = min_db;
        self.max_db = max_db;
        self
    }

    /// Resolve recorded binding references against live values (REQ-539).
    ///
    /// For `levels`, per-channel keys `"<name>.0"`, `"<name>.1"`, ... are
    /// preferred so a mixer can drive several channels from one binding name;
    /// if none resolve, the plain name supplies a single level. Missing or
    /// invalid values leave the baked-in literal fallback untouched.
    pub fn resolve_dynamic(&self, values: &dyn Fn(&str) -> Option<f32>) -> Self {
        let mut resolved = self.clone();
        if let Some(name) = &self.levels_binding {
            let mut levels = Vec::with_capacity(self.channels);
            for index in 0..self.channels {
                let key = format!("{name}.{index}");
                match values(&key) {
                    Some(value) if value.is_finite() && value >= 0.0 => levels.push(value),
                    _ => break,
                }
            }
            if levels.is_empty()
                && let Some(value) = values(name)
                && value.is_finite()
                && value >= 0.0
            {
                levels.push(value);
            }
            if !levels.is_empty() {
                resolved.levels = levels;
            }
        }
        if let Some(name) = &self.now_binding
            && let Some(value) = values(name)
            && value.is_finite()
            && value >= 0.0
        {
            resolved.now = Some(value as u64);
        }
        resolved
    }

    /// Validate ranges and caller-supplied levels before painting.
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=32).contains(&self.channels) {
            return Err("level meter channels must be in 1..=32".to_owned());
        }
        if self.ticks > 128 {
            return Err("level meter ticks must be in 0..=128".to_owned());
        }
        if self.hold_ms > 3_600_000 {
            return Err("level meter hold_ms must be in 0..=3600000".to_owned());
        }
        if !self.ceiling.is_finite() || self.ceiling <= 0.0 {
            return Err("level meter ceiling must be finite and positive".to_owned());
        }
        if self.scale == MeterScale::Decibel
            && (!self.min_db.is_finite() || !self.max_db.is_finite() || self.max_db <= self.min_db)
        {
            return Err("level meter decibel range must be finite with max_db > min_db".to_owned());
        }
        if self.levels.len() > self.channels {
            return Err("level meter has more levels than channels".to_owned());
        }
        if self
            .levels
            .iter()
            .any(|level| !level.is_finite() || *level < 0.0)
        {
            return Err("level meter levels must be finite and non-negative".to_owned());
        }
        Ok(())
    }
}

impl View {
    /// Wrap `child` in a declarative level-meter node. The wrapper's
    /// structural identity is assigned by the builder so it can be targeted by
    /// a `NodePath` just like any other wrapper.
    pub fn level_meter(spec: LevelMeterSpec, child: View) -> Self {
        Self::LevelMeter {
            spec,
            child: Box::new(child),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> LevelMeterSpec {
        LevelMeterSpec::new(2)
            .horizontal()
            .with_levels(vec![0.25, 0.9])
    }

    #[test]
    fn spec_round_trips_through_serde() {
        let spec = spec();
        let json = serde_json::to_string(&spec).expect("spec serializes");
        let back: LevelMeterSpec = serde_json::from_str(&json).expect("spec deserializes");
        assert_eq!(spec, back);
        assert!(json.contains("\"orientation\":\"horizontal\""), "{json}");
        assert!(json.contains("\"levels\""), "{json}");
        assert!(json.contains("\"channels\""), "{json}");
    }

    #[test]
    fn defaults_round_trip_and_are_stable() {
        let default = LevelMeterSpec::default();
        let json = serde_json::to_string(&default).expect("default serializes");
        let back: LevelMeterSpec = serde_json::from_str(&json).expect("default deserializes");
        assert_eq!(default, back);
        assert_eq!(back.ticks, crate::level_meter::DEFAULT_TICKS);
        assert_eq!(back.hold_ms, crate::level_meter::DEFAULT_HOLD_MS);
    }

    #[test]
    fn spec_validates_ranges() {
        assert!(spec().validate().is_ok());
        assert!(LevelMeterSpec::new(0).validate().is_err());
        assert!(
            LevelMeterSpec::new(1)
                .with_levels(vec![1.0, 2.0])
                .validate()
                .is_err()
        );
        let mut bad = LevelMeterSpec::new(1);
        bad.ceiling = f32::NAN;
        assert!(bad.validate().is_err());
        let mut bad = LevelMeterSpec::new(1);
        bad.ticks = 129;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn built_tree_keeps_the_spec_and_serializes() {
        let built = View::level_meter(spec(), View::Text("meter".to_owned()))
            .build()
            .expect("tree builds");
        built.tree.validate().expect("tree validates");
        let crate::view::ViewKind::LevelMeter { spec } = &built.tree.root.kind else {
            panic!("expected LevelMeter kind, got {:?}", built.tree.root.kind);
        };
        assert_eq!(spec.levels, vec![0.25, 0.9]);
        assert!(
            serde_json::to_string(&built.tree).is_ok(),
            "tree serializes"
        );
        assert_eq!(built.tree.root.children.len(), 1);
    }

    #[test]
    fn binding_references_round_trip_and_resolve_per_frame() {
        // REQ-539: binding names travel on the wire; literals remain fallbacks.
        let spec = LevelMeterSpec::new(2)
            .with_levels_binding("meter", vec![0.1, 0.2])
            .with_now_binding("clock", 100);
        let json = serde_json::to_string(&spec).expect("serializes");
        let back: LevelMeterSpec = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(spec, back);
        assert!(json.contains("\"levels_binding\":\"meter\""), "{json}");
        assert!(json.contains("\"now_binding\":\"clock\""), "{json}");

        let live = back.resolve_dynamic(&|name| match name {
            "meter.0" => Some(0.6),
            "meter.1" => Some(0.85),
            "clock" => Some(250.0),
            _ => None,
        });
        assert_eq!(live.levels, vec![0.6, 0.85], "per-channel live levels");
        assert_eq!(live.now, Some(250), "live clock drives peak hold");
        assert_eq!(spec.levels, vec![0.1, 0.2], "original keeps fallback");

        // Plain binding name drives a single channel when no indexed keys exist.
        let single = back.resolve_dynamic(&|name| {
            if name == "meter" { Some(0.42) } else { None }
        });
        assert_eq!(single.levels, vec![0.42]);

        // Missing/invalid values keep the fallbacks.
        let missing = back.resolve_dynamic(&|_| None);
        assert_eq!(missing.levels, vec![0.1, 0.2]);
        assert_eq!(missing.now, Some(100));
        missing.validate().expect("resolved spec validates");
    }
}
