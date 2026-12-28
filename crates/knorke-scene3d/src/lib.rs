//! 3D scene data of the Knorke Engine: the render input both 3D renderers read (CPU pixel
//! renderer `knorke-render`, later a GPU renderer). Camera, grid rooms with their quads, sprites,
//! triangle meshes with cached face normals, particles and emitters, backdrop layers, textures and
//! the light model both light paths share ([`light`]) and the look of the final pass ([`look`],
//! [`palette`]).
//!
//! Render input, not simulation state (ADR 0021, "Schnitt 3D-1"): no `Snapshot`; after a replay
//! seek the host builds the scene again. A game copies its map into a [`GridMap`]; the simulation
//! keeps its own model. The crate depends only on `knorke-types` and `knorke-math`.
//!
//! Coordinate space: everything here is in one world space (x east, y up, z south, see
//! [`camera`]); the crate has no space changes.
//!
//! Origin: moved out of `knorke-render` (pixelraum @ 81927d8, same author, MIT OR Apache-2.0).

// `!(x > 0.0)` rejects NaN on purpose (ported pixelraum checks).
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod air;
pub mod anim;
pub mod backdrop;
pub mod blend;
mod block;
pub mod camera;
pub mod crowd;
pub mod curve;
pub mod grid;
pub mod grid_mesh;
pub mod hair;
pub mod hdr;
pub mod ies;
pub mod light;
pub mod look;
pub mod mesh;
pub mod palette;
pub mod particles;
pub mod scene;
pub mod sea;
pub mod sprite;
pub mod swarm;
pub mod terrain;
pub mod texture;
pub mod textures;
pub mod view;

pub use air::{Air, AirLight, AirTables, Clouds};
pub use anim::{anim_frame, quantize_time};
pub use backdrop::{Backdrop, Backdrops, Layer};
pub use camera::{Camera, NearFade};
pub use crowd::{Crowd, Placement, Wind, scatter};
pub use curve::{Curve, Profile, Station};
pub use grid::{Cell, DoorMode, GridHit, GridMap, Part, Quad, Span, Wall};
pub use grid_mesh::GridMesh;
pub use hair::{Comb, HairPoint, HairShow, Hairs};
pub use hdr::{SCENE3D_HDR, read_hdr};
pub use ies::IesProfile;
pub use light::{
    Cone, ConeShape, LightMask, Lights, MAX_CONE, MAX_LIGHTS, Panel, PointLight, Sun, SunBox,
    SunMask, color_scaled, falloff, flickered_strength, frame_color, light_basis, light_point,
    noise, pick_lights, point_base, slope_bias, step_light, sun_box,
};
pub use mesh::{
    Clung, FaceLight, Hard, JointMotion, Mesh, MeshDraw, PRESSES, Pose, Press, SOAKS, Skin, Soak,
    Wet, face_normal,
};
pub use palette::Palette;
pub use particles::{Bubbles, Burst, Emitter, Particle, emit_one};
pub use scene::{Capsule, DrawItem, DrawList, FogBank, MAX_FOGS, Scene3d, SceneGrid, Stain};
pub use sea::{Sea, Shore, Sky, SkyPicture};
pub use sprite::{Sprite, Vertex};
pub use swarm::{Births, Ribbon, RibbonPoint, Swarm};
pub use terrain::{Heights, Terrain};
pub use texture::{Photo, Texture};
pub use textures::{Layers, Textures};
pub use view::{SUB_PIXEL, View, project_sub};
