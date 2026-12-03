//! CPU reference image of a 3D waterfall, two levels of water, rain and fog.

use knorke_lighting::optics::{OpticalMaterial, Optics, Transport};
use knorke_math::{At, GridFrame3, IVec3, LinearRgba, Vec3, Voxel, det};
use knorke_physics::Liquid;
use knorke_physics::liquid::{Material, Options, Parcel};
use std::fs::File;

const SIZE: [usize; 3] = [16, 13, 11];
const WIDTH: usize = 328;
const HEIGHT: usize = 248;
const SKY: Vec3 = Vec3::new(0.29, 0.41, 0.56);
const FOG: Vec3 = Vec3::new(0.33, 0.43, 0.51);
const STRIDE: f32 = 0.09;
const OPTICAL: OpticalMaterial = OpticalMaterial {
    absorption: Vec3::new(0.9, 0.27, 0.075),
    scattering: Vec3::new(0.03, 0.15, 0.30),
    ..OpticalMaterial::WATER
};

fn voxel(x: usize, y: usize, z: usize) -> At<Voxel, IVec3> {
    At::new(IVec3::new(x as i32, y as i32, z as i32))
}

fn scene() -> Liquid {
    let [width, height, depth] = SIZE;
    let mut terrain = vec![false; width * height * depth];
    for z in 0..depth {
        for y in 0..height {
            for x in 0..width {
                let raised = (2..8).contains(&x) && (4..10).contains(&y);
                let raised_wall = z == 7 && (x == 2 || y == 4 || y == 9);
                let rim = z == 1 && (x == 0 || y == 0 || y + 1 == height || x + 1 == width);
                terrain[(z * height + y) * width + x] =
                    z == 0 || rim || (raised && (z == 6 || raised_wall));
            }
        }
    }
    let mut liquid = Liquid::new(
        GridFrame3::UNIT,
        SIZE,
        &terrain,
        Material::WATER,
        Options::default(),
    )
    .unwrap()
    .with_parcel_capacity(64);
    for y in 1..height - 1 {
        for x in 1..width - 1 {
            liquid.pour(voxel(x, y, 1), 0.25).unwrap();
        }
    }
    let rainfall = vec![0.00006; width * height];
    for tick in 0..420 {
        liquid.pour(voxel(3, 6, 8), 0.11).unwrap();
        if tick % 5 == 0 {
            liquid
                .emit(Parcel {
                    position: Vec3::new(4.0, 6.5, 9.0),
                    velocity: Vec3::new(2.0, 0.0, 0.2),
                    volume: 0.04,
                })
                .unwrap();
        }
        liquid.rain(1.0 / 60.0, &rainfall).unwrap();
        liquid.drain(voxel(14, 6, 1), 0.04).unwrap();
        liquid.step(1.0 / 60.0, 9.81).unwrap();
    }
    liquid
}

fn ground(point: Vec3) -> Vec3 {
    let shade = if (point.x as i32 + point.y as i32 + point.z as i32) % 2 == 0 {
        0.88
    } else {
        1.0
    };
    Vec3::new(0.27, 0.20, 0.14) * shade
}

fn transmitted_sample(liquid: &Liquid, start: Vec3, direction: Vec3) -> (Vec3, f32) {
    let mut path = 0.0;
    for step in 1..220 {
        let point = start + direction * (STRIDE * step as f32);
        if liquid.solid_at(At::new(point)) {
            return (ground(point), path);
        }
        if liquid.contains(At::new(point)) {
            path += STRIDE;
        }
    }
    (SKY, path)
}

fn pixel(liquid: &Liquid, origin: Vec3, direction: Vec3) -> Vec3 {
    let options = Optics::default();
    let droplet = liquid
        .parcels()
        .iter()
        .filter_map(|drop| {
            let offset = drop.position - origin;
            let distance = offset.dot(direction);
            let radial = offset - direction * distance;
            let square = 0.12 * 0.12 - radial.length_squared();
            (distance > 0.0 && square >= 0.0).then(|| (distance - square.sqrt(), drop.position))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    for step in 0..500 {
        let distance = STRIDE * step as f32;
        let point = origin + direction * distance;
        if let Some((hit, centre)) = droplet
            && hit <= distance
        {
            let normal = unit(origin + direction * hit - centre);
            let material = OPTICAL;
            let interface = material.interface(direction, normal, options);
            let reflected = SKY * (0.7 + 0.3 * det::max(interface.reflection.z, 0.0));
            let colour = material
                .transport(0.24, options)
                .shade(interface, reflected, SKY, FOG);
            return Transport::fog(0.021 * det::max(hit - 16.0, 0.0)).through(colour, FOG);
        }
        let colour = if liquid.solid_at(At::new(point)) {
            ground(point)
        } else if liquid.fill_at(At::new(point)) > 0.008
            && let Some(normal) = liquid.surface_normal(At::new(point))
        {
            let normal = if normal.dot(direction) > 0.0 {
                -normal
            } else {
                normal
            };
            let optical = OPTICAL;
            let rays = optical.interface(direction, normal, options);
            let (background, path) = rays.transmission.map_or((Vec3::ZERO, 0.0), |ray| {
                transmitted_sample(liquid, point, ray)
            });
            let sky = SKY * (0.7 + 0.3 * det::max(rays.reflection.z, 0.0));
            optical.transport(path, options).shade(
                rays,
                sky,
                background,
                Vec3::new(0.12, 0.52, 0.64),
            )
        } else {
            continue;
        };
        return Transport::fog(0.021 * det::max(distance - 16.0, 0.0)).through(colour, FOG);
    }
    FOG
}

fn unit(vector: Vec3) -> Vec3 {
    vector * (1.0 / vector.length())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let liquid = scene();
    let eye = Vec3::new(24.0, -18.0, 17.0);
    let forward = unit(Vec3::new(7.5, 6.0, 3.2) - eye);
    let right = unit(Vec3::new(forward.y, -forward.x, 0.0));
    let up = right.cross(forward);
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let u = (x as f32 + 0.5 - WIDTH as f32 * 0.5) * 0.072;
            let v = (HEIGHT as f32 * 0.5 - y as f32 - 0.5) * 0.072;
            let linear = pixel(&liquid, eye + right * u + up * v, forward);
            let rgb = LinearRgba::new(linear.x, linear.y, linear.z, 1.0).to_srgba8();
            pixels.extend_from_slice(&[rgb.r, rgb.g, rgb.b]);
        }
    }
    let path = std::env::args_os()
        .nth(1)
        .unwrap_or_else(|| "liquid3.png".into());
    let mut png = png::Encoder::new(File::create(path)?, WIDTH as u32, HEIGHT as u32);
    png.set_color(png::ColorType::Rgb);
    png.write_header()?.write_image_data(&pixels)?;
    Ok(())
}
