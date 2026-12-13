use std::time::Duration;

use serde::Serialize;
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::window::Window;

use super::{AmeApplication, RuntimeEvent, run_on_event_loop_with_smoke, valid_scale_factor};
use crate::app::App;
use crate::event::{AmeEvent, KeyModifiers};
use crate::view::{ViewKind, ViewNode};
use crate::wasm_time::Instant;

pub const NATIVE_TIMING_SCOPE: &str = "native_window_event_loop_to_first_present";

#[derive(Debug, Clone, PartialEq)]
pub enum SmokeStep {
    Create,
    Focus {
        focused: bool,
    },
    Click {
        x: Option<f64>,
        y: Option<f64>,
        target: Option<String>,
    },
    Key {
        key: String,
        modifiers: KeyModifiers,
    },
    Resize {
        width: u32,
        height: u32,
    },
    Close,
}

impl SmokeStep {
    pub fn op_name(&self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Focus { .. } => "focus",
            Self::Click { .. } => "click",
            Self::Key { .. } => "key",
            Self::Resize { .. } => "resize",
            Self::Close => "close",
        }
    }

    pub fn is_input_step(&self) -> bool {
        matches!(
            self,
            Self::Focus { .. } | Self::Click { .. } | Self::Key { .. } | Self::Resize { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SmokeFlow {
    pub timeout_ms: u64,
    pub steps: Vec<SmokeStep>,
}

impl Default for SmokeFlow {
    fn default() -> Self {
        Self {
            timeout_ms: 10_000,
            steps: vec![SmokeStep::Create, SmokeStep::Close],
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SmokeStepReport {
    pub index: usize,
    pub op: String,
    pub status: String,
    pub dispatch_to_present_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SmokeLatencySummary {
    pub sample_count: usize,
    pub p50_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub samples_ms: Vec<f64>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct SmokeWindowInfo {
    pub title: String,
    pub initial_size: Option<[u32; 2]>,
    pub final_size: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SmokeReport {
    pub status: String,
    pub timing_scope: String,
    pub timing_unit: String,
    pub create_to_first_present_ms: Option<f64>,
    pub native_input_to_present_ms: SmokeLatencySummary,
    pub steps: Vec<SmokeStepReport>,
    pub window: SmokeWindowInfo,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn summarize_native_latencies(samples: &[f64]) -> SmokeLatencySummary {
    let mut sorted: Vec<f64> = samples
        .iter()
        .copied()
        .filter(|value| value.is_finite() && *value >= 0.0)
        .collect();
    if sorted.is_empty() {
        return SmokeLatencySummary {
            sample_count: 0,
            p50_ms: None,
            p95_ms: None,
            max_ms: None,
            samples_ms: Vec::new(),
        };
    }
    sorted.sort_by(f64::total_cmp);
    let p50_ms = if sorted.len().is_multiple_of(2) {
        let upper = sorted.len() / 2;
        (sorted[upper - 1] + sorted[upper]) * 0.5
    } else {
        sorted[sorted.len() / 2]
    };
    let p95_index = sorted
        .len()
        .saturating_mul(95)
        .div_ceil(100)
        .saturating_sub(1);
    SmokeLatencySummary {
        sample_count: sorted.len(),
        p50_ms: Some(p50_ms),
        p95_ms: Some(sorted[p95_index]),
        max_ms: Some(sorted[sorted.len() - 1]),
        samples_ms: samples.to_vec(),
    }
}

pub(crate) struct NativeSmokeSession {
    flow: SmokeFlow,
    started_at: Instant,
    deadline: Instant,
    next_step: usize,
    initial_present_seen: bool,
    in_flight: Option<(usize, Instant)>,
    create_to_first_present_ms: Option<f64>,
    latencies_ms: Vec<f64>,
    step_reports: Vec<SmokeStepReport>,
    window_info: SmokeWindowInfo,
    finished: bool,
    error: Option<String>,
}

impl NativeSmokeSession {
    pub(crate) fn new(flow: SmokeFlow) -> Self {
        let now = Instant::now();
        let timeout = Duration::from_millis(flow.timeout_ms.max(1));
        Self {
            flow,
            started_at: now,
            deadline: now + timeout,
            next_step: 0,
            initial_present_seen: false,
            in_flight: None,
            create_to_first_present_ms: None,
            latencies_ms: Vec::new(),
            step_reports: Vec::new(),
            window_info: SmokeWindowInfo::default(),
            finished: false,
            error: None,
        }
    }

    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }

    pub(crate) fn is_timed_out(&self, now: Instant) -> bool {
        !self.finished && now >= self.deadline
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.finished
    }

    pub(crate) fn note_window_created(&mut self, window: Option<&std::sync::Arc<Window>>) {
        if let Some(window) = window {
            let scale = valid_scale_factor(window.scale_factor());
            let phys = window.inner_size();
            let logical_w = (f64::from(phys.width) / scale).round().max(1.0) as u32;
            let logical_h = (f64::from(phys.height) / scale).round().max(1.0) as u32;
            self.window_info.title = window.title();
            self.window_info.initial_size = Some([logical_w, logical_h]);
            self.window_info.final_size = Some([logical_w, logical_h]);
        }
    }

    pub(crate) fn fail(&mut self, message: impl Into<String>) {
        if self.finished {
            return;
        }
        let message = message.into();
        if let Some((index, _)) = self.in_flight.take()
            && let Some(step) = self.flow.steps.get(index)
        {
            self.step_reports.push(SmokeStepReport {
                index,
                op: step.op_name().to_owned(),
                status: "failed".to_owned(),
                dispatch_to_present_ms: None,
                error: Some(message.clone()),
            });
        }
        self.error = Some(message);
        self.finished = true;
    }

    pub(crate) fn fail_timeout(&mut self) {
        let step_desc = if let Some((index, _)) = self.in_flight {
            format!("waiting for present on step {index}")
        } else if !self.initial_present_seen {
            "waiting for initial window present".to_owned()
        } else {
            format!("at step {}", self.next_step)
        };
        self.fail(format!(
            "unresponsive timeout after {}ms ({step_desc})",
            self.flow.timeout_ms
        ));
    }

    pub(crate) fn into_report(self) -> SmokeReport {
        let status = if self.error.is_none() { "ok" } else { "failed" };
        SmokeReport {
            status: status.to_owned(),
            timing_scope: NATIVE_TIMING_SCOPE.to_owned(),
            timing_unit: "ms".to_owned(),
            create_to_first_present_ms: self.create_to_first_present_ms,
            native_input_to_present_ms: summarize_native_latencies(&self.latencies_ms),
            steps: self.step_reports,
            window: self.window_info,
            error: self.error,
        }
    }

    fn update_final_size(&mut self, window: Option<&std::sync::Arc<Window>>) {
        if let Some(window) = window {
            let scale = valid_scale_factor(window.scale_factor());
            let phys = window.inner_size();
            let logical_w = (f64::from(phys.width) / scale).round().max(1.0) as u32;
            let logical_h = (f64::from(phys.height) / scale).round().max(1.0) as u32;
            self.window_info.title = window.title();
            self.window_info.final_size = Some([logical_w, logical_h]);
        }
    }
}

pub fn run_with_smoke<A: App + 'static>(
    app: A,
    flow: SmokeFlow,
) -> Result<SmokeReport, (String, Option<Box<SmokeReport>>)> {
    let session = NativeSmokeSession::new(flow);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let event_loop = EventLoop::<RuntimeEvent>::with_user_event()
            .build()
            .map_err(|error| format!("failed to create native event loop: {error}"))?;
        run_on_event_loop_with_smoke(event_loop, |_| app, session)
            .map_err(|error| format!("native event loop error: {error}"))
    }));
    match outcome {
        Ok(Ok(report)) => {
            if let Some(error) = report.error.clone() {
                Err((error, Some(Box::new(report))))
            } else {
                Ok(report)
            }
        }
        Ok(Err(error)) => Err((error, None)),
        Err(panic_payload) => {
            let message = if let Some(s) = panic_payload.downcast_ref::<&str>() {
                (*s).to_owned()
            } else if let Some(s) = panic_payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "unknown panic".to_owned()
            };
            Err((format!("native smoke runner panicked: {message}"), None))
        }
    }
}

impl<A: App> AmeApplication<A> {
    pub(crate) fn on_smoke_frame_presented(&mut self, event_loop: Option<&ActiveEventLoop>) {
        let Some(smoke) = self.smoke.as_mut() else {
            return;
        };
        if smoke.finished {
            return;
        }
        let now = Instant::now();
        smoke.update_final_size(self.window.as_ref());

        if !smoke.initial_present_seen {
            smoke.initial_present_seen = true;
            let create_ms = now.duration_since(smoke.started_at).as_secs_f64() * 1000.0;
            smoke.create_to_first_present_ms = Some(create_ms);
            if matches!(
                smoke.flow.steps.get(smoke.next_step),
                Some(SmokeStep::Create)
            ) {
                smoke.step_reports.push(SmokeStepReport {
                    index: smoke.next_step,
                    op: "create".to_owned(),
                    status: "ok".to_owned(),
                    dispatch_to_present_ms: Some(create_ms),
                    error: None,
                });
                smoke.next_step += 1;
            }
        } else if let Some((index, dispatch_started)) = smoke.in_flight.take() {
            let latency_ms = now.duration_since(dispatch_started).as_secs_f64() * 1000.0;
            let op_name = smoke
                .flow
                .steps
                .get(index)
                .map_or("unknown", SmokeStep::op_name);
            if smoke
                .flow
                .steps
                .get(index)
                .is_some_and(SmokeStep::is_input_step)
            {
                smoke.latencies_ms.push(latency_ms);
            }
            smoke.step_reports.push(SmokeStepReport {
                index,
                op: op_name.to_owned(),
                status: "ok".to_owned(),
                dispatch_to_present_ms: Some(latency_ms),
                error: None,
            });
            smoke.next_step = index + 1;
        }

        if smoke.next_step >= smoke.flow.steps.len() {
            smoke.finished = true;
            if let Some(event_loop) = event_loop {
                event_loop.exit();
            }
            return;
        }

        if let Some(proxy) = &self.event_loop_proxy {
            let _ = proxy.send_event(RuntimeEvent::SmokeStep);
        } else if let Some(event_loop) = event_loop {
            self.advance_smoke_step(event_loop);
        }
    }

    pub(crate) fn advance_smoke_step(&mut self, event_loop: &ActiveEventLoop) {
        loop {
            let Some(smoke) = self.smoke.as_mut() else {
                return;
            };
            if smoke.finished || smoke.in_flight.is_some() || !smoke.initial_present_seen {
                return;
            }
            let index = smoke.next_step;
            let Some(step) = smoke.flow.steps.get(index).cloned() else {
                smoke.finished = true;
                event_loop.exit();
                return;
            };

            match step {
                SmokeStep::Create => {
                    let create_ms = smoke.create_to_first_present_ms;
                    smoke.step_reports.push(SmokeStepReport {
                        index,
                        op: "create".to_owned(),
                        status: "ok".to_owned(),
                        dispatch_to_present_ms: create_ms,
                        error: None,
                    });
                    smoke.next_step += 1;
                }
                SmokeStep::Focus { focused } => {
                    let Some(window) = self.window.clone() else {
                        smoke.fail("missing primary window during focus step");
                        event_loop.exit();
                        return;
                    };
                    let win_id = window.id();
                    smoke.in_flight = Some((index, Instant::now()));
                    if focused {
                        window.focus_window();
                    }
                    self.window_event(event_loop, win_id, WindowEvent::Focused(focused));
                    window.request_redraw();
                    return;
                }
                SmokeStep::Click { x, y, target } => {
                    let coords = match (x, y, target.as_deref()) {
                        (Some(x), Some(y), _) => Ok((x, y)),
                        (_, _, Some(label)) => self.resolve_smoke_target_center(label),
                        _ => Err("click step requires `x`/`y` or `target`".to_owned()),
                    };
                    let (cx, cy) = match coords {
                        Ok(c) => c,
                        Err(err) => {
                            if let Some(smoke) = self.smoke.as_mut() {
                                smoke.fail(err);
                            }
                            event_loop.exit();
                            return;
                        }
                    };
                    let Some(window) = self.window.clone() else {
                        if let Some(smoke) = self.smoke.as_mut() {
                            smoke.fail("missing primary window during click step");
                        }
                        event_loop.exit();
                        return;
                    };
                    let win_id = window.id();
                    let scale = valid_scale_factor(window.scale_factor());
                    let pos = PhysicalPosition::new(cx * scale, cy * scale);
                    if let Some(smoke) = self.smoke.as_mut() {
                        smoke.in_flight = Some((index, Instant::now()));
                    }
                    self.window_event(
                        event_loop,
                        win_id,
                        WindowEvent::CursorMoved {
                            device_id: DeviceId::dummy(),
                            position: pos,
                        },
                    );
                    self.window_event(
                        event_loop,
                        win_id,
                        WindowEvent::MouseInput {
                            device_id: DeviceId::dummy(),
                            state: ElementState::Pressed,
                            button: MouseButton::Left,
                        },
                    );
                    self.window_event(
                        event_loop,
                        win_id,
                        WindowEvent::MouseInput {
                            device_id: DeviceId::dummy(),
                            state: ElementState::Released,
                            button: MouseButton::Left,
                        },
                    );
                    window.request_redraw();
                    return;
                }
                SmokeStep::Key { key, modifiers } => {
                    let Some(window) = self.window.clone() else {
                        smoke.fail("missing primary window during key step");
                        event_loop.exit();
                        return;
                    };
                    smoke.in_flight = Some((index, Instant::now()));
                    let down = AmeEvent::Key {
                        key: key.clone(),
                        pressed: true,
                        repeat: false,
                        modifiers,
                    };
                    let up = AmeEvent::Key {
                        key,
                        pressed: false,
                        repeat: false,
                        modifiers,
                    };
                    self.dispatch_smoke_ame_event(event_loop, &down);
                    self.dispatch_smoke_ame_event(event_loop, &up);
                    window.request_redraw();
                    return;
                }
                SmokeStep::Resize { width, height } => {
                    let Some(window) = self.window.clone() else {
                        smoke.fail("missing primary window during resize step");
                        event_loop.exit();
                        return;
                    };
                    let win_id = window.id();
                    let scale = valid_scale_factor(window.scale_factor());
                    let phys_w = (f64::from(width) * scale).round().max(1.0) as u32;
                    let phys_h = (f64::from(height) * scale).round().max(1.0) as u32;
                    smoke.in_flight = Some((index, Instant::now()));
                    let _ = window.request_inner_size(LogicalSize::new(width, height));
                    self.window_event(
                        event_loop,
                        win_id,
                        WindowEvent::Resized(PhysicalSize::new(phys_w, phys_h)),
                    );
                    window.request_redraw();
                    return;
                }
                SmokeStep::Close => {
                    let Some(window) = self.window.clone() else {
                        smoke.step_reports.push(SmokeStepReport {
                            index,
                            op: "close".to_owned(),
                            status: "ok".to_owned(),
                            dispatch_to_present_ms: None,
                            error: None,
                        });
                        smoke.next_step += 1;
                        smoke.finished = true;
                        event_loop.exit();
                        return;
                    };
                    let win_id = window.id();
                    smoke.step_reports.push(SmokeStepReport {
                        index,
                        op: "close".to_owned(),
                        status: "ok".to_owned(),
                        dispatch_to_present_ms: None,
                        error: None,
                    });
                    smoke.next_step += 1;
                    smoke.finished = true;
                    self.window_event(event_loop, win_id, WindowEvent::CloseRequested);
                    return;
                }
            }
        }
    }

    fn resolve_smoke_target_center(&self, target: &str) -> Result<(f64, f64), String> {
        let Some(tree) = self.last_view_tree.as_ref() else {
            return Err(format!(
                "cannot resolve target `{target}` before view tree is built"
            ));
        };
        let Some(id) = find_node_by_target(tree, &tree.root, target) else {
            return Err(format!("target `{target}` not found in view tree"));
        };
        self.widgets
            .accessibility_node_center(id)
            .ok_or_else(|| format!("target `{target}` has no painted bounds"))
    }
}

fn find_node_by_target(
    tree: &crate::view::ViewTree,
    node: &ViewNode,
    target: &str,
) -> Option<crate::view::ViewId> {
    let matches = tree.button_action_id(node.id) == Some(target)
        || match &node.kind {
            ViewKind::Button { label, .. } | ViewKind::Checkbox { label, .. } => label == target,
            ViewKind::Text(text)
            | ViewKind::SelectableText(text)
            | ViewKind::Title(text)
            | ViewKind::Caption(text)
            | ViewKind::TextSized { text, .. }
            | ViewKind::TextWeighted { text, .. } => text == target,
            ViewKind::TextField { placeholder, .. } => placeholder == target,
            _ => false,
        };
    if matches {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_node_by_target(tree, child, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_native_latencies_with_p50_p95_max() {
        let summary = summarize_native_latencies(&[12.0, 4.0, 8.0, 20.0]);
        assert_eq!(summary.sample_count, 4);
        assert_eq!(summary.p50_ms, Some(10.0));
        assert_eq!(summary.p95_ms, Some(20.0));
        assert_eq!(summary.max_ms, Some(20.0));

        let empty = summarize_native_latencies(&[]);
        assert_eq!(empty.sample_count, 0);
        assert_eq!(empty.p50_ms, None);
        assert_eq!(empty.p95_ms, None);
        assert_eq!(empty.max_ms, None);
    }

    #[test]
    fn timeout_marks_session_failed_with_unresponsive_message() {
        let flow = SmokeFlow {
            timeout_ms: 250,
            steps: vec![SmokeStep::Create, SmokeStep::Close],
        };
        let mut session = NativeSmokeSession::new(flow);
        session.fail_timeout();
        let report = session.into_report();
        assert_eq!(report.status, "failed");
        assert_eq!(report.timing_scope, NATIVE_TIMING_SCOPE);
        assert!(
            report
                .error
                .as_deref()
                .is_some_and(|e| e.contains("unresponsive timeout after 250ms"))
        );
    }
}
