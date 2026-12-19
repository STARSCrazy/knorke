//! Ray-traced acoustics to listen to: the same thump in eight places, one stereo WAV each.
//!
//! `cargo run -p knorke-audio --example ray_rooms` writes `target/ray_rooms/*.wav`.
//! Listener on the left, source on the right; walls and room echo come from
//! `knorke_audio::acoustics` over a small text map (`#` stone, `m` metal, `w` wood).

use knorke_audio::acoustics::{self, Material, Rays};
use knorke_audio::{Command, Config, Listener, Mixer, Pcm, Play, SoundId, VoiceId};
use knorke_math::{At, GridFrame, IVec2, Tile, Vec2};

const RATE: u32 = 48_000;

/// A text map; outside it is air.
struct Map(&'static [&'static str]);

impl acoustics::Walls for Map {
    fn material(&self, cell: At<Tile, IVec2>) -> Option<Material> {
        let IVec2 { x, y } = cell.value;
        let row = self.0.get(usize::try_from(y).ok()?)?;
        match row.as_bytes().get(usize::try_from(x).ok()?)? {
            b'#' => Some(Material::STONE),
            b'm' => Some(Material::METAL),
            b'w' => Some(Material::WOOD),
            _ => None,
        }
    }
}

const HALL: &[&str] = &[
    "############",
    "#..........#",
    "#..........#",
    "#..........#",
    "#..........#",
    "#..........#",
    "############",
];

/// Name, map, listener and source position (cell centres).
type Scene = (&'static str, &'static [&'static str], [f32; 2], [f32; 2]);

const SCENES: &[Scene] = &[
    ("1_offen", &[], [2.5, 3.5], [8.5, 3.5]),
    (
        "2_kleiner_holzraum",
        &["wwwwwww", "w.....w", "w.....w", "w.....w", "wwwwwww"],
        [1.5, 2.5],
        [5.5, 2.5],
    ),
    ("3_steinhalle", HALL, [2.5, 3.5], [8.5, 3.5]),
    (
        "4_metallraum",
        &["mmmmmmm", "m.....m", "m.....m", "m.....m", "mmmmmmm"],
        [1.5, 2.5],
        [5.5, 2.5],
    ),
    (
        "5_hinter_steinwand",
        &[
            "############",
            "#....#.....#",
            "#....#.....#",
            "#....#.....#",
            "#....#.....#",
            "#....#.....#",
            "############",
        ],
        [2.5, 3.5],
        [8.5, 3.5],
    ),
    (
        "6_hinter_zwei_steinwaenden",
        &[
            "############",
            "#....##....#",
            "#....##....#",
            "#....##....#",
            "#....##....#",
            "#....##....#",
            "############",
        ],
        [2.5, 3.5],
        [8.5, 3.5],
    ),
    (
        "7_hinter_metallwand",
        &[
            "############",
            "#....m.....#",
            "#....m.....#",
            "#....m.....#",
            "#....m.....#",
            "#....m.....#",
            "############",
        ],
        [2.5, 3.5],
        [8.5, 3.5],
    ),
    (
        "8_um_die_ecke",
        &[
            "############",
            "#..........#",
            "#....###...#",
            "#....###...#",
            "#....###...#",
            "#..........#",
            "############",
        ],
        [2.5, 3.5],
        [8.5, 3.5],
    ),
];

/// A thump: low sine with a short noise click, 0.3 s.
fn thump() -> Vec<f32> {
    let mut seed = 0x9E37_79B9_u32;
    (0..RATE * 3 / 10)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            let body = knorke_math::det::sin(t * 110.0 * core::f32::consts::TAU);
            let env = knorke_math::det::exp(-t * 14.0);
            (0.7 * body + 0.5 * noise * knorke_math::det::exp(-t * 60.0)) * env
        })
        .collect()
}

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ray_rooms");
    std::fs::create_dir_all(&dir)?;
    let sound = thump();
    let sounds = [Pcm {
        samples: &sound,
        rate: RATE,
        stereo: false,
    }];
    let (frame, rays) = (GridFrame::UNIT, Rays::default());
    for &(name, rows, l, s) in SCENES {
        let map = Map(rows);
        let at = |p: [f32; 2]| At::new(Vec2::new(p[0], p[1]));
        let mut listener = Listener {
            at: at(l),
            ..Listener::default()
        };
        listener.room = acoustics::room(&map, &frame, &listener, &rays);
        let walls = acoustics::walls(&map, &frame, at(s), at(l), &rays);
        println!("{name}: walls {walls:.2}, {:?}", listener.room);

        let mut mixer = Mixer::new(Config {
            rate: RATE,
            ..Config::default()
        });
        mixer.apply(Command::Listener(listener));
        for k in 0..3u64 {
            mixer.apply(Command::Play {
                voice: VoiceId(k as u32),
                play: Play {
                    sound: SoundId(0),
                    at: Some(at(s)),
                    walls,
                    start: u64::from(RATE) / 10 + k * u64::from(RATE) * 7 / 10,
                    ..Play::default()
                },
            });
        }
        let mut out = vec![0.0; RATE as usize * 23 / 10 * 2];
        mixer.render(&sounds[..], &mut out);
        write_wav(&dir.join(format!("{name}.wav")), &out)?;
    }
    println!("{}", dir.display());
    Ok(())
}

/// 16-bit stereo WAV.
fn write_wav(path: &std::path::Path, samples: &[f32]) -> std::io::Result<()> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    for v in [16u32, 1 | 2 << 16, RATE, RATE * 4, 4 | 16 << 16] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    std::fs::write(path, b)
}
