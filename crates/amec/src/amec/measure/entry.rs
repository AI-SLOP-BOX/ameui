use super::*;

pub(crate) fn run(
    path: String,
    source: String,
    runtime: AmeRuntime,
    compile_ms: f64,
    arguments: Vec<String>,
) -> Result<(), String> {
    theme_override::run_with_theme_override(path, source, runtime, compile_ms, arguments, run_inner)
}
