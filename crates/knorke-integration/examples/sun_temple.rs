//! The Sun Temple in this engine: pictures from the places its published pictures were taken at, to
//! hold side by side. How the scene becomes `temple.glb` is written in `docs/3d/unreal/vergleich.md`.
//!
//! `cargo run --release -p knorke-integration --features gpu,pixel,sdl-build-static --example sun_temple -- <folder with temple.glb and sky.hdr> <output folder> [traced]`
//!
//! `traced` adds the picture of the path tracer, which says what the light should do.
//!
//! The scene: Unreal Engine Sun Temple, Open Research Content Archive (ORCA), Epic Games 2017,
//! CC BY-NC-SA 4.0. It is not part of this repository.

// a tool: it says how long a frame took
#![allow(clippy::disallowed_methods)]

use std::path::Path;

use knorke_assets::{AssetId, Mesh as Model, MeshPart};
use knorke_exec::Rayon;
use knorke_gpu::sys::gpu::{
    SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT, SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
};
use knorke_gpu::test_support::{half_to_f32, read_texture, texture, vulkan_device_with_packs};
use knorke_gpu::{CommandBuffer, Gpu, LiveCounter};
use knorke_math::{LinearRgba, Srgba8, Vec3, linear_to_srgb};
use knorke_post::color::tonemap_aces;
use knorke_render::path::{PathOptions, PathTracer};
use knorke_render3d::{
    AmbientOcclusion, Bounce, Frame3d, Glow, Options3d, Photos, Places, Probe, Renderer3d, Sky,
    SkyPicture, Still, Stills, Surface,
};
use knorke_scene3d::light::{PointLight, Sun};
use knorke_scene3d::mesh::{Mesh, MeshDraw};
use knorke_scene3d::{Camera, DrawItem, DrawList, Photo, Scene3d, Texture, Vertex, View, read_hdr};
use knorke_types::Seed;

/// The size of the published pictures.
const SIZE: (u32, u32) = (1200, 643);
/// Fire: the fire bowls and the oil lamps.
const LAMPS: [Vec3; 12] = [
    Vec3::new(7.46, 3.99, 18.08),
    Vec3::new(2.41, 1.99, 28.53),
    Vec3::new(2.07, 3.99, -7.76),
    Vec3::new(-7.15, 1.99, 43.25),
    Vec3::new(7.89, 3.98, -2.14),
    Vec3::new(-1.46, 2.0, 70.89),
    Vec3::new(1.67, 2.0, 70.89),
    Vec3::new(0.03, 1.22, 31.56),
    Vec3::new(0.03, 0.97, 58.01),
    Vec3::new(-2.09, 2.0, 50.8),
    Vec3::new(-8.02, 3.98, -2.06),
    Vec3::new(7.19, 1.99, 43.25),
];

/// How much brighter than its picture the glow is; the scene's own file says 1000 for a renderer in other units.
const EMBERS: f32 = 3.0;
/// Where the published pictures were taken, worked out from what they show: the eye, then yaw, pitch
/// and the vertical angle of view.
const PLACES: [(Vec3, [f32; 3]); 4] = [
    (Vec3::new(-3.10, 8.55, -8.19), [2.771, -0.061, 54.0]),
    (Vec3::new(-0.07, 1.89, 36.84), [0.002, 0.189, 57.1]),
    (
        Vec3::new(0.03, 4.21, 52.29),
        [std::f32::consts::PI, -0.216, 61.2],
    ),
    (Vec3::new(-0.01, 4.16, 8.59), [0.002, 0.302, 63.2]),
];

type Failed = Box<dyn std::error::Error>;

fn said(d: knorke_types::Diagnostic) -> Failed {
    d.message.into()
}

fn picture(image: &knorke_assets::Image, kind: Photo) -> Texture {
    Texture::from_rgba(image.width as usize, image.height as usize, &image.rgba)
        .expect("a decoded picture")
        .as_photo(kind)
}

fn add(scene: &mut Scene3d, list: &mut DrawList, part: &MeshPart) {
    let knorke_assets::Surface::Texture { uv, image } = &part.surface else {
        return;
    };
    let normals = part.normals.as_deref().unwrap_or_default();
    let corner = |&i: &u32| {
        let ([x, y, z], [u, v]) = (part.positions[i as usize], uv[i as usize]);
        Vertex { x, y, z, u, v }
    };
    // the engine's front faces turn the other way than a file's
    let turned = part.indices.as_chunks::<3>().0.iter();
    let turned: Vec<u32> = turned.flat_map(|&[a, b, c]| [a, c, b]).collect();
    let corners: Vec<Vertex> = turned.iter().map(corner).collect();
    let mesh = Mesh::new(&corners).with_vertex_normals(
        turned
            .iter()
            .map(|&i| {
                let [x, y, z] = normals[i as usize];
                Vec3::new(x, y, z)
            })
            .collect(),
    );
    let texture = scene.textures.add(picture(image, Photo::Color));
    scene.textures.set_surface(
        texture,
        Some(Surface {
            roughness: part.maps.roughness,
            metallic: part.maps.metallic,
            ..Surface::default()
        }),
    );
    if let Some(map) = &part.maps.reflection {
        let map = scene.textures.add(picture(map, Photo::Data));
        scene.textures.set_surface_map(texture, Some(map));
    }
    if let Some(glow) = &part.maps.glow {
        let glow = Glow {
            map: Some(scene.textures.add(picture(glow, Photo::Color))),
            strength: EMBERS * part.maps.glow_strength,
        };
        scene.textures.set_glow(texture, Some(glow));
    }
    if let Some(relief) = &part.relief {
        let map = scene.textures.add(picture(&relief.image, Photo::Normal));
        scene.textures.set_relief(texture, Some((map, 1)));
    }
    let mesh = scene.meshes.insert(mesh);
    let leaves = part.name.ends_with("2S");
    list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, !leaves)));
}

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, rest @ ..] = &args[..] else {
        return Err("usage: <folder with temple.glb and sky.hdr> <output folder> [traced]".into());
    };
    let traced = rest.iter().any(|a| a == "traced");
    let (from, to) = (Path::new(from), Path::new(to));
    std::fs::create_dir_all(to)?;

    let model = Model::from_glb(
        &std::fs::read(from.join("temple.glb"))?,
        &AssetId::parse("temple").map_err(said)?,
    )
    .map_err(said)?;
    let (mut scene, mut list) = (Scene3d::default(), DrawList::default());
    for part in &model.parts {
        add(&mut scene, &mut list, part);
    }
    let sky = read_hdr(&std::fs::read(from.join("sky.hdr"))?).map_err(said)?;
    let sky = scene.textures.add(sky);
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(0.848, -0.14, 0.51),
        color: Srgba8::from_rgb_u32(0xff_f1_e4),
        strength: 3.0,
        shadows: true,
        ..Sun::default()
    });
    for pos in LAMPS {
        scene.lights.create(PointLight {
            pos,
            color: Srgba8::from_rgb_u32(0xff_a9_62),
            strength: 2.5,
            radius: 20.0,
            bulb: Some(0.25),
            shadows: true,
            ..PointLight::default()
        });
    }

    let (device, packs) =
        vulkan_device_with_packs().ok_or("no Vulkan device or no shader packs")?;
    let counter = LiveCounter::new();
    let gpu = Gpu::new(&device, &counter);
    let mut renderer = Renderer3d::new(gpu, packs.clone()).map_err(said)?;
    let mut stills = Stills::new(gpu, packs).map_err(said)?;
    let options = Options3d {
        lighting: true,
        open_light: true,
        texture_lod: true,
        shadow_res: 4096,
        shadow_half: 90.0,
        shadow_levels: 5,
        penumbra: Some(0.53),
        point_shadow_res: 512,
        ambient_occlusion: Some(AmbientOcclusion {
            radius: 1.0,
            ambient_only: true,
            thickness: 0.3,
            ..AmbientOcclusion::default()
        }),
        contact_shadows: Some(0.2),
        bounce: Some(Bounce::default()),
        reflections: true,
        photos: Some(Photos::default()),
        probe: Some(Probe {
            room: None,
            strength: 1.0,
        }),
        sky: Some(Sky {
            picture: Some(SkyPicture {
                texture: sky,
                turn: 0.0,
                brightness: 8.0,
            }),
            ..Sky::default()
        }),
        ..Options3d::default()
    };
    let still = Still {
        samples: 32,
        ..Still::default()
    };
    let target = texture(
        gpu,
        SIZE,
        SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
        SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
        None,
    );
    let pool = Rayon::global();
    for (k, (position, [yaw, pitch, fov_y])) in PLACES.into_iter().enumerate() {
        let camera = Camera {
            position,
            yaw,
            pitch,
            fov_y,
            near: 0.1,
            ..Camera::default()
        };
        let view = View::new(&camera, SIZE.0 as usize, SIZE.1 as usize, 0.0);
        let frame = Frame3d {
            scene: &scene,
            list: &list,
            view,
            time: 0.0,
            options,
            palette: None,
        };
        let around = Places {
            lo: view.eye - Vec3::new(9.0, 2.0, 9.0),
            hi: view.eye + Vec3::new(9.0, 6.0, 9.0),
            count: [5, 3, 5],
        };
        let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(said)?;
        renderer.take_probe(&mut cmd, &frame, 256).map_err(said)?;
        cmd.submit_and_wait().map_err(said)?;
        loop {
            let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(said)?;
            let done = renderer
                .take_light(&mut cmd, &frame, &around, 4)
                .map_err(said)?;
            cmd.submit_and_wait().map_err(said)?;
            if done {
                break;
            }
        }
        stills.begin(SIZE.0, SIZE.1).map_err(said)?;
        let start = std::time::Instant::now();
        // the first few fill what is kept from frame to frame
        for n in 0..still.samples + 8 {
            let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(said)?;
            let k = n.saturating_sub(8);
            let frame = Frame3d {
                view: still.view(k, &view),
                time: 2.0 + f64::from(n) / 60.0,
                ..frame
            };
            let to = stills.picture().map_err(said)?;
            renderer.prepare(&frame, to).map_err(said)?;
            renderer.record(&mut cmd, to).map_err(said)?;
            if n >= 8 {
                stills.add(&mut cmd).map_err(said)?;
            }
            cmd.submit_and_wait().map_err(said)?;
        }
        println!(
            "{:.1} ms a frame",
            start.elapsed().as_secs_f32() * 1e3 / (still.samples + 8) as f32
        );
        let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(said)?;
        stills.mean(&mut cmd, target.texture_ref()).map_err(said)?;
        cmd.submit_and_wait().map_err(said)?;
        let hdr = read_texture(gpu, target.texture_ref());
        let part = |b: &[u8], k: usize| half_to_f32(u16::from_le_bytes([b[2 * k], b[2 * k + 1]]));
        let linear = hdr.as_chunks::<8>().0.iter();
        save(
            &to.join(format!("{}.png", k + 1)),
            linear.map(|p| [0, 1, 2].map(|k| part(p, k))),
        )?;
        if traced {
            let mut out = vec![LinearRgba::BLACK; (SIZE.0 * SIZE.1) as usize];
            let how = PathOptions {
                samples: 64,
                bounces: 6,
                around: Some([
                    LinearRgba::new(0.35, 0.5, 0.8, 1.0),
                    LinearRgba::new(0.6, 0.6, 0.6, 1.0),
                    LinearRgba::new(0.2, 0.2, 0.2, 1.0),
                ]),
            };
            PathTracer::new(&scene, &list, 0.0).trace(
                &view,
                SIZE.0 as usize,
                &how,
                Seed(1),
                &pool,
                &mut out,
            );
            save(
                &to.join(format!("{}_traced.png", k + 1)),
                out.iter().map(|c| [c.r, c.g, c.b]),
            )?;
        }
    }
    Ok(())
}

/// Writes linear light as a film shows it.
fn save(path: &Path, linear: impl Iterator<Item = [f32; 3]>) -> Result<(), Failed> {
    let code = |v: f32| (linear_to_srgb(tonemap_aces(v)).clamp(0.0, 1.0) * 255.0).round() as u8;
    let rgb: Vec<u8> = linear.flat_map(|c| c.map(code)).collect();
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, SIZE.0, SIZE.1);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&rgb)?;
    println!("{}", path.display());
    Ok(())
}
