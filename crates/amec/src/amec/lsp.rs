/// `amec lsp [--stdio]` — editor-agnostic Language Server Protocol over stdio.
pub(super) fn run(args: Vec<String>) -> Result<(), String> {
    for arg in &args {
        match arg.as_str() {
            "--stdio" => {}
            "--help" | "-h" => {
                println!("usage: amec lsp [--stdio]");
                return Ok(());
            }
            other => return Err(format!("unexpected lsp argument `{other}`")),
        }
    }
    ame_ui::lsp_server::run_stdio().map_err(|error| format!("lsp stdio error: {error}"))
}
