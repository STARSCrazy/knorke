//! Side view without a window: a tower and a pyramid stand, a ball is thrown at the tower,
//! crates are dropped, then a blast goes off. Four moments are drawn next to each other into
//! a PNG (`target/physics_sandbox2d.png`, or the path given as argument), with contacts as
//! red dots.
//!
//! `cargo run -p knorke-physics --release --example sandbox2d [out.png]`

use knorke_math::{Rot2, Vec2};
use knorke_observe::NoProbe;
use knorke_physics::{BodyDesc, BodyKind, D2, Explosion, Settings, Shape2, World};
use knorke_types::{EventQueue, Serial, Tick, splitmix64};

const W: usize = 480;
const H: usize = 240;
/// Pixels per metre.
const PX: f32 = 16.0;
const FRAMES: [u64; 4] = [60, 150, 230, 420];

fn scene() -> World<D2> {
    let mut w = World::<D2>::new(Settings::new(Vec2::new(0.0, -10.0)));
    let fixed = |w: &mut World<D2>, half: Vec2, at: Vec2| {
        w.insert(&BodyDesc::fixed(Shape2::cuboid(half)).at(at))
            .unwrap();
    };
    fixed(&mut w, Vec2::new(16.0, 0.5), Vec2::new(0.0, -0.5));
    fixed(&mut w, Vec2::new(0.5, 8.0), Vec2::new(-14.5, 8.0));
    fixed(&mut w, Vec2::new(0.5, 8.0), Vec2::new(14.5, 8.0));
    // Tower of 8 crates.
    for i in 0..8 {
        w.insert(
            &BodyDesc::dynamic(Shape2::cuboid(Vec2::new(0.5, 0.4)))
                .at(Vec2::new(3.0, 0.4 + 0.8 * i as f32)),
        )
        .unwrap();
    }
    // Pyramid of 15 crates.
    for row in 0..5 {
        for k in 0..(5 - row) {
            let x = 8.0 + (k as f32 - (4 - row) as f32 * 0.5) * 1.02;
            w.insert(
                &BodyDesc::dynamic(Shape2::cuboid(Vec2::splat(0.45)))
                    .at(Vec2::new(x, 0.45 + 0.9 * row as f32)),
            )
            .unwrap();
        }
    }
    w
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/physics_sandbox2d.png".into());
    let mut w = scene();
    let mut ev = EventQueue::default();
    let mut img = vec![[235u8, 232, 222]; W * H * FRAMES.len()];
    let mut frame = 0;
    for t in 0..=*FRAMES.last().unwrap() {
        match t {
            90 => {
                // Throw a heavy ball at the tower.
                w.insert(
                    &BodyDesc::dynamic(Shape2::circle(0.35))
                        .at(Vec2::new(-10.0, 3.0))
                        .moving(Vec2::new(18.0, 5.0), -4.0)
                        .material(4.0, 0.4, 0.2)
                        .rolling_resistance(0.05),
                )
                .unwrap();
            }
            100..=160 if t % 12 == 4 => {
                // Drop a capsule or a crate from above.
                let x = -9.0 + (t - 100) as f32 * 0.12;
                let shape = if t % 24 == 4 {
                    Shape2::capsule(0.4, 0.2)
                } else {
                    Shape2::cuboid(Vec2::new(0.35, 0.35))
                };
                w.insert(
                    &BodyDesc::dynamic(shape)
                        .at(Vec2::new(x, 12.0))
                        .rotated(Rot2::from_angle(0.4 * t as f32)),
                )
                .unwrap();
            }
            200 => {
                let hit = w.explode(&Explosion::new(Vec2::new(8.0, 0.2), 5.0, 25.0));
                println!("tick {t}: blast hits {hit} bodies");
            }
            _ => {}
        }
        w.step(Tick(t), &Serial, &mut NoProbe, &mut ev);
        ev.keep_ticks(Tick(t), 1);
        if FRAMES.contains(&t) {
            draw(&w, &mut img, frame);
            println!("tick {t}: {} bodies, {} awake", w.len(), w.awake_count());
            frame += 1;
        }
    }
    let file = std::fs::File::create(&out).expect("create png");
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(file),
        (W * FRAMES.len()) as u32,
        H as u32,
    );
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().expect("png header");
    let flat: Vec<u8> = img.iter().flat_map(|p| *p).collect();
    wr.write_image_data(&flat).expect("png data");
    println!("wrote {out}");
}

fn draw(w: &World<D2>, img: &mut [[u8; 3]], frame: usize) {
    let stride = W * FRAMES.len();
    let to_world = |x: usize, y: usize| {
        Vec2::new(
            (x as f32 - W as f32 * 0.5) / PX,
            (H as f32 - 1.0 - y as f32) / PX - 1.0,
        )
    };
    for (h, b) in w.bodies() {
        let bounds = knorke_physics::ShapeOps::bounds(b.shape(), b.position(), b.rotation());
        let colour = match b.kind() {
            BodyKind::Static => [90, 90, 96],
            _ if b.is_asleep() => [120, 140, 170],
            _ => {
                let c = splitmix64(u64::from(h.index()));
                [
                    140 + (c & 0x5F) as u8,
                    80 + ((c >> 8) & 0x5F) as u8,
                    40 + ((c >> 16) & 0x3F) as u8,
                ]
            }
        };
        for y in 0..H {
            for x in 0..W {
                let p = to_world(x, y);
                if p.x < bounds.min.x
                    || p.x > bounds.max.x
                    || p.y < bounds.min.y
                    || p.y > bounds.max.y
                {
                    continue;
                }
                if b.closest_point(p) == p {
                    img[y * stride + frame * W + x] = colour;
                }
            }
        }
    }
    for (_, _, m) in w.contacts() {
        for p in m.points() {
            let x = (p.point.x * PX + W as f32 * 0.5) as i32;
            let y = (H as f32 - 1.0 - (p.point.y + 1.0) * PX) as i32;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (px, py) = (x + dx, y + dy);
                    if px >= 0 && py >= 0 && (px as usize) < W && (py as usize) < H {
                        img[py as usize * stride + frame * W + px as usize] = [200, 30, 30];
                    }
                }
            }
        }
    }
}
