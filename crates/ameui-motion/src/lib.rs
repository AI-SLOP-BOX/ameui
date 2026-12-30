//! Pure spring, easing, and 2D physics motion primitives for AmeUI.

pub mod easing_curves;
#[cfg(feature = "morph-fx")]
pub mod morph_shell;
pub mod motion;
pub mod physics_2d;
pub mod spring_retarget;
pub mod spring_solver;
pub mod tactile;
