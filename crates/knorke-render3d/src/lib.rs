//! GPU 3D renderer of the Knorke Engine (3D-2, ADR 0021): draws the same `knorke-scene3d`
//! scene as the CPU renderer `knorke-render`, on `knorke-gpu`.
//!
//! This step (3D-2 C2) holds the CPU side the shaders mirror: the view uniform with the
//! projection both rasterizers share ([`ViewUniform`]) and the texel pool that carries every
//! texture to the GPU in one buffer, sampled exactly like `Texture::sample` ([`TexelPool`]).
//! The GPU passes follow in C3.
//!
//! Coordinate space: world space of `knorke-scene3d` (x east, y up, z south); the view uniform
//! carries the camera basis, the shader maps world to view space itself.

mod pool;
mod view;

pub use pool::{TexInfo, TexelPool};
pub use view::{ViewUniform, screen_sub, view_uniform};
