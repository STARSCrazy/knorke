//! The passes of a frame and their data: uniform blocks, binding layouts, buffers and atlases on
//! the CPU side; the GPU stages themselves come with the `gpu` feature.

pub mod atlas;
pub mod binding_layout;
pub mod composite;
pub mod gpu_light;
pub mod lighting;
pub mod medium_draw;
pub mod medium_map;
pub mod medium_stage;
pub mod occluder_raster;
pub mod occlusion;
pub mod pass_plan;
pub mod ring_light;
pub mod rows;
pub mod shadow;
pub mod surface_geometry;
pub mod zone_pass;
