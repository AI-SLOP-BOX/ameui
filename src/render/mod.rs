//! `render` domain modules, re-exported from the crate root.

pub mod alpha_mask;
pub mod atlas_packer;
pub mod bezier_path;
#[doc(hidden)]
pub mod blue_noise;
pub mod camera_2d;
pub mod compute_fx;
pub mod dirty_region;
pub mod external_texture;
pub mod gpu_profile;
pub mod hdr_integration;
pub mod liquid_glass;
pub mod metaball;
pub mod offscreen_cache;
pub(crate) mod parley_raster;
pub mod path_morph;
pub mod perspective;
pub mod ping_pong;
pub mod render_memory;
pub mod sdf;
pub mod shader_effect;
pub mod shaping_cache;
pub mod tile_cache;
pub mod vector_pdf;
pub mod wgsl_check;
pub mod wgsl_noise;
