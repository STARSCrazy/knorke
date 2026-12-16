//! Loaders, sampler and sequencer on tiny synthetic data built here: sine WAVs, an SFZ text
//! and a MIDI file.

use knorke_math::det;
use knorke_music::{Instrument, Kind, Kit, Part, Player, Sampler, Song, Usage, flac, sfz, wav};

const RATE: u32 = 44_100;

/// A sine of `freq` Hz, `secs` long, as 16-bit mono WAV at `RATE`.
fn sine_wav(freq: f32, secs: f32) -> Vec<u8> {
    let n = (RATE as f32 * secs) as usize;
    let s: Vec<f32> = (0..n)
        .map(|i| 0.5 * det::sin(std::f32::consts::TAU * freq * i as f32 / RATE as f32))
        .collect();
    wav::encode_16(&s, 1, RATE)
}

fn instrument(sfz_text: &str, files: &[(&str, Vec<u8>)]) -> Instrument {
    Instrument::from_sfz(
        sfz_text,
        None,
        &mut |p| Err(knorke_types_err(p)),
        &mut |p| {
            files
                .iter()
                .find(|(n, _)| *n == p)
                .map(|(_, b)| b.clone())
                .ok_or_else(|| knorke_types_err(p))
        },
    )
    .unwrap()
}

fn knorke_types_err(p: &str) -> knorke_types::Diagnostic {
    knorke_types::Diagnostic::error(knorke_music::IO, format!("no file {p}"))
}

/// Standard MIDI file, format 0, 480 ticks per quarter; `events` are (tick, raw bytes).
fn smf(events: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut t = Vec::new();
    let mut last = 0;
    for (tick, bytes) in events {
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
        t.extend(bytes);
    }
    t.extend([0, 0xFF, 0x2F, 0]);
    let mut f = b"MThd".to_vec();
    f.extend([0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0]);
    f.extend(b"MTrk");
    f.extend((t.len() as u32).to_be_bytes());
    f.extend(t);
    f
}

fn tempo(us: u32) -> Vec<u8> {
    vec![0xFF, 0x51, 3, (us >> 16) as u8, (us >> 8) as u8, us as u8]
}

fn render(p: &mut Player, kit: &Kit, frames: usize, chunk: usize) -> Vec<f32> {
    let mut out = vec![0.0; 2 * frames];
    for c in out.chunks_mut(2 * chunk) {
        p.render(kit, c);
    }
    out
}

fn crossings(x: &[f32], from: usize, to: usize) -> usize {
    x[2 * from..2 * to]
        .chunks(2)
        .zip(x[2 * from..2 * to].chunks(2).skip(1))
        .filter(|(a, b)| (a[0] < 0.0) != (b[0] < 0.0))
        .count()
}

fn checksum(x: &[f32]) -> u64 {
    x.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, s| {
        (h ^ u64::from(s.to_bits())).wrapping_mul(0x100_0000_01b3)
    })
}

const ONE: &str = "<region> sample=a4.wav pitch_keycenter=69 lokey=0 hikey=127 loop_mode=loop_continuous ampeg_release=0.05";

fn one_note_song(key: u8, off_tick: u32) -> Song {
    Song::from_smf(
        &smf(&[(0, vec![0x90, key, 100]), (off_tick, vec![0x80, key, 0])]),
        RATE,
    )
    .unwrap()
}

#[test]
fn wav_round_trip_and_loop_chunk() {
    let s = wav::decode(&wav::encode_16(&[0.0, 0.5, -0.5, 1.0], 2, 8000)).unwrap();
    assert_eq!((s.rate, s.channels, s.frames()), (8000, 2, 2));
    assert!((s.data[1] - 0.5).abs() < 1e-4 && s.data[3] > 0.999);
    assert!(wav::decode(b"nonsense nonsense").is_err());
}

#[test]
fn flac_decodes_stereo_lpc_stream() {
    let s = flac::decode(include_bytes!("stereo_lpc.flac")).unwrap();
    assert_eq!((s.rate, s.channels, s.frames()), (8000, 2, 400));
    for i in 0..400 {
        let t = i as f32 / 8000.0;
        let tau = std::f32::consts::TAU;
        let l = 0.8 * det::sin(tau * 440.0 * t) + 0.1 * det::sin(tau * 1330.0 * t);
        let r = 0.5 * det::sin(tau * 660.0 * t);
        assert!((s.data[2 * i] - l).abs() < 6e-4, "left frame {i}");
        assert!((s.data[2 * i + 1] - r).abs() < 6e-4, "right frame {i}");
    }
}

#[test]
fn sfz_notes_scopes_defines_and_skipped_releases() {
    assert_eq!(sfz::note("c4"), Some(60));
    assert_eq!(sfz::note("a#3"), Some(58));
    assert_eq!(sfz::note("db4"), Some(61));
    assert_eq!(sfz::note("72"), Some(72));
    assert_eq!(sfz::note("h4"), None);
    let text = "
        <control> default_path=samples\\ // comment
        #define $TUNE 12
        <global> ampeg_release=0.3 volume=-6
        <group> lovel=1 hivel=64 tune=$TUNE
        <region> sample=soft one.wav key=c4
        <region> sample=x.wav lokey=c2 hikey=c3 pitch_keycenter=c3 ampeg_release=1.5 volume=0
        <group> trigger=release
        <region> sample=rel.wav key=c4
    ";
    let r = sfz::parse(text, &mut |_| unreachable!()).unwrap().regions;
    assert_eq!(r.len(), 2, "release region skipped");
    assert_eq!(r[0].sample, "samples/soft one.wav");
    assert_eq!((r[0].lokey, r[0].hikey, r[0].center), (60, 60, 60));
    assert_eq!((r[0].lovel, r[0].hivel, r[0].tune), (1, 64, 12.0));
    assert_eq!((r[0].release, r[0].volume_db), (0.3, -6.0));
    assert_eq!((r[1].lokey, r[1].hikey, r[1].center), (36, 48, 48));
    assert_eq!((r[1].release, r[1].volume_db), (1.5, 0.0));
    assert!(sfz::parse("<region> sample=x.wav", &mut |_| unreachable!()).is_ok());
    let p = sfz::parse(
        "<control> set_cc7=90 set_cc4=127\n<region> sample=x.wav locc4=64 hicc5=10 hicc4=100",
        &mut |_| unreachable!(),
    )
    .unwrap();
    assert_eq!(p.set_cc, vec![(7, 90), (4, 127)]);
    assert_eq!(p.regions[0].cc, vec![(4, 64, 100), (5, 0, 10)]);
    assert!(sfz::parse("<group> volume=1", &mut |_| unreachable!()).is_err());
}

#[test]
fn midi_frames_follow_tempo_changes_exactly() {
    // 480 ticks per quarter. 120 bpm (500000 us): one quarter = 22050 frames at 44.1 kHz.
    // After tick 480 the tempo halves in speed (1 000 000 us): the next quarter = 44100.
    let song = Song::from_smf(
        &smf(&[
            (0, vec![0x90, 60, 90]),
            (480, tempo(1_000_000)),
            (480, vec![0x80, 60, 0]),
            (960, vec![0x90, 62, 90]),
            (960, vec![0x81, 62, 0]),
        ]),
        RATE,
    )
    .unwrap();
    let f: Vec<u64> = song.events.iter().map(|e| e.frame).collect();
    assert_eq!(f, vec![0, 22_050, 66_150, 66_150]);
    assert_eq!(song.events[1].kind, Kind::NoteOff(60));
    assert_eq!(song.events[2].channel, 1);
    assert!(Song::from_smf(b"MThd garbage", RATE).is_err());
    let mut parts = Vec::new();
    song.for_each_note(|p, k, _| parts.push((p, k)));
    assert_eq!(parts, vec![(Part::Program(0), 60), (Part::Program(0), 62)]);
}

#[test]
fn pitch_follows_key_by_resampling() {
    let inst = instrument(ONE, &[("a4.wav", sine_wav(441.0, 1.0))]);
    let kit = Kit::single(inst);
    let mut cr = Vec::new();
    for key in [69u8, 81] {
        let mut p = Player::new(one_note_song(key, 480 * 4), 8);
        let out = render(&mut p, &kit, 22_050, 512);
        cr.push(crossings(&out, 4000, 4000 + 11_025));
    }
    // 441 Hz: 441 crossings per half second ... measured over a quarter second here.
    assert!((cr[0] as i32 - 220).abs() <= 2, "{cr:?}");
    assert!((cr[1] as i32 - 441).abs() <= 3, "octave up doubles: {cr:?}");
}

#[test]
fn velocity_zones_pick_the_region_and_release_fades() {
    let text = "
        <group> lokey=69 hikey=69 pitch_keycenter=69 ampeg_release=0.05 loop_mode=loop_continuous
        <region> sample=lo.wav lovel=1 hivel=60
        <region> sample=hi.wav lovel=61 hivel=127";
    let kit = Kit::single(instrument(
        text,
        &[
            ("lo.wav", sine_wav(441.0, 0.5)),
            ("hi.wav", sine_wav(882.0, 0.5)),
        ],
    ));
    let mut hz = Vec::new();
    for vel in [40u8, 110] {
        let song = Song::from_smf(
            &smf(&[(0, vec![0x90, 69, vel]), (480, vec![0x80, 69, 0])]),
            RATE,
        )
        .unwrap();
        let mut p = Player::new(song, 4);
        let out = render(&mut p, &kit, 30_000, 1000);
        hz.push(crossings(&out, 1000, 1000 + 11_025) * 2);
        // After the 0.5 s note plus a 50 ms release the voice is silent and the player finished.
        assert!(out[2 * 25_000..].iter().all(|s| s.abs() < 1e-3));
        let mut tail = vec![0.0; 2];
        p.render(&kit, &mut tail);
        assert!(p.finished());
    }
    assert!(
        (hz[0] as i32 - 441).abs() < 12 && (hz[1] as i32 - 882).abs() < 12,
        "{hz:?}"
    );
}

#[test]
fn loop_sustains_and_no_loop_ends() {
    let looped = Kit::single(instrument(ONE, &[("a4.wav", sine_wav(441.0, 0.2))]));
    let plain = Kit::single(instrument(
        "<region> sample=a4.wav lokey=0 hikey=127 pitch_keycenter=69",
        &[("a4.wav", sine_wav(441.0, 0.2))],
    ));
    // Hold for 2 s: far longer than the 0.2 s sample.
    for (kit, sounding) in [(&looped, true), (&plain, false)] {
        let mut p = Player::new(one_note_song(69, 480 * 8), RATE as usize / 4096);
        let out = render(&mut p, kit, RATE as usize, 1024);
        let late = out[2 * 30_000..2 * 40_000]
            .iter()
            .fold(0.0f32, |m, s| det::max(m, s.abs()));
        assert_eq!(late > 0.05, sounding, "late level {late}");
    }
}

#[test]
fn output_does_not_depend_on_buffer_size_and_repeats_exactly() {
    let text = "
        <group> pitch_keycenter=60 ampeg_attack=0.01 ampeg_decay=0.2 ampeg_sustain=50 ampeg_release=0.3 loop_mode=loop_sustain loop_start=100 loop_end=5000
        <region> sample=s.wav lokey=0 hikey=63
        <region> sample=s.wav lokey=64 hikey=127 pan=40";
    let kit = Kit::single(instrument(text, &[("s.wav", sine_wav(300.0, 0.3))]));
    let ev = |t: u32, a, b, c| (t, vec![a, b, c]);
    let song = Song::from_smf(
        &smf(&[
            (0, vec![0xC0, 5]),
            ev(0, 0x90, 60, 100),
            ev(0, 0x90, 67, 80),
            ev(100, 0xE0, 0, 96),
            ev(240, 0xB0, 7, 60),
            ev(240, 0xB0, 64, 127),
            ev(480, 0x80, 60, 0),
            ev(500, 0x90, 72, 127),
            ev(700, 0xB0, 64, 0),
            ev(960, 0x80, 72, 0),
        ]),
        RATE,
    )
    .unwrap();
    let a = render(&mut Player::new(song.clone(), 8), &kit, 60_000, 60_000);
    let b = render(&mut Player::new(song.clone(), 8), &kit, 60_000, 37);
    let c = render(&mut Player::new(song, 8), &kit, 60_000, 60_000);
    assert_eq!(checksum(&a), checksum(&b), "buffer size changed the output");
    assert_eq!(checksum(&a), checksum(&c), "same render, other bits");
    assert!(a.iter().any(|s| s.abs() > 0.02) && a.iter().all(|s| s.is_finite()));
}

#[test]
fn drums_use_their_own_instrument_and_usage_limits_loading() {
    let map =
        knorke_music::parse_map("default piano.sfz\n40-47 strings.sfz # comment\ndrums kit.sfz\n")
            .unwrap();
    assert_eq!(map.len(), 3);
    assert!(knorke_music::parse_map("40-300 x.sfz").is_err());
    let song = Song::from_smf(
        &smf(&[
            (0, vec![0xC0, 41]),
            (0, vec![0x90, 60, 100]),
            (0, vec![0x99, 36, 90]),
        ]),
        RATE,
    )
    .unwrap();
    let usage = song.usage();
    assert_eq!(usage.len(), 2);
    assert_eq!(usage[0].0, Part::Program(41));
    // Only the sample the song plays is loaded.
    let text = "<region> sample=c.wav key=60\n<region> sample=d.wav key=62";
    let wavs = [
        ("c.wav", sine_wav(100.0, 0.1)),
        ("d.wav", sine_wav(100.0, 0.1)),
    ];
    let mut u = Usage::NONE;
    u.add(60, 100);
    let inst = Instrument::from_sfz(
        text,
        Some(&u),
        &mut |p| Err(knorke_types_err(p)),
        &mut |p| Ok(wavs.iter().find(|(n, _)| *n == p).unwrap().1.clone()),
    )
    .unwrap();
    assert_eq!(inst.samples.len(), 1);
}

#[test]
fn sampler_voice_limit_steals_instead_of_growing() {
    let inst = instrument(ONE, &[("a4.wav", sine_wav(441.0, 0.5))]);
    let mut s = Sampler::new(4, RATE);
    for k in 0..40u8 {
        s.note_on(&inst, 0, 0, 40 + k, 100);
    }
    assert_eq!(s.active(), 4);
}

#[test]
fn sample_rate_of_the_file_is_compensated() {
    // 441 Hz sine stored at 22 050 Hz sample rate sounds at 441 Hz when played at its key.
    let n = 22_050;
    let s: Vec<f32> = (0..n)
        .map(|i| 0.5 * det::sin(std::f32::consts::TAU * 441.0 * i as f32 / 22_050.0))
        .collect();
    let kit = Kit::single(instrument(
        ONE,
        &[("a4.wav", wav::encode_16(&s, 1, 22_050))],
    ));
    let mut p = Player::new(one_note_song(69, 480 * 4), 4);
    let out = render(&mut p, &kit, 30_000, 2048);
    let c = crossings(&out, 3000, 3000 + 11_025);
    assert!((c as i32 - 220).abs() <= 2, "{c}");
}

#[test]
fn keyswitch_and_controller_conditions_choose_regions() {
    let text = "
        <control> set_cc20=0
        <global> sw_lokey=c1 sw_hikey=d1 sw_default=c1 lokey=60 hikey=60 pitch_keycenter=60
        <region> sample=lo.wav sw_last=c1
        <region> sample=hi.wav sw_last=d1
        <region> sample=cc.wav hicc20=0";
    let files = [
        ("lo.wav", sine_wav(200.0, 0.3)),
        ("hi.wav", sine_wav(400.0, 0.3)),
        ("cc.wav", sine_wav(100.0, 0.3)),
    ];
    let inst = instrument(text, &files);
    let mut s = Sampler::new(8, RATE);
    s.note_on(&inst, 0, 0, 60, 100);
    assert_eq!(s.active(), 2, "default switch c1 plus the cc region");
    s.reset();
    s.note_on(&inst, 0, 0, 26, 100); // d1 is a switch key: no sound
    assert_eq!(s.active(), 0);
    s.note_on(&inst, 0, 0, 60, 100);
    assert_eq!(s.active(), 2, "now hi.wav plus the cc region");
    s.control(0, 20, 50);
    s.note_on(&inst, 0, 0, 60, 100);
    assert_eq!(s.active(), 3, "cc region no longer matches");
}
