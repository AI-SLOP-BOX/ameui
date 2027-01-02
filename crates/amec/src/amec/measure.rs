#[path = "measure/helpers.rs"]
pub(super) mod measure_helpers;
#[path = "measure/source_spans.rs"]
pub(super) mod source_spans;
use super::usage;
use ame_ui::lang::AmeRuntime;
use frame::{MeasureFrameRequest, measure_frame};
use measure_helpers::*;
use std::path::PathBuf;
#[path = "measure/args.rs"]
mod measure_args;
use measure_args::{MeasureArgs, parse_measure_args};
#[path = "measure/entry.rs"]
mod entry;
pub(super) use entry::run;
#[path = "measure/run_inner.rs"]
mod run_inner;
pub(super) use run_inner::run_inner;
#[path = "measure/tail.rs"]
mod measure_tail;
pub(crate) use measure_tail::*;
#[path = "measure/assertions.rs"]
mod assertions;
#[path = "measure/canvas_images.rs"]
pub(crate) mod canvas_images;
#[path = "measure/focus_order.rs"]
mod focus_order;
#[path = "measure/frame.rs"]
mod frame;
#[path = "measure/host_app_probe.rs"]
mod host_app_probe;
pub(crate) use host_app_probe::run_host_app_probe;
#[path = "measure/benchmark_samples.rs"]
mod benchmark_samples;
#[path = "measure/interactions.rs"]
mod interactions;
#[path = "measure/min_width.rs"]
pub(crate) mod min_width;
use benchmark_samples::{collect_interaction_benchmark_samples, parse_click_point};
#[path = "measure/quality_audits.rs"]
pub(crate) mod quality_audits;
#[path = "measure/scenario.rs"]
mod scenario;
#[path = "measure/summary.rs"]
mod summary;
#[path = "measure/theme_override.rs"]
mod theme_override;
pub(crate) use quality_audits::QualityAuditOptions;
#[cfg(test)]
#[path = "measure/tests.rs"]
mod tests;
