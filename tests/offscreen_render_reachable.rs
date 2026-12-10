//! Public reachability proof for `offscreen_cache::render`: an EXTERNAL crate
//! can construct the GPU bake bridge, name its public types, and query the
//! pure would_hit decision — the capability is no longer trapped inside its
//! own module's unit tests. (Real GPU bake is verified in that module.)

use ame_ui::offscreen_cache::SubtreeKey;
use ame_ui::offscreen_cache::render::{BakeError, OffscreenRenderer};

#[test]
fn external_host_can_construct_and_query_offscreen_renderer() {
    let renderer = OffscreenRenderer::new(1024 * 1024);
    assert_eq!(renderer.max_bytes(), 1024 * 1024);
    let key = SubtreeKey::new("scope", &[b"a", b"b"]);
    assert!(
        !renderer.would_hit(&key),
        "fresh renderer has no baked subtree"
    );
    let _able_to_name_error: Option<BakeError> = None;
}

#[test]
fn begin_frame_advances_and_is_observable() {
    let mut renderer = OffscreenRenderer::new(4096);
    let f0 = renderer.begin_frame();
    let f1 = renderer.begin_frame();
    assert!(f1 > f0, "frame counter advances on a real renderer");
    assert_eq!(renderer.current_frame(), f1);
}
