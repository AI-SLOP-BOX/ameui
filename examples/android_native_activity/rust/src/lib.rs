#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(android_app: ame_ui::app::AndroidApp) {
    let program = match ame_ui::lang::compile("main.ame", include_str!("main.ame")) {
        Ok(program) => program,
        Err(error) => panic!("starter Ame program failed to compile: {error}"),
    };

    if let Err(error) = program.run_android(android_app) {
        panic!("Ame Android runtime failed: {error}");
    }
}
