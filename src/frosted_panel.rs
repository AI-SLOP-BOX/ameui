//! REQ-539 — theme-aware frosted-glass Surface (`FrostedPanel`).
//!
//! A single, unified [`FrostedSpec`] folds the five visual contributions of a
//! frosted panel — backdrop blur, translucent fill, corner radius, border and
//! top highlight — into **one** [`SurfaceSpec`]. The five values are fields of
//! one resolved value, never a stack of overlapping surfaces: stacking them
//! would double-draw corners/shadows and let the blur layer's rect leak past the
//! fill layer's rounded clip.
//!
//! The pure decision slice lives here; mounting is done by
//! [`crate::view::View::frosted`], which composes the already-supported
//! `backdrop_blur` capture pass with the resolved translucent fill, border,
//! specular highlight and shadow. The `.ame` modifier `.frosted(blur: …,
//! alpha: …, radius: …, border: …, highlight: …)` lowers to the same mount.
//! Hosts that cannot do backdrop blur or translucency still call
//! [`FrostedSpec::fallback`] / [`FrostedSpec::resolve_for`] for an opaque,
//! readable surface instead of rejecting the view tree.
//!
//! The radial pointer-following specular highlight is wired in the card
//! renderer (`widgets/render/stacks/card.rs`) for translucent `CardStyled`
//! surfaces using `WidgetRenderer::pointer_position`.

use crate::oklch::contrast_ratio;

/// Minimum WCAG AA contrast ratio required between a surface's fill and its
/// text/icon color. The unfrosted fallback guarantees at least this much.
pub const MIN_READABLE_CONTRAST: f64 = 4.5;

/// Upper bounds used when sanitizing caller input. The blur cap mirrors the
/// REQ-273 `backdrop_blur` marker's accepted `1..=128` radius range.
const MAX_BLUR: f32 = 128.0;
const MAX_RADIUS: f32 = 256.0;
const MAX_BORDER: f32 = 16.0;

/// Lowest fill alpha that still yields a mountable surface. A fully
/// transparent panel is not readable, so bad input is lifted to this floor.
const MIN_FILL_ALPHA: f32 = 0.1;

/// Finite-safe clamp of a length-like value into `0..=max`. Non-finite input
/// collapses to `0` so no NaN/infinity can reach a paint call site.
fn finite_len(v: f32, max: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, max)
    } else {
        0.0
    }
}

/// Finite-safe clamp of an alpha/strength-like value into `0..=1`.
fn finite_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Finite-safe fill alpha. Non-finite values default to opaque (the safe,
/// readable choice) rather than transparent, and a floor keeps the surface
/// mountable even when a caller asks for alpha `0`.
fn finite_alpha(v: f32) -> f32 {
    let a = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        1.0
    };
    a.max(MIN_FILL_ALPHA)
}

/// The theme treatment used to resolve a frosted surface.
///
/// The three-way split keeps the high-contrast case distinct from plain dark:
/// high contrast forces an opaque fill, a heavier border and a pure
/// black-on-white text pair rather than merely reusing the dark palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrostedTheme {
    Light,
    Dark,
    HighContrast,
}

impl FrostedTheme {
    /// Map a `(is_dark, high_contrast)` pair onto the three treatments. This is
    /// the bridge a host uses when it has a `Theme` plus an accessibility flag;
    /// wiring those two sources together is left to the host.
    pub const fn from_flags(is_dark: bool, high_contrast: bool) -> Self {
        if high_contrast {
            Self::HighContrast
        } else if is_dark {
            Self::Dark
        } else {
            Self::Light
        }
    }
}

/// A packed, finite-safe sRGBA color. Channels are clamped to `0..=1` by the
/// constructors in this module; `a == 1.0` means opaque.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Rgba {
    /// Build an sRGBA color. Values outside `0..=1` clamp; non-finite channels
    /// become `0` (alpha becomes `0` too, i.e. fully transparent).
    pub fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: finite_unit(r),
            g: finite_unit(g),
            b: finite_unit(b),
            a: finite_unit(a),
        }
    }

    /// The opaque RGB triple consumed by [`crate::oklch::contrast_ratio`].
    /// Alpha is intentionally excluded: contrast is measured on the base
    /// color, which is what the fallback path renders once it is opaque.
    pub fn rgb(self) -> [f32; 3] {
        [self.r, self.g, self.b]
    }

    /// Converts this color to [`vello::peniko::Color`] after finite-safe clamping.
    pub fn to_peniko(self) -> vello::peniko::Color {
        vello::peniko::Color::from_rgba8(
            (finite_unit(self.r) * 255.0).round() as u8,
            (finite_unit(self.g) * 255.0).round() as u8,
            (finite_unit(self.b) * 255.0).round() as u8,
            (finite_unit(self.a) * 255.0).round() as u8,
        )
    }
}

impl From<Rgba> for vello::peniko::Color {
    fn from(color: Rgba) -> Self {
        color.to_peniko()
    }
}

/// Border stroke of the surface. `width == 0` means "no stroke".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    pub width: f32,
    pub color: Rgba,
}

/// Top-edge specular line of the surface. `strength == 0` means "no highlight".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Highlight {
    pub strength: f32,
    pub color: Rgba,
}

/// Unified, theme-agnostic frosted-panel configuration.
///
/// All five visual contributions live in this one value so callers configure a
/// surface in one place instead of composing a blur view, a fill view, a border
/// view and a highlight view by hand. [`Self::resolve`] folds them into exactly
/// one [`SurfaceSpec`]; [`Self::fallback`] does the same for render paths that
/// cannot honor the frosted effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrostedSpec {
    /// Backdrop blur radius in logical pixels (`0..=128`).
    pub blur: f32,
    /// Alpha of the translucent fill (`0..=1`).
    pub alpha: f32,
    /// Corner radius in logical pixels (`0..=256`).
    pub radius: f32,
    /// Border stroke width in logical pixels (`0..=16`).
    pub border: f32,
    /// Top highlight strength (`0..=1`).
    pub highlight: f32,
}

impl Default for FrostedSpec {
    fn default() -> Self {
        Self::new(18.0, 0.72, 12.0, 1.0, 0.45)
    }
}

impl FrostedSpec {
    /// Construct a config directly. Every field is sanitized on resolve, so
    /// out-of-range or non-finite inputs are safe here.
    pub const fn new(blur: f32, alpha: f32, radius: f32, border: f32, highlight: f32) -> Self {
        Self {
            blur,
            alpha,
            radius,
            border,
            highlight,
        }
    }

    /// Fold the five contributions into **one** theme-specific surface spec.
    ///
    /// Assumes the render path supports backdrop blur and translucency. Use
    /// [`Self::fallback`] / [`Self::resolve_for`] when it does not. This is a
    /// pure function: it allocates nothing and never mutates shared state.
    pub fn resolve(self, theme: FrostedTheme) -> SurfaceSpec {
        let blur = finite_len(self.blur, MAX_BLUR);
        let radius = finite_len(self.radius, MAX_RADIUS);
        let border_w = finite_len(self.border, MAX_BORDER);
        let alpha = finite_alpha(self.alpha);
        let highlight = finite_unit(self.highlight);

        match theme {
            FrostedTheme::Light => SurfaceSpec {
                blur,
                fill: Rgba::new(1.0, 1.0, 1.0, alpha),
                radius,
                border: Border {
                    width: border_w.max(0.5),
                    color: Rgba::new(0.78, 0.80, 0.84, 1.0),
                },
                highlight: Highlight {
                    strength: highlight,
                    color: Rgba::new(1.0, 1.0, 1.0, 1.0),
                },
                text: Rgba::new(0.06, 0.07, 0.09, 1.0),
                theme,
                is_fallback: false,
            },
            FrostedTheme::Dark => SurfaceSpec {
                blur,
                fill: Rgba::new(0.13, 0.13, 0.15, alpha),
                radius,
                border: Border {
                    width: border_w.max(0.5),
                    color: Rgba::new(0.34, 0.35, 0.38, 1.0),
                },
                highlight: Highlight {
                    strength: highlight,
                    color: Rgba::new(1.0, 1.0, 1.0, 1.0),
                },
                text: Rgba::new(0.94, 0.94, 0.96, 1.0),
                theme,
                is_fallback: false,
            },
            FrostedTheme::HighContrast => SurfaceSpec {
                blur,
                // High contrast never relies on compositing a translucent
                // layer over unknown content behind the panel.
                fill: Rgba::new(1.0, 1.0, 1.0, 1.0),
                radius,
                border: Border {
                    width: (border_w * 2.0).clamp(2.0, MAX_BORDER),
                    color: Rgba::new(0.0, 0.0, 0.0, 1.0),
                },
                highlight: Highlight {
                    strength: highlight,
                    color: Rgba::new(1.0, 1.0, 1.0, 1.0),
                },
                text: Rgba::new(0.0, 0.0, 0.0, 1.0),
                theme,
                is_fallback: false,
            },
        }
    }

    /// Safe fallback for a render path that cannot do backdrop blur or
    /// translucency.
    ///
    /// Returns a single, always-mountable opaque surface: no blur, no alpha,
    /// and a fill/text pair whose WCAG contrast is at least
    /// [`MIN_READABLE_CONTRAST`]. It deliberately returns a valid spec rather
    /// than `Option::None` / `Result::Err`, so an unsupported effect never
    /// cascades into invalidating the enclosing view tree.
    pub fn fallback(self, theme: FrostedTheme) -> SurfaceSpec {
        let radius = finite_len(self.radius, MAX_RADIUS);
        let border_w = finite_len(self.border, MAX_BORDER);

        let (fill_rgb, text_rgb, border_rgb) = match theme {
            FrostedTheme::Light => ([0.98, 0.98, 0.99], [0.06, 0.07, 0.09], [0.55, 0.56, 0.60]),
            FrostedTheme::Dark => ([0.08, 0.08, 0.09], [0.94, 0.94, 0.96], [0.45, 0.46, 0.50]),
            FrostedTheme::HighContrast => ([1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]),
        };

        SurfaceSpec {
            blur: 0.0,
            fill: Rgba::new(fill_rgb[0], fill_rgb[1], fill_rgb[2], 1.0),
            radius,
            border: Border {
                width: border_w.max(1.0),
                color: Rgba::new(border_rgb[0], border_rgb[1], border_rgb[2], 1.0),
            },
            // Decorative highlight is dropped on the safe path; the panel is
            // defined by its opaque fill and readable border alone.
            highlight: Highlight {
                strength: 0.0,
                color: Rgba::new(1.0, 1.0, 1.0, 0.0),
            },
            text: Rgba::new(text_rgb[0], text_rgb[1], text_rgb[2], 1.0),
            theme,
            is_fallback: true,
        }
    }

    /// Resolve with explicit `effects_available` and `reduced_transparency`
    /// flags. Either branch returns a tree-mountable [`SurfaceSpec`].
    pub fn resolve_for_with_accessibility(
        self,
        theme: FrostedTheme,
        effects_available: bool,
        reduced_transparency: bool,
    ) -> SurfaceSpec {
        if effects_available && !reduced_transparency {
            self.resolve(theme)
        } else {
            self.fallback(theme)
        }
    }

    /// Single entry point for hosts: pick the frosted spec when the effect is
    /// supported and reduced transparency is not requested, and the opaque
    /// fallback otherwise. Either branch returns a tree-mountable
    /// [`SurfaceSpec`].
    pub fn resolve_for(self, theme: FrostedTheme, effects_available: bool) -> SurfaceSpec {
        self.resolve_for_with_accessibility(
            theme,
            effects_available,
            crate::system_appearance::prefers_reduced_transparency(),
        )
    }
}

/// One fully-resolved frosted surface. All five visual contributions are
/// fields here, which is what makes the "single spec" guarantee structural
/// rather than a convention.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceSpec {
    /// Backdrop blur radius (`0` on the fallback path).
    pub blur: f32,
    /// Translucent fill color (`a == 1.0` on the fallback path).
    pub fill: Rgba,
    /// Corner radius shared by fill, border and highlight so edges align.
    pub radius: f32,
    /// Border stroke.
    pub border: Border,
    /// Top highlight.
    pub highlight: Highlight,
    /// Text/icon color the fill is paired with.
    pub text: Rgba,
    /// Treatment used to resolve this spec.
    pub theme: FrostedTheme,
    /// `true` when produced by [`FrostedSpec::fallback`].
    pub is_fallback: bool,
}

impl SurfaceSpec {
    /// The resolved surface as a layer list. It is always exactly one element:
    /// blur, fill, border and highlight are properties of that single layer,
    /// not separate draw calls with their own (misaligned) rounded clips.
    ///
    /// Exposed as an array so a pin can assert the count at runtime.
    pub fn layers(&self) -> [&SurfaceSpec; 1] {
        [self]
    }

    /// Structural and readability validity for mounting into a view tree.
    ///
    /// A spec is mountable when its geometry is finite/non-negative, its fill
    /// has a usable alpha, and the fill/text pair clears the contrast floor.
    /// Both `resolve` and `fallback` are designed to always satisfy this.
    pub fn is_tree_valid(self) -> bool {
        let geometry_ok = self.blur.is_finite()
            && self.blur >= 0.0
            && self.radius.is_finite()
            && self.radius >= 0.0
            && self.border.width.is_finite()
            && self.border.width >= 0.0;
        let fill_ok = self.fill.a > 0.0 && self.fill.a <= 1.0;
        let readable = self.text.a > 0.0
            && contrast_ratio(self.fill.rgb(), self.text.rgb()) >= MIN_READABLE_CONTRAST;
        geometry_ok && fill_ok && readable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: FrostedSpec = FrostedSpec::new(18.0, 0.62, 14.0, 1.2, 0.55);
    const THEMES: [FrostedTheme; 3] = [
        FrostedTheme::Light,
        FrostedTheme::Dark,
        FrostedTheme::HighContrast,
    ];

    /// PIN (REQ-539): the unified config resolves to exactly one surface spec,
    /// and that one spec carries *all five* contributions (blur, translucent
    /// fill, radius, border, highlight) plus the theme tag. A design that
    /// stacked a blur surface + fill surface + border surface + highlight
    /// surface would fail the `layers().len() == 1` assertion.
    #[test]
    fn unified_config_resolves_to_a_single_surface_spec() {
        for theme in THEMES {
            let spec = CONFIG.resolve(theme);

            let layers = spec.layers();
            assert_eq!(layers.len(), 1, "resolve must emit exactly one surface");
            let only = layers[0];
            assert_eq!(only, &spec, "the single layer *is* the resolved spec");

            // All five contributions survive the fold into that one spec.
            assert!(only.blur > 0.0, "backdrop blur missing for {theme:?}");
            assert!(
                only.fill.a > 0.0 && only.fill.a <= 1.0,
                "translucent fill alpha missing for {theme:?}"
            );
            assert!(only.radius > 0.0, "corner radius missing for {theme:?}");
            assert!(only.border.width > 0.0, "border missing for {theme:?}");
            assert!(
                only.highlight.strength > 0.0,
                "highlight missing for {theme:?}"
            );
            assert_eq!(only.theme, theme, "theme tag must be propagated");
            assert!(!only.is_fallback, "resolve is not the fallback path");

            // Pure/deterministic: resolving again gives the identical spec.
            assert_eq!(CONFIG.resolve(theme), spec);
            assert!(spec.is_tree_valid(), "resolved spec must be mountable");
        }
    }

    /// PIN (REQ-539): the three theme treatments are genuinely distinct — a
    /// `resolve` that ignored `theme` fails here. High contrast is opaque with
    /// a heavier border and a pure black-on-white pair.
    #[test]
    fn resolve_is_theme_aware() {
        let light = CONFIG.resolve(FrostedTheme::Light);
        let dark = CONFIG.resolve(FrostedTheme::Dark);
        let hc = CONFIG.resolve(FrostedTheme::HighContrast);

        assert_ne!(
            light.fill.rgb(),
            dark.fill.rgb(),
            "light/dark fills must differ"
        );
        assert!(light.fill.a <= 1.0 && dark.fill.a <= 1.0);
        assert_eq!(hc.fill.a, 1.0, "high contrast must be opaque");
        assert_eq!(hc.fill.rgb(), [1.0, 1.0, 1.0]);
        assert_eq!(hc.text.rgb(), [0.0, 0.0, 0.0]);
        assert!(
            hc.border.width >= light.border.width,
            "high contrast border must be at least as heavy as light"
        );
        assert_eq!(FrostedTheme::from_flags(false, false), FrostedTheme::Light);
        assert_eq!(FrostedTheme::from_flags(true, false), FrostedTheme::Dark);
        assert_eq!(
            FrostedTheme::from_flags(true, true),
            FrostedTheme::HighContrast
        );
    }

    /// PIN (REQ-539): the fallback yields a readable opaque surface instead of
    /// invalidating the tree. It is opaque, blur-free, marks itself as the
    /// fallback, clears the contrast floor, and reports as tree-mountable.
    #[test]
    fn fallback_is_opaque_readable_and_never_invalidates_tree() {
        for theme in THEMES {
            let spec = CONFIG.fallback(theme);

            assert!(spec.is_fallback, "fallback must be tagged");
            assert_eq!(spec.fill.a, 1.0, "fallback fill must be fully opaque");
            assert_eq!(spec.blur, 0.0, "fallback must not require backdrop blur");
            assert_eq!(spec.layers().len(), 1, "fallback is still one surface");

            let ratio = contrast_ratio(spec.fill.rgb(), spec.text.rgb());
            assert!(
                ratio >= MIN_READABLE_CONTRAST,
                "fallback text contrast too low for {theme:?}: {ratio}"
            );
            assert!(
                spec.is_tree_valid(),
                "fallback must remain mountable (no tree invalidation) for {theme:?}"
            );
        }
    }

    /// PIN (REQ-539): the host-facing switch never returns an invalid tree
    /// node — the unsupported-effect branch substitutes the readable fallback
    /// rather than propagating an error.
    #[test]
    fn resolve_for_toggles_effects_without_invalidating() {
        for theme in THEMES {
            let frosted = CONFIG.resolve_for(theme, true);
            let plain = CONFIG.resolve_for(theme, false);

            assert!(!frosted.is_fallback);
            assert!(plain.is_fallback);
            assert_eq!(frosted, CONFIG.resolve(theme));
            assert_eq!(plain, CONFIG.fallback(theme));
            assert!(frosted.is_tree_valid());
            assert!(plain.is_tree_valid());
        }
    }

    #[test]
    fn resolve_for_with_accessibility_forces_opaque_fallback() {
        for theme in THEMES {
            let frosted = CONFIG.resolve_for_with_accessibility(theme, true, false);
            let reduced = CONFIG.resolve_for_with_accessibility(theme, true, true);
            let unavailable = CONFIG.resolve_for_with_accessibility(theme, false, true);

            assert!(!frosted.is_fallback);
            assert_eq!(frosted, CONFIG.resolve(theme));
            assert!(reduced.is_fallback);
            assert_eq!(reduced, CONFIG.fallback(theme));
            assert_eq!(reduced.fill.a, 1.0);
            assert_eq!(reduced.blur, 0.0);
            assert_eq!(unavailable, CONFIG.fallback(theme));
            assert!(reduced.is_tree_valid());
        }
    }

    /// PIN (REQ-539): hostile input (NaN/infinity/negative/oversized) is
    /// sanitized to finite bounds and still produces a mountable spec on both
    /// the frosted and fallback paths.
    #[test]
    fn non_finite_configs_stay_finite_and_valid() {
        let hostile = FrostedSpec::new(f32::NAN, f32::INFINITY, -4.0, f32::NAN, f32::NEG_INFINITY);
        for theme in THEMES {
            let spec = hostile.resolve(theme);
            assert!(spec.blur.is_finite() && spec.blur >= 0.0);
            assert!(spec.radius.is_finite() && spec.radius == 0.0);
            assert!(spec.border.width.is_finite() && spec.border.width >= 0.0);
            assert!(spec.highlight.strength.is_finite());
            assert!(spec.fill.a.is_finite());
            assert!(spec.is_tree_valid());

            let clamped = FrostedSpec::new(9999.0, 9.0, 9999.0, 9999.0, -1.0);
            let spec = clamped.resolve(theme);
            assert_eq!(spec.blur, MAX_BLUR);
            assert_eq!(spec.radius, MAX_RADIUS);
            assert_eq!(spec.border.width, MAX_BORDER);
            assert_eq!(spec.fill.a, 1.0);
            assert_eq!(spec.highlight.strength, 0.0);
            assert!(clamped.fallback(theme).is_tree_valid());
        }
    }
}
