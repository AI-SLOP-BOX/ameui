#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android_app: ame_ui::app::AndroidApp) {
    let edition = match ame_ui::lang::parse_edition_manifest(
        "ame.toml",
        include_str!("../../ame.toml"),
    ) {
        Ok(edition) => edition,
        Err(error) => panic!("starter Ame manifest failed to parse: {error}"),
    };
    let program = match ame_ui::lang::compile_with_edition(
        "main.ame",
        include_str!("main.ame"),
        edition,
    ) {
        Ok(program) => program,
        Err(error) => panic!("starter Ame program failed to compile: {error}"),
    };

    if let Err(error) = program.run_android(android_app) {
        panic!("Ame Android runtime failed: {error}");
    }
}
