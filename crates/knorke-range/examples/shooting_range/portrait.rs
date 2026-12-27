//! Material details for the playground figure. Work on the loaded copy so
//! the original skin and the material shared by the eyes are untouched.
use knorke_assets::{Image, Mesh, Surface};
use knorke_math::det;

pub(crate) fn finish_face(mesh: &mut Mesh) {
    let Some(body) = mesh
        .parts
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case("koerper"))
    else {
        return;
    };
    let Surface::Texture { uv, image } = &mut body.surface else {
        return;
    };
    // The head is rotated in this atlas. Check both brow landmarks before
    // using these coordinates on a different outfit or a replacement rig.
    if (image.width, image.height) != (2048, 2048)
        || ![-1., 1.].into_iter().all(|side| {
            body.positions
                .iter()
                .zip(uv.iter())
                .any(|(&[x, y, z], &[u, v])| {
                    (side * x - 0.025).abs() < 0.002
                        && (y - 1.707).abs() < 0.002
                        && z > 0.14
                        && (u * 2048. - 1679.).abs() < 6.
                        && (v * 2048. - (1058. - side * 50.)).abs() < 6.
                })
        })
    {
        return;
    }
    brows(image);
    for part in &mut mesh.parts {
        if part.name.eq_ignore_ascii_case("mund")
            && let Surface::Colors(colors) = &mut part.surface
        {
            for (rgba, point) in colors.iter_mut().zip(&mut part.positions) {
                let [_, y, z] = *point;
                // Keep the upper rim of the teeth inside the cheek even
                // when the nose wings lift and the jaw opens together.
                if rgba[0] > 0.6 {
                    point[2] -= 0.004 * ((y - 1.633) / 0.007).clamp(0., 1.);
                }
                // Approximate occlusion by the lips. The lower teeth sit in
                // deeper shade; leave a warmer rim at the front of the tongue.
                let front = ((z - 0.09) / 0.055).clamp(0., 1.);
                let upper = ((y - 1.630) / 0.008).clamp(0., 1.);
                let light = if rgba[0] > 0.6 {
                    0.09 + front * (0.23 + 0.39 * upper)
                } else {
                    0.12 + 0.98 * front
                };
                rgba[0] *= light;
                rgba[1] *= light * 0.82;
                rgba[2] *= light * 0.63;
            }
        }
    }
}

// Tint the skin directly so the full brow follows the existing morphs.
// Each arch is soft at the inner corner and tapers towards the temple.
fn brows(image: &mut Image) {
    for side in [-1, 1] {
        for along in 0..106 {
            let row = (1058 + side * (23 + along)) as usize;
            let t = along as f32 / 106.;
            let arch = 1683. - 14. * det::sin(t * 2.35) + 10. * t * t * t * t * t;
            let width = 5.8 - 4.9 * t * t;
            let density = det::min(t * 8., 1.) * det::min((1. - t) * 6., 1.);
            for col in 1658..1692 {
                let d = (col as f32 - arch) / width;
                if d.abs() >= 1. {
                    continue;
                }
                let pixel = 4 * (row * image.width as usize + col);
                let rgb = &mut image.rgba[pixel..pixel + 3];
                // Preserve painted hair on a revised skin.
                if rgb[0] < 145 {
                    continue;
                }
                let strand = det::sin(along as f32 * 2.45 + d * (2. + t * 7.));
                let alpha = density * (0.84 + 0.10 * strand) * (1. - d * d).sqrt();
                for (value, tone) in rgb.iter_mut().zip([51., 29., 24.]) {
                    *value = (f32::from(*value) * (1. - alpha) + tone * alpha).round() as u8;
                }
            }
        }
    }
}
