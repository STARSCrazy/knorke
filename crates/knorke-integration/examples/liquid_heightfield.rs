//! Renders the optional 2.5D heightfield with a fountain, lake and outflow.
//! Run with an optional PNG output path, followed by `--weather` for rain and fog.

use knorke_lighting::optics::{OpticalMaterial, Optics, Transport};
use knorke_math::{At, GridFrame, IVec2, LinearRgba, Tile, Vec3, det};
use knorke_physics::liquid::{LiquidHeightfield, Material, Options, Parcel};
use std::fs::File;

const WIDTH: usize = 96;
const HEIGHT: usize = 56;
const SCALE: usize = 6;

fn cell(x: usize, y: usize) -> At<Tile, IVec2> {
    At::new(IVec2::new(x as i32, y as i32))
}

fn basin(x: usize, y: usize) -> f32 {
    let dx = (x as f32 - 28.0) / 23.0;
    let dy = (y as f32 - 28.0) / 17.0;
    let lake = 0.26 * (dx * dx + dy * dy - 1.0);
    let channel_centre = 28.0 + 8.0 * det::sin(x as f32 * 0.09);
    let channel_offset = (y as f32 - channel_centre) * 0.13;
    let channel = 0.15 - x as f32 * 0.006 + channel_offset * channel_offset;
    if x >= 28 {
        det::min(channel, lake)
    } else {
        lake
    }
}

fn simulate(weather: bool) -> LiquidHeightfield {
    let heights: Vec<_> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| basin(x, y)))
        .collect();
    let frame = GridFrame::square(knorke_math::Vec2::ZERO, 0.1);
    let mut liquid =
        LiquidHeightfield::new(frame, WIDTH, &heights, Material::WATER, Options::default())
            .unwrap()
            .with_parcel_capacity(128);
    for (i, &height) in heights.iter().enumerate() {
        if i % WIDTH < 36 && height < 0.0 {
            liquid
                .pour(cell(i % WIDTH, i / WIDTH), -height * 0.01)
                .unwrap();
        }
    }

    let nozzle = frame.center(cell(21, 28)).value;
    let rain = weather.then(|| {
        (0..heights.len())
            .map(|index| {
                let (x, y) = (index % WIDTH, index / WIDTH);
                if (66..86).contains(&x) && (9..23).contains(&y) {
                    0.0 // Covered ground.
                } else {
                    0.000025
                }
            })
            .collect::<Vec<_>>()
    });
    for tick in 0..360 {
        if let Some(rates) = &rain {
            liquid.rain(1.0 / 60.0, rates).unwrap();
        }
        if tick % 3 == 0 {
            let angle = tick as f32 * 0.17;
            liquid
                .emit(Parcel {
                    position: Vec3::new(nozzle.x, nozzle.y, 0.24),
                    velocity: Vec3::new(det::cos(angle), det::sin(angle), 2.6),
                    volume: 0.0007,
                })
                .unwrap();
        }
        for y in 0..HEIGHT {
            liquid.drain(cell(WIDTH - 1, y), 0.001).unwrap();
        }
        liquid.step(1.0 / 60.0, 9.81).unwrap();
    }
    liquid
}

fn colour(liquid: &LiquidHeightfield, x: usize, y: usize) -> Vec3 {
    let tile = cell(x, y);
    let depth = liquid.depth(tile).unwrap();
    let sand = Vec3::new(0.31, 0.21, 0.10);
    if depth <= Material::WATER.adhesion {
        return sand * (1.0 - 0.35 * liquid.wetness(tile).unwrap());
    }
    let optics = Optics {
        caustics: true,
        ..Optics::default()
    };
    let normal = liquid.surface_normal(tile).unwrap();
    let material = OpticalMaterial::WATER;
    let rays = material.interface(Vec3::new(0.0, 0.0, -1.0), normal, optics);
    let sky = Vec3::new(0.24, 0.55, 0.85) * (0.65 + 0.35 * rays.reflection.z);
    let ray = rays.transmission.unwrap();
    let path = depth / det::max(-ray.z, 0.01);
    let floor_x = x as f32 + 10.0 * ray.x * path;
    let floor_y = y as f32 + 10.0 * ray.y * path;
    let checker = if ((floor_x / 4.0) as i32 + (floor_y / 4.0) as i32) % 2 == 0 {
        0.85
    } else {
        1.0
    };
    // Caustic on the lake floor below: the three surface samples must lie above it.
    let receiver = basin(x, y);
    let caustic = liquid
        .surface_patch(tile)
        .filter(|patch| patch.iter().all(|(p, _)| p.value.z > receiver))
        .map_or(1.0, |patch| {
            material.projected_caustic_gain(
                patch.map(|(p, n)| (p.value, n)),
                Vec3::new(0.0, 0.0, -1.0),
                (Vec3::new(0.0, 0.0, receiver), Vec3::new(0.0, 0.0, 1.0)),
                optics,
            )
        });
    let floor = Vec3::new(0.045, 0.19, 0.24) * (checker * (0.6 + 0.4 * caustic));
    material
        .transport(path, optics)
        .shade(rays, sky, floor, Vec3::new(0.1, 0.6, 1.0))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().unwrap_or_else(|| "liquid.png".into());
    let weather = args.any(|arg| arg == "--weather");
    let liquid = simulate(weather);
    let width = WIDTH * SCALE;
    let height = HEIGHT * SCALE;
    let mut pixels = vec![0; width * height * 3];
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let mut c = colour(&liquid, x, y);
            if weather {
                let surface = liquid.surface(cell(x, y)).unwrap();
                let fog_path = det::max(0.65 - surface, 0.0);
                c = Transport::fog(0.95 * fog_path).through(c, Vec3::new(0.55, 0.62, 0.67));
            }
            let rgb = LinearRgba::new(c.x, c.y, c.z, 1.0).to_srgba8();
            for row in y * SCALE..(y + 1) * SCALE {
                for col in x * SCALE..(x + 1) * SCALE {
                    let offset = (row * width + col) * 3;
                    pixels[offset..offset + 3].copy_from_slice(&[rgb.r, rgb.g, rgb.b]);
                }
            }
        }
    }
    for drop in liquid.parcels() {
        let tile = liquid
            .frame()
            .tile(At::new(knorke_math::Vec2::new(
                drop.position.x,
                drop.position.y,
            )))
            .value;
        let x = (tile.x * SCALE as f32) as usize;
        let y = (tile.y * SCALE as f32) as usize;
        for row in y.saturating_sub(1)..=(y + 1).min(height - 1) {
            for col in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                let offset = (row * width + col) * 3;
                pixels[offset..offset + 3].copy_from_slice(&[182, 230, 251]);
            }
        }
    }
    let mut encoder = png::Encoder::new(File::create(path)?, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
