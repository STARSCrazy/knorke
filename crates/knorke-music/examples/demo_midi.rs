//! Writes two short original demo songs as MIDI files: `orchestra.mid` (strings, horn, flute,
//! timpani) and `rock.mid` (drums, bass, guitar). They exist to try a sample library:
//! `cargo run -p knorke-music --example demo_midi -- <out-dir>`.

const TPQ: u32 = 480;

#[derive(Default)]
struct Track(Vec<(u32, Vec<u8>)>);

impl Track {
    fn program(&mut self, ch: u8, program: u8) {
        self.0.push((0, vec![0xC0 | ch, program]));
    }
    fn control(&mut self, tick: u32, ch: u8, cc: u8, v: u8) {
        self.0.push((tick, vec![0xB0 | ch, cc, v]));
    }
    /// A note of `beats` quarter notes at beat position `at`.
    fn note(&mut self, ch: u8, key: u8, at: f32, beats: f32, vel: u8) {
        let on = (at * TPQ as f32) as u32;
        let off = ((at + beats) * TPQ as f32) as u32;
        self.0.push((on, vec![0x90 | ch, key, vel]));
        self.0.push((off, vec![0x80 | ch, key, 0]));
    }
    fn bytes(mut self, bpm: u32) -> Vec<u8> {
        let us = 60_000_000 / bpm;
        self.0.push((
            0,
            vec![0xFF, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8],
        ));
        // Note offs before note ons at the same tick.
        self.0.sort_by_key(|(t, b)| (*t, b[0] & 0xF0 != 0x80));
        let mut t = Vec::new();
        let mut last = 0;
        for (tick, b) in &self.0 {
            let mut d = tick - last;
            last = *tick;
            let mut v = vec![(d & 0x7F) as u8];
            d >>= 7;
            while d > 0 {
                v.push((d & 0x7F) as u8 | 0x80);
                d >>= 7;
            }
            v.reverse();
            t.extend(v);
            t.extend(b);
        }
        t.extend([0, 0xFF, 0x2F, 0]);
        let mut f = b"MThd".to_vec();
        f.extend([0, 0, 0, 6, 0, 0, 0, 1, (TPQ >> 8) as u8, TPQ as u8]);
        f.extend(b"MTrk");
        f.extend((t.len() as u32).to_be_bytes());
        f.extend(t);
        f
    }
}

/// Eight bars in 4/4: Dm Bb F C Dm Bb Gm A.
fn orchestra() -> Vec<u8> {
    let mut t = Track::default();
    for (ch, p) in [
        (0, 40),
        (1, 41),
        (2, 42),
        (3, 43),
        (4, 60),
        (5, 73),
        (6, 47),
    ] {
        t.program(ch, p);
    }
    // Root, third, fifth (MIDI keys) per bar.
    let chords: [[u8; 3]; 8] = [
        [62, 65, 69],
        [58, 62, 65],
        [65, 69, 72],
        [60, 64, 67],
        [62, 65, 69],
        [58, 62, 65],
        [55, 58, 62],
        [57, 61, 64],
    ];
    let melody: [&[(u8, f32)]; 8] = [
        &[(74, 1.0), (77, 1.0), (76, 1.0), (74, 1.0)],
        &[(74, 2.0), (72, 1.0), (70, 1.0)],
        &[(72, 1.5), (74, 0.5), (76, 2.0)],
        &[(76, 1.0), (74, 1.0), (72, 2.0)],
        &[(74, 1.0), (77, 1.0), (81, 2.0)],
        &[(79, 1.5), (77, 0.5), (74, 2.0)],
        &[(70, 1.0), (74, 1.0), (79, 1.0), (77, 1.0)],
        &[(76, 3.0), (73, 1.0)],
    ];
    for bar in 0..8usize {
        let at = bar as f32 * 4.0;
        let c = chords[bar];
        t.control((at * TPQ as f32) as u32, 0, 11, 90);
        t.note(2, c[0] - 12, at, 3.9, 62);
        t.note(3, c[0] - 24, at, 3.9, 55);
        t.note(1, c[1] + 12 - 12, at, 3.9, 70);
        t.note(4, c[2] - 12, at, 3.9, 70);
        t.note(4, c[0], at, 3.9, 70);
        let mut b = at;
        for &(k, len) in melody[bar] {
            t.note(0, k, b, len * 0.98, 95);
            t.note(5, k + 12, b, len * 0.98, 70);
            b += len;
        }
        if bar % 2 == 0 {
            t.note(6, 38, at, 2.0, 100);
        }
    }
    t.note(6, 38, 28.0, 3.0, 120);
    t.bytes(84)
}

/// Eight bars of A minor rock at 128 bpm with GM drum keys on channel 10.
fn rock() -> Vec<u8> {
    let mut t = Track::default();
    t.program(1, 33);
    t.program(2, 29);
    t.program(3, 30);
    // The Karoryfer guitar samples are hard-clipped near full scale (RMS about 10x the drums),
    // so the guitars sit low and the drums high on channel volume to balance the mix.
    for (ch, v) in [(9, 127), (1, 120), (2, 46), (3, 52)] {
        t.control(0, ch, 7, v);
    }
    // Root keys per bar: A A F G A A F E.
    let roots: [u8; 8] = [45, 45, 41, 43, 45, 45, 41, 40];
    for (bar, &r) in roots.iter().enumerate() {
        let at = bar as f32 * 4.0;
        for i in 0..8 {
            let b = at + i as f32 * 0.5;
            t.note(9, 42, b, 0.2, if i % 2 == 0 { 72 } else { 50 });
            t.note(1, r, b, 0.45, if i % 4 == 0 { 105 } else { 88 });
            t.note(2, r + 12, b, 0.4, if i % 2 == 0 { 127 } else { 105 });
            t.note(2, r + 19, b, 0.4, if i % 2 == 0 { 127 } else { 105 });
        }
        for beat in [0.0, 2.0, 2.5] {
            t.note(9, 36, at + beat, 0.2, 115);
        }
        for beat in [1.0, 3.0] {
            t.note(9, 38, at + beat, 0.2, 110);
        }
        if bar % 4 == 0 {
            t.note(9, 49, at, 0.5, 115);
        }
        if bar >= 4 {
            t.note(3, r + 24, at + 2.0, 1.5, 100);
        }
    }
    t.bytes(128)
}

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("orchestra.mid"), orchestra())?;
    std::fs::write(dir.join("rock.mid"), rock())?;
    println!("wrote orchestra.mid and rock.mid to {}", dir.display());
    Ok(())
}
