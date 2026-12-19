//! Ray-traced acoustics to listen to: a clap and an explosion in ten places, one stereo
//! WAV each, plus all scenes in one file per sound.
//!
//! `cargo run -p knorke-audio --example ray_rooms` writes `target/ray_rooms/{klatschen,explosion}/*.wav`.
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
    ("1_offen", &[], [2.5, 3.5], [6.5, 3.5]),
    (
        "2_kleiner_holzraum",
        &["wwwwwww", "w.....w", "w.....w", "w.....w", "wwwwwww"],
        [1.5, 2.5],
        [5.5, 2.5],
    ),
    ("3_steinhalle", HALL, [2.5, 3.5], [6.5, 3.5]),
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
            "#...#......#",
            "#...#......#",
            "#...#......#",
            "#...#......#",
            "#...#......#",
            "############",
        ],
        [2.5, 3.5],
        [6.5, 3.5],
    ),
    (
        "6_hinter_zwei_steinwaenden",
        &[
            "############",
            "#...##.....#",
            "#...##.....#",
            "#...##.....#",
            "#...##.....#",
            "#...##.....#",
            "############",
        ],
        [2.5, 3.5],
        [6.5, 3.5],
    ),
    (
        "7_hinter_metallwand",
        &[
            "############",
            "#...m......#",
            "#...m......#",
            "#...m......#",
            "#...m......#",
            "#...m......#",
            "############",
        ],
        [2.5, 3.5],
        [6.5, 3.5],
    ),
    (
        "8_um_die_ecke",
        &[
            "############",
            "#..........#",
            "#...##.....#",
            "#...##.....#",
            "#...##.....#",
            "#..........#",
            "############",
        ],
        [2.5, 3.5],
        [6.5, 3.5],
    ),
    (
        "9_hinter_holzwand",
        &[
            "############",
            "#...w......#",
            "#...w......#",
            "#...w......#",
            "#...w......#",
            "#...w......#",
            "############",
        ],
        [2.5, 3.5],
        [6.5, 3.5],
    ),
    (
        // A small stone room; next door, behind stone, a metal hall with its own echo.
        "10_metallhalle_nebenan",
        &[
            "##mmmmmmmmmm",
            "#...#......m",
            "#...#......m",
            "#...#......m",
            "#...#......m",
            "#...#......m",
            "##mmmmmmmmmm",
        ],
        [2.5, 3.5],
        [6.5, 3.5],
    ),
];

/// A clap: a burst of noise with a bright click, 0.25 s. Bright on purpose: walls take the
/// highs, so a dark sound would hide what they do.
fn clap() -> Vec<f32> {
    let mut seed = 0x9E37_79B9_u32;
    (0..RATE / 4)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            let ping = knorke_math::det::sin(t * 1_760.0 * core::f32::consts::TAU);
            0.8 * noise * knorke_math::det::exp(-t * 45.0)
                + 0.3 * ping * knorke_math::det::exp(-t * 25.0)
        })
        .collect()
}

/// An explosion, 2.5 s: a sharp crack, then noise whose highs die away faster than its lows,
/// and a low thump that falls in pitch.
fn explosion() -> Vec<f32> {
    let mut seed = 0x2545_F491_u32;
    let (mut low, mut mid, mut phase) = (0.0f32, 0.0f32, 0.0f32);
    (0..RATE * 5 / 2)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f32 / (1 << 23) as f32 - 1.0;
            // Two one-pole low-passes: the rumble and the darker body.
            low += (noise - low) * 0.01;
            mid += (noise - mid) * (0.02 + 0.3 * knorke_math::det::exp(-t * 6.0));
            phase += (32.0 + 70.0 * knorke_math::det::exp(-t * 5.0)) / RATE as f32;
            let thump = knorke_math::det::sin(phase * core::f32::consts::TAU);
            let crack = noise * knorke_math::det::exp(-t * 120.0);
            let attack = knorke_math::det::min(t * 400.0, 1.0);
            attack
                * (0.7 * crack
                    + 1.4 * mid * knorke_math::det::exp(-t * 2.2)
                    + 3.0 * low * knorke_math::det::exp(-t * 1.2)
                    + 0.6 * thump * knorke_math::det::exp(-t * 3.0))
        })
        .collect()
}

/// Lows (below about 300 Hz) and highs (sample-to-sample change) of the first 120 ms, and
/// what follows in the next 530 ms relative to them (echo tail for the clap; for the
/// explosion mostly the sound itself), all in dB.
fn measure(out: &[f32]) -> (f32, f32, f32) {
    let mono: Vec<f32> = out.chunks(2).map(|f| 0.5 * (f[0] + f[1])).collect();
    let (start, dry, end) = (
        RATE as usize / 10,
        RATE as usize * 22 / 100,
        RATE as usize * 75 / 100,
    );
    let energy = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
    let hit = &mono[start..dry];
    let mut lp = 0.0;
    let low: f32 = mono[..dry]
        .iter()
        .enumerate()
        .map(|(i, x)| {
            lp += (x - lp) * 0.04;
            if i >= start { lp * lp } else { 0.0 }
        })
        .sum();
    let high: f32 = hit.windows(2).map(|w| (w[1] - w[0]) * (w[1] - w[0])).sum();
    let db = |x: f32| 10.0 * knorke_math::det::log10(x + 1e-12);
    let n = hit.len() as f32;
    (
        db(low / n),
        db(high / n),
        db(energy(&mono[dry..end]) / energy(hit)),
    )
}

fn main() -> std::io::Result<()> {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ray_rooms");
    // Name, sound, hits, seconds between hits and per scene.
    let takes = [
        ("klatschen", clap(), 3, 0.7, 2.3),
        ("explosion", explosion(), 1, 0.0, 3.5),
    ];
    let (frame, rays) = (GridFrame::UNIT, Rays::default());
    for (take, sound, hits, gap, len) in takes {
        let dir = root.join(take);
        std::fs::create_dir_all(&dir)?;
        let sounds = [Pcm {
            samples: &sound,
            rate: RATE,
            stereo: false,
        }];
        let mut all = Vec::new();
        println!(
            "{take}\nscene                           tief   hoch   tail  wand dB tief/hoch  raum hörer | quelle"
        );
        for &(name, rows, l, s) in SCENES {
            let map = Map(rows);
            let at = |p: [f32; 2]| At::new(Vec2::new(p[0], p[1]));
            let mut listener = Listener {
                at: at(l),
                ..Listener::default()
            };
            listener.room = acoustics::room(&map, &frame, &listener, &rays);
            let walls = acoustics::walls(&map, &frame, at(s), at(l), &rays);
            let room = acoustics::source_room(&map, &frame, at(s), at(l), &rays);

            let mut mixer = Mixer::new(Config {
                rate: RATE,
                ..Config::default()
            });
            mixer.apply(Command::Listener(listener));
            for k in 0..hits {
                mixer.apply(Command::Play {
                    voice: VoiceId(k),
                    play: Play {
                        sound: SoundId(0),
                        at: Some(at(s)),
                        walls,
                        room,
                        start: ((0.1 + gap * k as f32) * RATE as f32) as u64,
                        ..Play::default()
                    },
                });
            }
            let mut out = vec![0.0; (len * RATE as f32) as usize * 2];
            mixer.render(&sounds[..], &mut out);
            let (lows, highs, tail) = measure(&out);
            println!(
                "{name:30} {lows:5.1}  {highs:5.1}  {tail:5.1}  {:5.1}/{:5.1}  {:.2} {:?} | {:.2}",
                walls.low_db, walls.high_db, listener.room.level, listener.room.taps_ms, room.level,
            );
            write_wav(&dir.join(format!("{name}.wav")), &out)?;
            all.extend_from_slice(&out);
        }
        write_wav(&dir.join("0_alle_nacheinander.wav"), &all)?;
        println!("{}", dir.display());
    }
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
