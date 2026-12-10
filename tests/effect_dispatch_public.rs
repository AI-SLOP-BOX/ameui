//! Public reachability proof for the paint-effect dispatch: an EXTERNAL crate
//! (this integration test) can request liquid-glass / path-morph effects via
//! `ameui::widgets::effect_dispatch` and see real Vello scene ops emitted.
//!
//! This is the "no dead capability" bar from DESIGN.md: a module with 11 pins
//! is not enough — a host must actually be able to call it.

use ame_ui::effect_dispatch::{EffectAdapter, PathMorphPaint, ViewPaintEffect, paint_effect};
use ame_ui::widgets::glass_paint::GlassPaint;
use vello::Scene;

fn stripes(width: u32, height: u32) -> Vec<u8> {
    let mut px = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let i = ((y * width + x) * 4) as usize;
            px[i] = if (x / 4) % 2 == 0 { 230 } else { 40 };
            px[i + 1] = (255 * y / height.max(1)) as u8;
            px[i + 2] = 90;
            px[i + 3] = 255;
        }
    }
    px
}

#[test]
fn external_host_can_paint_glass_and_path_morph() {
    let effects = [
        ViewPaintEffect::LiquidGlass(GlassPaint::new(stripes(32, 32), 32, 32)),
        ViewPaintEffect::PathMorph(PathMorphPaint::new(
            "M 0 0 L 24 0",
            "M 0 0 L 48 0 L 48 48",
            0.5,
        )),
    ];
    assert_eq!(effects[0].adapter(), EffectAdapter::Glass);
    assert_eq!(effects[1].adapter(), EffectAdapter::PathMorph);

    let bounds = vello::kurbo::Rect::new(8.0, 8.0, 72.0, 72.0);
    for effect in &effects {
        let mut scene = Scene::new();
        assert_eq!(scene.encoding().draw_tags.len(), 0);
        paint_effect(&mut scene, bounds, effect);
        assert!(
            !scene.encoding().draw_tags.is_empty(),
            "{} emitted no scene ops from an external caller",
            effect.kind_name()
        );
    }
}
