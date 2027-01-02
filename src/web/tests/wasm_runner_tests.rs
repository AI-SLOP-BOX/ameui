use super::*;

#[test]
fn compile_program_uses_the_shared_pipeline() {
    let source = "app WebProbe { window { title: \"W\" size: 400, 200 min_size: 240, 160 } view { Text(\"hi\") } }";
    // The headless path is target-independent; exercise it on the host.
    let runtime = crate::lang::compile("web_probe.ame", source).expect("compiles");
    assert_eq!(runtime.app_name, "WebProbe");
}

#[test]
fn resize_and_logical_roundtrip_preserve_hidpi_separation() {
    for (dpr, expected) in [
        (1.0, (400, 200)),
        (2.0, (800, 400)),
        (3.0, (1200, 600)),
        (f64::NAN, (400, 200)),
        (0.0, (400, 200)),
    ] {
        let (pw, ph) = physical_size(400, 200, dpr);
        assert_eq!((pw, ph), expected);
        assert_eq!(logical_from_physical(pw, ph, dpr), (400, 200));
    }
}
