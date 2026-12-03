//! Depth-aware CPU liquid and fog composition for the pixel 3D renderer.
//! Pixel renderer coordinates (X east, Y up, Z south) map to liquid coordinates
//! as (X, -Z, Y). The host supplies the same view as it rendered with.

use knorke_lighting::optics::{OpticalMaterial, Optics, Transport};
use knorke_math::{At, IVec3, LinearRgba, Srgba8, Vec3, det};
use knorke_physics::liquid::Liquid;
use knorke_render::{Renderer, camera::View};
use knorke_types::{Diagnostic, DiagnosticCode};

/// Render configuration for an optional liquid/fog pass.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Upper bound on volume samples per pixel. Zero disables surface tracing.
    pub samples: u16,
    /// Radius used for airborne droplets. Zero disables droplet shading.
    pub drop_radius: f32,
    /// Maximum ray distance, also used to shade fog against the sky.
    pub distance: f32,
    /// Atmospheric extinction per world unit. Zero means clear air.
    pub fog_extinction: f32,
    /// Linear fog in-scattered radiance.
    pub fog: LinearRgba,
    /// Linear colour reflected from the environment.
    pub reflection: LinearRgba,
    /// Linear ambient light scattered in the liquid.
    pub scatter: LinearRgba,
    /// Liquid optical switches.
    pub optics: Optics,
    /// Refraction, absorption and scattering of the liquid (`knorke_lighting::optics`).
    pub optical: OpticalMaterial,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            samples: 64,
            drop_radius: 0.0,
            distance: 80.0,
            fog_extinction: 0.0,
            fog: LinearRgba::rgb(0.55, 0.63, 0.72),
            reflection: LinearRgba::rgb(0.32, 0.47, 0.64),
            scatter: LinearRgba::rgb(0.10, 0.33, 0.42),
            optics: Optics::default(),
            optical: OpticalMaterial::WATER,
        }
    }
}

const INVALID_FRAME: DiagnosticCode = DiagnosticCode::new("knorke.integration.liquid3_frame");

fn liquid_space(v: Vec3) -> Vec3 {
    Vec3::new(v.x, -v.z, v.y)
}
fn render_space(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.z, -v.y)
}

fn span(liquid: &Liquid, origin: Vec3, dir: Vec3, start: f32, end: f32) -> Option<(f32, f32)> {
    let frame = liquid.frame();
    let lo = frame.corner(At::new(IVec3::ZERO)).value;
    let step = frame.cell_size;
    let [x, y, z] = liquid.size();
    let hi = lo + Vec3::new(x as f32 * step.x, y as f32 * step.y, z as f32 * step.z);
    let (mut enter, mut exit) = (start, end);
    for (p, d, min, max) in [
        (origin.x, dir.x, lo.x, hi.x),
        (origin.y, dir.y, lo.y, hi.y),
        (origin.z, dir.z, lo.z, hi.z),
    ] {
        if d.abs() < 1.0e-8 {
            if p < min || p >= max {
                return None;
            }
        } else {
            let a = (min - p) / d;
            let b = (max - p) / d;
            enter = det::max(enter, det::min(a, b));
            exit = det::min(exit, det::max(a, b));
        }
    }
    (enter < exit).then_some((enter, exit))
}

fn read(frame: &[u8], index: usize) -> LinearRgba {
    let rgba = &frame[index * 4..][..4];
    Srgba8::new(rgba[0], rgba[1], rgba[2], rgba[3]).to_linear()
}

fn refracted_index(
    view: &View,
    size: [usize; 2],
    depth: &[f32],
    point: Vec3,
    ray: Vec3,
    path: f32,
) -> Option<usize> {
    let [width, height] = size;
    let pixel = view.to_view(render_space(point + ray * path));
    if pixel.z <= view.near {
        return None;
    }
    let x = view.cx + view.focal * pixel.x / pixel.z;
    let y = view.cy - view.focal * pixel.y / pixel.z;
    if !(0.0..width as f32).contains(&x) || !(0.0..height as f32).contains(&y) {
        return None;
    }
    let index = y as usize * width + x as usize;
    (depth[index] > view.to_view(render_space(point)).z).then_some(index)
}

/// Composes the finished renderer frame into a separate host-owned RGBA buffer.
/// Opaque scene depth limits all liquid rays. Refraction samples the opaque
/// image at the estimated ray exit. Reflection uses an environment colour.
/// Fog is homogeneous. The host can resolve caustic occlusion using the
/// physics crate's world-space surface queries and projected caustic estimate.
pub fn compose(
    renderer: &Renderer,
    view: &View,
    size: [usize; 2],
    liquid: Option<&Liquid>,
    options: Options,
    output: &mut [u8],
) -> Result<(), Diagnostic> {
    let [width, height] = size;
    let rgba = renderer.rgba();
    let depth = renderer.depth();
    if width.checked_mul(height) != Some(depth.len())
        || depth.len().checked_mul(4) != Some(rgba.len())
        || output.len() != rgba.len()
        || !options.distance.is_finite()
        || options.distance <= 0.0
        || !options.drop_radius.is_finite()
        || options.drop_radius < 0.0
        || !options.fog_extinction.is_finite()
        || options.fog_extinction < 0.0
    {
        return Err(Diagnostic::error(
            INVALID_FRAME,
            "knorke.integration: invalid 3D liquid frame",
        ));
    }
    output.copy_from_slice(rgba);
    let liquid = liquid.filter(|_| options.samples != 0 || options.drop_radius > 0.0);
    if liquid.is_none() && options.fog_extinction == 0.0 {
        return Ok(());
    }
    let eye = liquid_space(view.eye);
    for (i, &depth_at_pixel) in depth.iter().enumerate() {
        let camera_ray = view.ray(i % width, i / width);
        let forward = camera_ray.dot(view.forward);
        if !forward.is_finite() || forward <= 0.0 {
            continue;
        }
        let opaque_distance = det::min(depth_at_pixel / forward, options.distance);
        let ray = liquid_space(camera_ray);
        let mut stop = opaque_distance;
        let mut color = read(rgba, i).rgb_vec3();
        let drop = liquid
            .filter(|_| options.drop_radius > 0.0)
            .and_then(|liquid| {
                let radius = options.drop_radius;
                liquid
                    .parcels()
                    .iter()
                    .filter_map(|drop| {
                        let offset = drop.position - eye;
                        let centre = offset.dot(ray);
                        let lateral = offset - ray * centre;
                        let square = radius * radius - lateral.length_squared();
                        if square <= 0.0 {
                            return None;
                        }
                        let half_path = square.sqrt();
                        let distance = centre - half_path;
                        (view.near / forward..opaque_distance)
                            .contains(&distance)
                            .then(|| {
                                (
                                    distance,
                                    (eye + ray * distance - drop.position) * (1.0 / radius),
                                    2.0 * half_path,
                                )
                            })
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            });
        let liquid_limit = drop.map_or(opaque_distance, |(distance, _, _)| distance);
        if let Some(liquid) = liquid
            && options.samples != 0
            && let Some((start, end)) = span(liquid, eye, ray, view.near / forward, liquid_limit)
        {
            let stride = (end - start) / f32::from(options.samples);
            for sample in 0..options.samples {
                let distance = start + (f32::from(sample) + 0.5) * stride;
                let point = eye + ray * distance;
                if let Some(normal) = liquid.surface_normal(At::new(point)) {
                    let optical = options.optical;
                    let interface = optical.interface(ray, normal, options.optics);
                    let mut path = stride;
                    if let Some(transmission) = interface.transmission {
                        let limit = opaque_distance - distance;
                        for sample in 1..options.samples {
                            let t = f32::from(sample) * stride;
                            if t >= limit || !liquid.contains(At::new(point + transmission * t)) {
                                break;
                            }
                            path += stride;
                        }
                        if let Some(index) =
                            refracted_index(view, size, depth, point, transmission, path)
                        {
                            color = read(rgba, index).rgb_vec3();
                        }
                    }
                    color = optical.transport(path, options.optics).shade(
                        interface,
                        options.reflection.rgb_vec3(),
                        color,
                        options.scatter.rgb_vec3(),
                    );
                    stop = distance;
                    break;
                }
            }
        }
        if stop == opaque_distance
            && let (Some(_), Some((distance, normal, path))) = (liquid, drop)
        {
            let optical = options.optical;
            let interface = optical.interface(ray, normal, options.optics);
            let point = eye + ray * distance;
            if let Some(transmission) = interface.transmission
                && let Some(index) = refracted_index(view, size, depth, point, transmission, path)
            {
                color = read(rgba, index).rgb_vec3();
            }
            color = optical.transport(path, options.optics).shade(
                interface,
                options.reflection.rgb_vec3(),
                color,
                options.scatter.rgb_vec3(),
            );
            stop = distance;
        }
        if options.fog_extinction > 0.0 {
            color = Transport::fog(options.fog_extinction * stop)
                .through(color, options.fog.rgb_vec3());
        } else if stop == opaque_distance {
            continue;
        }
        let pixel = LinearRgba::from_vec3(color).to_srgba8();
        output[i * 4..][..3].copy_from_slice(&[pixel.r, pixel.g, pixel.b]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_math::{GridFrame3, Voxel};

    fn voxel(x: i32, y: i32, z: i32) -> At<Voxel, IVec3> {
        At::new(IVec3::new(x, y, z))
    }
    use knorke_physics::liquid::{Material, Options as LiquidOptions, Parcel};
    use knorke_render::{Camera, Texture, Vertex};

    #[test]
    fn frame_composes_liquid_and_fog_with_independent_switches() {
        let mut renderer = Renderer::new(1, 1).unwrap();
        let camera = Camera {
            position: Vec3::new(0.5, 0.5, 0.5),
            ..Camera::default()
        };
        renderer.begin(&camera);
        renderer.end();
        let view = View::new(&camera, 1, 1, 0.0);
        let mut liquid = Liquid::new(
            GridFrame3::cube(Vec3::ZERO, 1.0),
            [1, 1, 1],
            [false],
            Material::WATER,
            LiquidOptions::default(),
        )
        .unwrap();
        liquid.pour(voxel(0, 0, 0), 1.0).unwrap();
        let mut out = [0; 4];
        compose(
            &renderer,
            &view,
            [1, 1],
            Some(&liquid),
            Options {
                samples: 0,
                ..Options::default()
            },
            &mut out,
        )
        .unwrap();
        assert_eq!(&out, renderer.rgba());
        compose(
            &renderer,
            &view,
            [1, 1],
            Some(&liquid),
            Options::default(),
            &mut out,
        )
        .unwrap();
        assert_ne!(&out[..3], &renderer.rgba()[..3]);
        let fog = LinearRgba::rgb(0.8, 0.1, 0.2);
        compose(
            &renderer,
            &view,
            [1, 1],
            None,
            Options {
                fog,
                fog_extinction: 2.0,
                ..Options::default()
            },
            &mut out,
        )
        .unwrap();
        let rgb = fog.to_srgba8();
        assert_eq!(out[..3], [rgb.r, rgb.g, rgb.b]);
    }

    #[test]
    fn opaque_depth_hides_airborne_drops() {
        let mut renderer = Renderer::new(1, 1).unwrap();
        let camera = Camera {
            position: Vec3::new(0.5, 0.5, 0.5),
            ..Camera::default()
        };
        let view = View::new(&camera, 1, 1, 0.0);
        let mut liquid = Liquid::new(
            GridFrame3::cube(Vec3::new(0.0, 0.0, 0.0), 1.0),
            [1, 1, 1],
            [false],
            Material::WATER,
            LiquidOptions::default(),
        )
        .unwrap()
        .with_parcel_capacity(1);
        liquid
            .emit(Parcel {
                position: Vec3::new(0.5, 0.65, 0.5),
                velocity: Vec3::ZERO,
                volume: 0.01,
            })
            .unwrap();
        let options = Options {
            samples: 0,
            drop_radius: 0.1,
            ..Options::default()
        };
        let mut out = [0; 4];
        renderer.begin(&camera);
        renderer.end();
        compose(&renderer, &view, [1, 1], Some(&liquid), options, &mut out).unwrap();
        assert_ne!(&out[..3], &renderer.rgba()[..3]);
        let vertex = |x, y| Vertex {
            x,
            y,
            z: -0.25,
            ..Vertex::default()
        };
        let texture =
            renderer.add_texture(Texture::from_rgba(1, 1, &[200, 190, 160, 255]).unwrap());
        renderer.begin(&camera);
        renderer.draw_triangles(
            &[vertex(-1.0, -1.0), vertex(2.0, -1.0), vertex(0.5, 2.0)],
            texture,
            1.0,
            false,
        );
        renderer.end();
        assert!(renderer.depth()[0].is_finite());
        compose(&renderer, &view, [1, 1], Some(&liquid), options, &mut out).unwrap();
        assert_eq!(&out, renderer.rgba());
    }
}
