//! The Sun Temple in this engine: pictures from the places its published pictures were taken at, to
//! hold side by side. How the scene becomes `temple.glb` is written in `docs/3d/unreal/vergleich.md`.
//!
//! `cargo run --release -p knorke-integration --features gpu,pixel,sdl-build-static --example sun_temple -- <folder with temple.glb, sky.hdr, dome.hdr and hall.hdr> <output folder> [own] [traced]`
//!
//! `own` lights the scene by its sun, lamps and sky alone and leaves the light all around to the engine, in place of
//! the pictures of it in the package. `traced` adds the picture of the path tracer, which says what the light should do.
//!
//! The scene: Unreal Engine Sun Temple, Open Research Content Archive (ORCA), Epic Games 2017,
//! CC BY-NC-SA 4.0. It is not part of this repository.

// a tool: it says how long a frame took
#![allow(clippy::disallowed_methods)]

use std::f32::consts::{FRAC_PI_2, PI};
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
    AmbientOcclusion, Frame3d, Glow, Options3d, Photos, Places, Probe, Renderer3d, Sky, SkyPicture,
    Still, Stills, Surface,
};
use knorke_scene3d::light::{PointLight, Sun};
use knorke_scene3d::mesh::{Mesh, MeshDraw};
use knorke_scene3d::{Camera, DrawItem, DrawList, Photo, Scene3d, Texture, Vertex, View, read_hdr};
use knorke_types::{Parallel, Seed};

/// The size of the published pictures.
const SIZE: (u32, u32) = (1200, 643);
/// The lamps of the fire bowls and the oil lamps.
const LAMPS: [Vec3; 12] = [
    Vec3::new(-3.1, 3.99, 7.85), // not in the package, plain to see in picture 1
    Vec3::new(7.46, 3.99, 18.08),
    Vec3::new(2.41, 1.99, 28.53),
    Vec3::new(2.07, 3.99, -7.76),
    Vec3::new(-7.15, 1.99, 43.25),
    Vec3::new(7.89, 3.98, -2.14),
    Vec3::new(-1.46, 2.0, 70.89),
    Vec3::new(1.67, 2.0, 70.89),
    Vec3::new(0.03, 1.22, 31.56),
    Vec3::new(-2.09, 2.0, 50.8),
    Vec3::new(-8.02, 3.98, -2.06),
    Vec3::new(7.19, 1.99, 43.25),
];
/// The one in the middle of the corridor, which is redder.
const RED_LAMP: Vec3 = Vec3::new(0.03, 0.97, 58.01);
/// How far above the bowl a lamp hangs, from where floor and wall mirror it.
const FLAME: Vec3 = Vec3::new(0.0, 0.6, 0.0);

// How strong each light is: what of each, drawn alone, adds up to the published pictures.
const SUN: f32 = 0.87;
const LAMP: f32 = 1.0;
const EMBERS: f32 = 150.0;
/// The leaves shine by themselves in the published pictures, which the change log of the package calls a mistake.
const LEAVES: f32 = 1.9;
/// The sky, and the light all around from its own picture: under the dome, then in the hall.
const SKY: [f32; 2] = [5.4, 27.0];
const AROUND: [f32; 2] = [0.23, 0.95];

/// The vertical angle of view of all four published pictures.
const FOV_Y: f32 = 59.48;
/// Where they were taken, worked out from some 200 points each that both pictures show (half of them less than
/// 0.6 pixels off): the eye, then yaw and pitch.
const PLACES: [(Vec3, [f32; 2]); 4] = [
    (Vec3::new(-2.8228, 7.9824, -7.1475), [2.7544, -0.0242]),
    (Vec3::new(-0.0388, 1.9333, 36.2623), [-0.0044, 0.1793]),
    (Vec3::new(0.0226, 4.4667, 51.4619), [PI, -0.2223]),
    (Vec3::new(-0.026, 4.1908, 9.5728), [0.0031, 0.2729]),
];

type Failed = Box<dyn std::error::Error>;

fn said(d: knorke_types::Diagnostic) -> Failed {
    d.message.into()
}

fn texture_of(image: &knorke_assets::Image) -> Texture {
    Texture::from_rgba(image.width as usize, image.height as usize, &image.rgba)
        .expect("a decoded picture")
}

fn picture(image: &knorke_assets::Image, kind: Photo) -> Texture {
    texture_of(image).as_photo(kind)
}

/// The pictures of a part: colour, shine, glow and relief.
type Pictures = [Option<Texture>; 4];

/// Highlights are smaller and sharper in the published pictures than the roughness of the package makes them.
fn shine(image: &knorke_assets::Image) -> Texture {
    let mut image = image.clone();
    for [_, rough, ..] in image.rgba.as_chunks_mut::<4>().0 {
        *rough = ((f32::from(*rough) / 255.0).powf(1.6) * 255.0).round() as u8;
    }
    picture(&image, Photo::Data)
}

fn pictures(part: &MeshPart) -> Pictures {
    let knorke_assets::Surface::Texture { image, .. } = &part.surface else {
        return Pictures::default();
    };
    let maps = &part.maps;
    [
        Some(picture(image, Photo::Color)),
        maps.reflection.as_ref().map(shine),
        // not as a photo: compressed, red beside black turns a little pink, and a glow this strong shows it
        maps.glow.as_ref().map(|m| texture_of(m).smoothed()),
        (part.relief.as_ref()).map(|r| picture(&r.image, Photo::Normal)),
    ]
}

fn add(scene: &mut Scene3d, list: &mut DrawList, part: &MeshPart, pictures: Pictures) {
    let knorke_assets::Surface::Texture { uv, .. } = &part.surface else {
        return;
    };
    let [Some(color), shine, glow, relief] = pictures else {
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
    let leaves = part.name.ends_with("2S");
    let texture = scene.textures.add(color);
    scene.textures.set_surface(
        texture,
        Some(Surface {
            roughness: part.maps.roughness,
            metallic: part.maps.metallic,
            ..Surface::default()
        }),
    );
    if let Some(map) = shine {
        let map = scene.textures.add(map);
        scene.textures.set_surface_map(texture, Some(map));
    }
    if let Some(glow) = glow {
        let glow = Glow {
            map: Some(scene.textures.add(glow)),
            strength: EMBERS * part.maps.glow_strength,
        };
        scene.textures.set_glow(texture, Some(glow));
    }
    if leaves {
        let glow = Glow {
            map: None,
            strength: LEAVES,
        };
        scene.textures.set_glow(texture, Some(glow));
    }
    if let Some(map) = relief {
        let map = scene.textures.add(map);
        scene.textures.set_relief(texture, Some((map, 1)));
    }
    let mesh = scene.meshes.insert(mesh);
    list.push(DrawItem::Mesh(mesh, MeshDraw::new(texture, 1.0, !leaves)));
}

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to, rest @ ..] = &args[..] else {
        return Err("usage: <folder with temple.glb, sky.hdr, dome.hdr and hall.hdr> <output folder> [own] [traced]".into());
    };
    let [own, traced] = ["own", "traced"].map(|word| rest.iter().any(|a| a == word));
    let (from, to) = (Path::new(from), Path::new(to));
    std::fs::create_dir_all(to)?;

    let model = Model::from_glb(
        &std::fs::read(from.join("temple.glb"))?,
        &AssetId::parse("temple").map_err(said)?,
    )
    .map_err(said)?;
    let (mut scene, mut list) = (Scene3d::default(), DrawList::default());
    let pool = Rayon::global();
    let mut made: Vec<Pictures> = model.parts.iter().map(|_| Pictures::default()).collect();
    pool.for_each_chunk_mut(&mut made, 1, |k, to| to[0] = pictures(&model.parts[k]));
    for (part, pictures) in model.parts.iter().zip(made) {
        add(&mut scene, &mut list, part, pictures);
    }
    let mut around = |name: &str, turn: f32| -> Result<SkyPicture, Failed> {
        let picture = read_hdr(&std::fs::read(from.join(name))?).map_err(said)?;
        Ok(SkyPicture {
            texture: scene.textures.add(picture),
            turn,
            brightness: 1.0,
        })
    };
    let sky = around("sky.hdr", FRAC_PI_2)?;
    let rooms = [around("dome.hdr", -0.12)?, around("hall.hdr", -0.44)?];
    scene.lights.sun = Some(Sun {
        dir: Vec3::new(0.8611, -0.1178, 0.4947),
        color: Srgba8::WHITE,
        strength: SUN,
        shadows: true,
        ..Sun::default()
    });
    let fire = LAMPS.map(|pos| (pos, 0xff_ae_95));
    for (pos, color) in fire.into_iter().chain([(RED_LAMP, 0xff_7c_59)]) {
        scene.lights.create(PointLight {
            pos: pos + FLAME,
            color: Srgba8::from_rgb_u32(color),
            strength: LAMP,
            radius: 60.0,
            bulb: Some(0.25),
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
        photos: Some(Photos::default()),
        probe: Some(Probe {
            room: None,
            strength: 1.0,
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
    let nothing = DrawList::default();
    for (k, (position, [yaw, pitch])) in PLACES.into_iter().enumerate() {
        let camera = Camera {
            position,
            yaw,
            pitch,
            fov_y: FOV_Y,
            near: 0.1,
            ..Camera::default()
        };
        let view = View::new(&camera, SIZE.0 as usize, SIZE.1 as usize, 0.0);
        let room = usize::from(position.z > 20.0);
        let under = |picture: SkyPicture, brightness: f32| Options3d {
            sky: Some(Sky {
                clouds: 0.0,
                sun: 0.0,
                picture: Some(SkyPicture {
                    brightness,
                    ..picture
                }),
                ..Sky::default()
            }),
            ..options
        };
        let frame = Frame3d {
            scene: &scene,
            list: &list,
            view,
            time: 0.0,
            options: under(sky, SKY[room]),
            palette: None,
        };
        // the package brings the light all around as pictures; small ones blur what the walls mirror, as published
        let far = Frame3d {
            list: &nothing,
            options: under(rooms[room], AROUND[room]),
            ..frame
        };
        let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(said)?;
        if own {
            renderer.take_probe(&mut cmd, &frame, 256).map_err(said)?;
        } else {
            renderer.take_probe(&mut cmd, &far, 16).map_err(said)?;
        }
        cmd.submit_and_wait().map_err(said)?;
        let places = Places {
            lo: view.eye - Vec3::new(9.0, 2.0, 9.0),
            hi: view.eye + Vec3::new(9.0, 6.0, 9.0),
            count: [7, 4, 7],
        };
        let mut lit = !own;
        while !lit {
            let mut cmd = CommandBuffer::acquire(gpu.device()).map_err(said)?;
            lit = (renderer.take_light(&mut cmd, &frame, &places, 4)).map_err(said)?;
            cmd.submit_and_wait().map_err(said)?;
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
        let half = |b: &[u8], k: usize| half_to_f32(u16::from_le_bytes([b[2 * k], b[2 * k + 1]]));
        let linear = hdr.as_chunks::<8>().0.iter();
        save(
            &to.join(format!("{}.png", k + 1)),
            linear.map(|p| [0, 1, 2].map(|k| half(p, k))),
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
