#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android_app: ame_ui::app::AndroidApp) {
    let program = match ame_ui::lang::compile_with_edition(
        "main.ame",
        include_str!("main.ame"),
        ame_ui::lang::AmeEdition::Edition2026,
    ) {
        Ok(program) => program,
        Err(error) => panic!("starter Ame program failed to compile: {error}"),
    };

    if let Err(error) = program.run_android(android_app) {
        panic!("Ame Android runtime failed: {error}");
    }
}
