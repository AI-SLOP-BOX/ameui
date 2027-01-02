//! Pure window, display, and input policy contracts for AmeUI.
//!
//! These modules hold platform policy state and validation that depend only on
//! `std`, keeping headless tests and tools free of OS windowing dependencies.
//!
//! Modules are grouped into domain subdirectories and re-exported at the crate
//! root, so `ameui_platform_contracts::<module>` paths are unchanged.

mod display;
mod input;
mod media;
mod mobile;
mod network;
mod system;
mod window;

pub use display::*;
pub use input::*;
pub use media::*;
pub use mobile::*;
pub use network::*;
pub use system::*;
pub use window::*;
