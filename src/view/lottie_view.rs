//! Serializable, DSL-friendly declaration of a Lottie animation view.
//!
//! [`crate::lottie::LottieView`] is a pure, deterministic evaluator: it parses a
//! small Lottie subset and samples an [`crate::lottie::AnimationFrame`] at a
//! requested frame, but it knows nothing about views, scenes or `.ame`. This
//! module is the wire-safe declaration layer a `View` / `.ame` screen carries.
//! At draw time the renderer parses the document and paints the sampled frame
//! with the evaluator's real transform / colour / shape data; nothing here
//! touches a scene, a GPU, the filesystem or a media decoder.

use serde::{Deserialize, Serialize};

use crate::view::View;

fn default_progress() -> f32 {
    0.5
}

/// Serializable Lottie payload carried by `ViewKind::Lottie`.
///
/// `document` is an inline Lottie JSON document (the supported subset is
/// documented on [`crate::lottie::LottieView`]). Keeping it as text means the
/// whole declaration round-trips through serde with no raw buffer or asset
/// handle. The sampled instant is either an absolute `frame` or a normalized
/// `progress` inside the composition's `ip..=op` window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LottieSpec {
    /// Inline Lottie JSON document.
    pub document: String,
    /// Absolute composition frame to evaluate. Takes precedence over `progress`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<f32>,
    /// Normalized `0.0..=1.0` progress used when `frame` is absent.
    #[serde(default = "default_progress")]
    pub progress: f32,
    /// Binding name that drives `progress` (REQ-539). When present, the
    /// renderer's per-frame resolver may replace `progress` with the binding's
    /// current value; lowering already bakes the value at build time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress_binding: Option<String>,
    /// Binding name that drives `frame` (REQ-539). Takes precedence over
    /// `progress_binding` when both are recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_binding: Option<String>,
}

impl LottieSpec {
    /// Declare a document at its midpoint progress.
    pub fn new(document: impl Into<String>) -> Self {
        Self {
            document: document.into(),
            frame: None,
            progress: default_progress(),
            progress_binding: None,
            frame_binding: None,
        }
    }

    /// Sample a specific absolute frame, clamped by the evaluator.
    pub fn with_frame(mut self, frame: f32) -> Self {
        self.frame = Some(frame);
        self.progress_binding = None;
        self.frame_binding = None;
        self
    }

    /// Sample a normalized progress inside the composition window.
    pub fn with_progress(mut self, progress: f32) -> Self {
        self.frame = None;
        self.frame_binding = None;
        self.progress_binding = None;
        self.progress = progress;
        self
    }

    /// Record a binding that drives `progress` and bake its current value.
    pub fn with_progress_binding(mut self, name: impl Into<String>, progress: f32) -> Self {
        self.frame = None;
        self.frame_binding = None;
        self.progress = progress;
        self.progress_binding = Some(name.into());
        self
    }

    /// Record a binding that drives `frame` and bake its current value.
    pub fn with_frame_binding(mut self, name: impl Into<String>, frame: f32) -> Self {
        self.frame = Some(frame);
        self.progress_binding = None;
        self.frame_binding = Some(name.into());
        self
    }

    /// Resolve recorded binding references against live values (REQ-539).
    ///
    /// The closure is keyed by binding name; a missing or non-finite value
    /// leaves the baked-in literal fallback untouched. Callers that do not
    /// rebuild the view tree each frame can call this before painting.
    pub fn resolve_dynamic(&self, values: &dyn Fn(&str) -> Option<f32>) -> Self {
        let mut resolved = self.clone();
        if let Some(name) = &self.progress_binding
            && let Some(value) = values(name)
            && value.is_finite()
        {
            resolved.progress = value.clamp(0.0, 1.0);
        }
        if let Some(name) = &self.frame_binding
            && let Some(value) = values(name)
            && value.is_finite()
        {
            resolved.frame = Some(value);
        }
        resolved
    }

    /// Reject malformed declarations before they can reach the renderer.
    pub fn validate(&self) -> Result<(), String> {
        crate::lottie::LottieView::from_json(&self.document)
            .map_err(|error| format!("lottie document: {error}"))?;
        if self.frame.is_some_and(|frame| !frame.is_finite()) {
            return Err("lottie frame must be finite".to_owned());
        }
        if !self.progress.is_finite() || !(0.0..=1.0).contains(&self.progress) {
            return Err("lottie progress must be in 0..=1".to_owned());
        }
        Ok(())
    }
}

impl View {
    /// Wrap `child` in a declarative Lottie node. The wrapper's structural
    /// identity is assigned by the builder so it can be targeted by a
    /// `NodePath` just like any other wrapper.
    pub fn lottie(spec: LottieSpec, child: View) -> Self {
        Self::Lottie {
            spec,
            child: Box::new(child),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document() -> String {
        r#"{
            "fr": 30, "ip": 0, "op": 10, "w": 100, "h": 100,
            "layers": [{
                "ty": 4, "nm": "dot", "ip": 0, "op": 10,
                "ks": {
                    "p": {"a": 1, "k": [
                        {"t": 0, "s": [0, 0, 0]},
                        {"t": 10, "s": [100, 100, 0]}
                    ]},
                    "o": {"a": 1, "k": [
                        {"t": 0, "s": [0]}, {"t": 10, "s": [100]}
                    ]}
                },
                "shapes": [{"ty": "el"}, {"ty": "fl", "c": {"a": 0, "k": [1, 0, 0, 1]}}]
            }]
        }"#
        .to_owned()
    }

    #[test]
    fn spec_round_trips_through_serde() {
        let spec = LottieSpec::new(document()).with_progress(0.25);
        let json = serde_json::to_string(&spec).expect("spec serializes");
        let back: LottieSpec = serde_json::from_str(&json).expect("spec deserializes");
        assert_eq!(spec, back);
        assert!(json.contains("\"document\""), "wire shape: {json}");

        let frame_spec = LottieSpec::new(document()).with_frame(7.0);
        let json = serde_json::to_string(&frame_spec).expect("frame spec serializes");
        let back: LottieSpec = serde_json::from_str(&json).expect("frame spec deserializes");
        assert_eq!(frame_spec, back);
    }

    #[test]
    fn spec_validates_document_and_instant() {
        assert!(LottieSpec::new(document()).validate().is_ok());
        assert!(LottieSpec::new("not json").validate().is_err());
        assert!(
            LottieSpec::new(document())
                .with_progress(f32::NAN)
                .validate()
                .is_err()
        );
        assert!(
            LottieSpec::new(document())
                .with_progress(1.5)
                .validate()
                .is_err()
        );
        assert!(
            LottieSpec::new(document())
                .with_frame(f32::INFINITY)
                .validate()
                .is_err()
        );
    }

    #[test]
    fn built_tree_keeps_the_spec_and_serializes() {
        let built = View::lottie(
            LottieSpec::new(document()).with_frame(5.0),
            View::Text("animation".to_owned()),
        )
        .build()
        .expect("tree builds");
        built.tree.validate().expect("tree validates");
        let crate::view::ViewKind::Lottie { spec } = &built.tree.root.kind else {
            panic!("expected Lottie kind, got {:?}", built.tree.root.kind);
        };
        assert_eq!(spec.frame, Some(5.0));
        assert!(
            serde_json::to_string(&built.tree).is_ok(),
            "tree serializes"
        );
        assert_eq!(built.tree.root.children.len(), 1);
    }

    #[test]
    fn binding_reference_round_trips_and_resolves_per_frame() {
        // REQ-539: the binding name is recorded, the literal stays as fallback.
        let spec = LottieSpec::new(document()).with_progress_binding("playhead", 0.25);
        let json = serde_json::to_string(&spec).expect("spec serializes");
        let back: LottieSpec = serde_json::from_str(&json).expect("spec deserializes");
        assert_eq!(spec, back);
        assert!(json.contains("\"progress_binding\":\"playhead\""), "{json}");

        let live = back.resolve_dynamic(&|name| {
            if name == "playhead" { Some(0.8) } else { None }
        });
        assert_eq!(live.progress, 0.8, "live binding must drive progress");
        assert_eq!(spec.progress, 0.25, "original spec keeps the fallback");
        live.validate().expect("resolved spec still validates");

        // Missing binding and out-of-range values fall back / clamp safely.
        let missing = spec.resolve_dynamic(&|_| None);
        assert_eq!(missing.progress, 0.25);
        let clamped = spec.resolve_dynamic(&|_| Some(4.2));
        assert_eq!(clamped.progress, 1.0);
    }

    #[test]
    fn frame_binding_resolves_and_takes_precedence() {
        let spec = LottieSpec::new(document()).with_frame_binding("frame_no", 3.0);
        let live = spec.resolve_dynamic(&|name| {
            if name == "frame_no" { Some(7.0) } else { None }
        });
        assert_eq!(live.frame, Some(7.0));
        assert_eq!(live.frame_binding.as_deref(), Some("frame_no"));
        assert_eq!(spec.frame, Some(3.0));
    }
}
