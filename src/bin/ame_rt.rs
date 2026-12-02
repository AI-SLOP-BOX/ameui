fn main() {
    let mut args = std::env::args().skip(1);
    let Some(path) = args.next() else {
        eprintln!("usage: ame-rt <app.amec | app.ame>");
        std::process::exit(2);
    };
    let result = if path.ends_with(".amec") {
        std::fs::read(&path)
            .map_err(|e| format!("{path}: {e}"))
            .and_then(|blob| ame_ui::lang::run_amec_blob(&blob))
    } else {
        ame_ui::lang::compile_file(std::path::Path::new(&path))
            .map_err(|e| e.to_string())
            .and_then(|rt| rt.run().map_err(|e| format!("{e}")))
    };
    if let Err(err) = result {
        eprintln!("ame-rt: {err}");
        std::process::exit(1);
    }
}
