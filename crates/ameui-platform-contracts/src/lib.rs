//! Pure window, display, and input policy contracts for AmeUI.
//!
//! These modules hold platform policy state and validation that depend only on
//! `std`, keeping headless tests and tools free of OS windowing dependencies.

pub mod aspect_ratio;
pub mod cursor_visibility;
pub mod window_buttons;
pub mod resize_increments;
pub mod titlebar_action;
pub mod window_shadow;
pub mod font_scale;
pub mod text_aa;
pub mod refresh_rate;
pub mod hdr_output;
pub mod wide_gamut;
pub mod window_backdrop;
pub mod window_tabbing;
pub mod window_placement;
pub mod window_ownership;
pub mod skip_taskbar;
