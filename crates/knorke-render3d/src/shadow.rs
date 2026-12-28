//! The shadow maps on the GPU (3D-3 C2 sun, C3 point lights), GPU-free parts: the views as the
//! shadow programs and the lookup read them, and billboard casters turned towards a light.
//!
//! The map mirrors the CPU's (`knorke-lighting` `shadow.rs`): an orthographic view of the
//! casters, depth = distance along the sun direction from the box origin
//! ([`knorke_scene3d::light::sun_box`], the same box both light paths build), linear in `R32F`,
//! the nearest caster per texel. A surface looks it up with one `Load` at the texel its world
//! point falls into and is in shadow if it lies deeper than the stored depth plus the sloped
//! bias. Soft shadows (C4) look up the CPU's stepped 3x3 pattern (`soft_shadow`) the same way.
//! See-through casters (alpha < 1, C4) write their depth only on the texels of a Bayer pattern
//! ([`sun_anchor`], [`face_anchor`]), as the CPU's `stipple_keeps`.
//!
//! A point light has six 90 degree cube faces ([`face_rows`], the CPU's `cube_views`), depth =
//! distance along the face's axis, side by side in one row of the cube atlas per light. The
//! surface pushes its point about one texel along its normal before the lookup (the CPU's
//! `light_at_impl`). One with a cone has a single map as wide as the cone ([`cone_rows`]) in one
//! cell of the atlas. A billboard looks up on its axis (`billboard_point_shadow`).

use knorke_math::{Vec3, Vec3Ext};
use knorke_scene3d::light::{ConeShape, SunBox, light_basis, stipple_origin};
use knorke_scene3d::sprite::{SPRITE_FLIP_X, Sprite};

use crate::grid_chunks::GridQuad;

/// The box as `float4` rows: (origin, half), (right, near), (up, far), (depth axis, 0). The
/// vertex uniform of the shadow programs (half 0: a cube face, [`face_rows`]); the light table
/// takes the first three.
pub type SunRows = [[f32; 4]; 4];

/// The rows of `b`.
pub fn sun_rows(b: &SunBox) -> SunRows {
    let row = |v: Vec3, w: f32| [v.x, v.y, v.z, w];
    [
        row(b.origin, b.half),
        row(b.right, b.near),
        row(b.up, b.far),
        row(b.fwd, 0.0),
    ]
}

/// Cube face `face` (order +x -x +y -y +z -z, the CPU's `cube_face`) of a point light at `pos`:
/// (eye, 0), (right, 0), (up, 0), (depth axis, 0) with the CPU's `cube_views` axes.
pub fn face_rows(pos: Vec3, face: usize) -> SunRows {
    let mut fwd = [0.0; 3];
    fwd[face / 2] = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
    let fwd = Vec3::new(fwd[0], fwd[1], fwd[2]);
    let (right, up) = light_basis(fwd);
    let row = |v: Vec3| [v.x, v.y, v.z, 0.0];
    [row(pos), row(right), row(up), row(fwd)]
}

/// The one map of a light at `pos` with the cone `s`, as a cube face: its axes are scaled, so
/// the cone's edge comes to lie where a face's 45 degrees do.
pub fn cone_rows(pos: Vec3, s: &ConeShape) -> SunRows {
    let row = |v: Vec3| [v.x, v.y, v.z, 0.0];
    [row(pos), row(s.right), row(s.up), row(s.axis)]
}

/// The fragment uniform of the shadow programs: x plus a texel's column and y minus its row
/// (texture texels), mod 4, give its place in the Bayer pattern of see-through casters
/// as the CPU's `stipple_keeps(.., ox + px, oy - py)`. `(ox, oy)`: the pattern origin, `(vx, vy)`:
/// where the map's viewport starts in its texture.
fn anchor(ox: i64, oy: i64, vx: u32, vy: u32) -> [i32; 4] {
    let x = (ox - vx as i64).rem_euclid(4) as i32;
    let y = (oy + vy as i64).rem_euclid(4) as i32;
    [x, y, 0, 0]
}

/// The stipple anchor of the sun map of `b` with `res` texels a side (the CPU's `pattern_origin`).
pub fn sun_anchor(b: &SunBox, res: u32) -> [i32; 4] {
    sun_anchor_at(b, res, [0, 0])
}

/// The same for a map whose texel (0, 0) is `at` of its texture.
pub(crate) fn sun_anchor_at(b: &SunBox, res: u32, at: [u32; 2]) -> [i32; 4] {
    let (ox, oy) = stipple_origin(b.origin, b.right, b.up, b.half, res as usize);
    anchor(ox, oy, at[0], at[1])
}

/// The stipple anchor of a cube face whose texel (0, 0) is (`x`, `y`) of the atlas: the CPU
/// anchors the pattern at each face's texel (0, 0).
pub fn face_anchor(x: u32, y: u32) -> [i32; 4] {
    anchor(0, 0, x, y)
}

/// The caster of billboard sprite `s` for a light in direction `to` from it (against the sun's
/// direction, or towards a point light): the upright quad turned about the vertical axis towards
/// the light, as the CPU's `draw_billboard` builds it (corners bottom left, bottom right, top
/// right, top left), with the sprite's alpha as caster alpha in place of the light. Texture id and coordinates unresolved: the grid shadow program applies
/// animation frame and scroll (a scrolling face repeats), as the CPU's caster does with
/// `resolve_texture`.
pub fn billboard_caster(s: &Sprite, to: Vec3) -> GridQuad {
    let h = Vec3::new(to.x, 0.0, to.z);
    // sun straight down: any fixed facing
    let n = if h.length() > 1e-6 {
        h.normalized()
    } else {
        Vec3::new(0.0, 0.0, 1.0)
    };
    let right = Vec3::new(n.z, 0.0, -n.x) * (s.width * 0.5);
    let up = Vec3::new(0.0, s.height, 0.0);
    let (u0, u1) = if s.flags & SPRITE_FLIP_X != 0 {
        (1.0, 0.0)
    } else {
        (0.0, 1.0)
    };
    let b = s.position;
    let corner = |p: Vec3, u: f32| [p.x, p.y, p.z, u];
    [
        corner(b - right, u0),
        corner(b + right, u1),
        corner(b + right + up, u1),
        corner(b - right + up, u0),
        [1.0, 1.0, 0.0, 0.0],
        [s.alpha, f32::from_bits(s.texture as u32), 0.0, 0.0],
        [0.0; 4],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_scene3d::light::{Sun, sun_box};
    use knorke_scene3d::sprite::SPRITE_BILLBOARD;

    #[test]
    fn billboard_faces_the_sun() {
        let s = Sprite {
            position: Vec3::new(1.0, 0.0, 2.0),
            width: 1.0,
            height: 2.0,
            texture: 3,
            flags: SPRITE_BILLBOARD,
            yaw: 0.0,
            light: 1.0,
            tag: 0,
            alpha: 1.0,
            blend: 0,
        };
        // sun from +x: the quad spans z, faces +x
        let q = billboard_caster(&s, Vec3::new(1.0, 1.0, 0.0));
        assert_eq!(q[0][..3], [1.0, 0.0, 2.5]);
        assert_eq!(q[2][..3], [1.0, 2.0, 1.5]);
        assert_eq!((q[0][3], q[1][3]), (0.0, 1.0));
        assert_eq!(q[5][1].to_bits(), 3);
        // straight down: the fixed facing, no NaN
        let q = billboard_caster(&s, Vec3::new(0.0, 1.0, 0.0));
        assert!(q.iter().flatten().all(|v| !v.is_nan()));
    }

    #[test]
    fn faces_are_the_cube_views() {
        let pos = Vec3::new(1.0, 2.0, 3.0);
        let r = face_rows(pos, 1);
        assert_eq!(r[0], [1.0, 2.0, 3.0, 0.0], "half 0: a cube face");
        assert_eq!(r[3][..3], [-1.0, 0.0, 0.0]);
        // up and down take the z reference
        let r = face_rows(pos, 2);
        assert_eq!(r[3][..3], [0.0, 1.0, 0.0]);
        assert!(
            r[1][..3]
                .iter()
                .chain(&r[2][..3])
                .all(|v| v.abs() == 1.0 || *v == 0.0)
        );
    }

    #[test]
    fn anchors_place_texels_in_the_pattern() {
        // a face's texel (0, 0) is the pattern's (0, 0): column plus x and y minus row, mod 4
        let [x, y, ..] = face_anchor(6, 6);
        assert_eq!(((6 + x) % 4, (y - 6).rem_euclid(4)), (0, 0));
        assert_eq!(face_anchor(0, 0), [0; 4]);
        let sun = Sun {
            dir: Vec3::new(0.5, -0.45, 1.0),
            color: knorke_math::Srgba8::WHITE,
            strength: 1.0,
            shadows: true,
            ..Default::default()
        };
        let b = sun_box(&sun, Vec3::new(4.5, 1.6, 8.5), 8.0, 512, 0.0, 2.0).unwrap();
        let (ox, oy) = stipple_origin(b.origin, b.right, b.up, b.half, 512);
        let [x, y, ..] = sun_anchor(&b, 512);
        assert_eq!((x as i64, y as i64), (ox.rem_euclid(4), oy.rem_euclid(4)));
    }

    #[test]
    fn rows_carry_the_box() {
        let sun = Sun {
            dir: Vec3::new(0.5, -0.45, 1.0),
            color: knorke_math::Srgba8::WHITE,
            strength: 1.0,
            shadows: true,
            ..Default::default()
        };
        let b = sun_box(&sun, Vec3::new(4.5, 1.6, 8.5), 8.0, 512, 0.0, 2.0).unwrap();
        let r = sun_rows(&b);
        assert_eq!(r[0], [b.origin.x, b.origin.y, b.origin.z, 8.0]);
        assert_eq!((r[1][3], r[2][3]), (b.near, b.far));
        assert_eq!(r[3][..3], [b.fwd.x, b.fwd.y, b.fwd.z]);
        assert!(b.near < b.far);
    }
}
