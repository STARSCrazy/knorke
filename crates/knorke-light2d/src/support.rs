//! Helpers the scene and the stages share: projection, triangulation, light and material math,
//! buffer codecs, mask placement, pattern occluders and the debug checks with their warnings.

pub mod codec;
pub mod debug_check;
pub mod frame_warnings;
pub mod light_mask;
pub mod light_math;
pub mod material;
pub mod pattern_occluders;
pub mod projection {
    //! World to scene-pixel projection: [`knorke_math::Projection`], shared with `knorke-post`.
    pub use knorke_math::{Projection, ProjectionError};
}
pub mod triangulate;
