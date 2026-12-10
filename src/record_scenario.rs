//! REQ-559 — scenario model for deterministic headless frame recording.
//!
//! A scenario is a small JSON list of timed input steps. It is pure data: no
//! harness, no clock and no I/O, so the same script parses identically on
//! native and wasm and can be validated before a render starts.

use serde::{Deserialize, Serialize};

/// One input step at a normalized timeline position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordStep {
    /// Move the synthetic cursor to a logical pixel position.
    Move { at_ms: u64, x: f64, y: f64 },
    /// Press (and release) at a logical pixel position.
    Click { at_ms: u64, x: f64, y: f64 },
    /// Send a named key (for example `Enter` or `Escape`).
    Key { at_ms: u64, key: String },
    /// Scroll vertically in logical pixels.
    Scroll { at_ms: u64, delta_y: f64 },
}

impl RecordStep {
    pub fn at_ms(&self) -> u64 {
        match self {
            Self::Move { at_ms, .. }
            | Self::Click { at_ms, .. }
            | Self::Key { at_ms, .. }
            | Self::Scroll { at_ms, .. } => *at_ms,
        }
    }
}

/// A validated, time-ordered recording script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecordScenario {
    pub steps: Vec<RecordStep>,
}

impl RecordScenario {
    /// Parse and validate a scenario JSON document.
    pub fn parse(json: &str) -> Result<Self, String> {
        let scenario: Self = serde_json::from_str(json)
            .map_err(|error| format!("invalid scenario JSON: {error}"))?;
        if scenario.steps.len() > 10_000 {
            return Err("scenario has more than 10000 steps".to_owned());
        }
        for step in &scenario.steps {
            match step {
                RecordStep::Move { x, y, .. } | RecordStep::Click { x, y, .. } => {
                    if !x.is_finite() || !y.is_finite() {
                        return Err("pointer coordinates must be finite".to_owned());
                    }
                }
                RecordStep::Scroll { delta_y, .. } => {
                    if !delta_y.is_finite() {
                        return Err("scroll delta must be finite".to_owned());
                    }
                }
                RecordStep::Key { key, .. } => {
                    if key.is_empty() || key.chars().count() > 64 {
                        return Err("key must be 1–64 characters".to_owned());
                    }
                }
            }
        }
        let mut sorted = scenario;
        sorted.steps.sort_by_key(RecordStep::at_ms);
        Ok(sorted)
    }

    /// Steps whose timestamp has elapsed at `elapsed_ms`, in script order.
    pub fn due(&self, elapsed_ms: u64) -> impl Iterator<Item = &RecordStep> {
        self.steps
            .iter()
            .take_while(move |step| step.at_ms() <= elapsed_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = r#"[
        {"type":"click","at_ms":120,"x":40,"y":20},
        {"type":"move","at_ms":30,"x":10,"y":12},
        {"type":"key","at_ms":200,"key":"Enter"},
        {"type":"scroll","at_ms":80,"delta_y":-24}
    ]"#;

    #[test]
    fn parses_sorts_and_releases_steps_on_time() {
        let scenario = RecordScenario::parse(SCRIPT).expect("valid scenario");
        assert_eq!(
            scenario
                .steps
                .iter()
                .map(RecordStep::at_ms)
                .collect::<Vec<_>>(),
            vec![30, 80, 120, 200]
        );
        assert_eq!(scenario.due(100).count(), 2);
        assert_eq!(scenario.due(150).count(), 3);
        assert_eq!(scenario.due(500).count(), 4);
    }

    #[test]
    fn hostile_scripts_fail_closed() {
        assert!(RecordScenario::parse("{}").is_err());
        assert!(RecordScenario::parse(r#"[{"type":"click","at_ms":0,"x":"NaN","y":0}]"#).is_err());
        assert!(RecordScenario::parse(r#"[{"type":"key","at_ms":0,"key":""}]"#).is_err());
    }
}
