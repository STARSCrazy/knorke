//! Contract: after loading, playing a song allocates nothing – notes, voice stealing, the
//! pedal, pitch bend, loops, exclusive groups, reverb and rendering in odd buffer sizes
//! (ADR 0041, ADR 0006). Own test binary with a single test, so the process-wide allocation
//! counter is not disturbed by other tests.

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use knorke_math::det;
use knorke_music::{Instrument, Kit, Player, Reverb, Song, wav};

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Format 0 file, 480 ticks per quarter: many overlapping notes, program changes, pedal,
/// bend, volume and a drum hit on channel 10.
fn smf() -> Vec<u8> {
    let mut ev: Vec<(u32, Vec<u8>)> = vec![(0, vec![0xC0, 3])];
    for i in 0..300u32 {
        let t = i * 60;
        let key = 36 + (i * 7 % 48) as u8;
        ev.push((t, vec![0x90, key, 40 + (i % 80) as u8]));
        ev.push((t + 200, vec![0x80, key, 0]));
        if i % 20 == 0 {
            ev.push((t, vec![0xB0, 64, 127]));
            ev.push((t + 100, vec![0xB0, 64, 0]));
            ev.push((t, vec![0xE0, 0, 80]));
            ev.push((t, vec![0xB0, 7, 60 + (i % 40) as u8]));
        }
        if i % 3 == 0 {
            ev.push((t, vec![0x99, 42, 100]));
            ev.push((t + 30, vec![0x89, 42, 0]));
        }
    }
    ev.sort_by_key(|e| e.0);
    let mut t = Vec::new();
    let mut last = 0;
    for (tick, b) in &ev {
        let d = tick - last;
        last = *tick;
        assert!(d < 128);
        t.push(d as u8);
        t.extend(b);
    }
    t.extend([0, 0xFF, 0x2F, 0]);
    let mut f = b"MThd".to_vec();
    f.extend([0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0]);
    f.extend(b"MTrk");
    f.extend((t.len() as u32).to_be_bytes());
    f.extend(t);
    f
}

#[test]
fn song_playback_allocates_nothing() {
    let rate = 44_100;
    let tone: Vec<f32> = (0..20_000)
        .map(|i| ((i % 100) as f32 / 50.0) - 1.0)
        .collect();
    let bytes = wav::encode_16(&tone, 1, rate);
    let sfz = "
        <group> lokey=0 hikey=127 pitch_keycenter=60 ampeg_attack=0.01 ampeg_decay=0.1 ampeg_sustain=60 ampeg_release=0.2 loop_mode=loop_sustain loop_start=500 loop_end=15000
        <region> sample=t.wav
        <region> sample=t.wav pan=50 tune=7
        <group> lokey=42 hikey=42 loop_mode=one_shot group=1 off_by=1
        <region> sample=t.wav";
    let inst = Instrument::from_sfz(sfz, None, &mut |_| unreachable!(), &mut |_| {
        Ok(bytes.clone())
    })
    .unwrap();
    let kit = Kit::single(inst);
    let song = Song::from_smf(&smf(), rate).unwrap();
    let mut player = Player::new(song, 16).with_reverb(Reverb::new(rate, 0.6, 0.4, 0.2));
    let mut out = vec![0.0f32; 2 * 997];

    let before = allocations();
    let mut rendered = 0usize;
    let mut peak = 0.0f32;
    while !player.finished() && rendered < 4_000_000 {
        player.render(&kit, &mut out);
        rendered += 997;
        peak = out.iter().fold(peak, |m, s| det::max(m, s.abs()));
    }
    assert_eq!(allocations() - before, 0, "music allocated while rendering");
    assert!(peak > 0.01 && peak.is_finite(), "peak {peak}");
    assert!(player.finished(), "not finished after {rendered} frames");
}
