//! Contract: a game renders its music once with `knorke-music` (`Player::bake`) and plays it
//! in the `knorke-audio` mixer as stereo PCM on its music bus (ADR 0041 §9, ADR 0020). The two
//! crates do not know each other; the game holds the buffer.

use knorke_audio::{Bus, Command, Config, Mixer, Pcm, Play, SoundId, VoiceId};
use knorke_music::{Instrument, Kit, Player, Song, wav};

const RATE: u32 = 48_000;

/// Format 0, 480 ticks per quarter at 120 bpm: three notes.
fn smf() -> Vec<u8> {
    let mut t = vec![
        0x00, 0x90, 60, 100, //
        0x83, 0x60, 0x80, 60, 0, // after 480 ticks
        0x00, 0x90, 64, 90, //
        0x83, 0x60, 0x80, 64, 0, //
        0x00, 0x90, 67, 80, //
        0x83, 0x60, 0x80, 67, 0,
    ];
    t.extend([0, 0xFF, 0x2F, 0]);
    let mut f = b"MThd".to_vec();
    f.extend([0, 0, 0, 6, 0, 0, 0, 1, 0x01, 0xE0]);
    f.extend(b"MTrk");
    f.extend((t.len() as u32).to_be_bytes());
    f.extend(t);
    f
}

#[test]
fn baked_song_plays_through_the_mixer() {
    let tone: Vec<f32> = (0..24_000)
        .map(|i| ((i % 120) as f32 / 60.0) - 1.0)
        .collect();
    let bytes = wav::encode_16(&tone, 1, RATE);
    let sfz = "<region> sample=t.wav pitch_keycenter=60 ampeg_release=0.1 loop_mode=loop_continuous loop_start=0 loop_end=23999";
    let inst = Instrument::from_sfz(sfz, None, &mut |_| unreachable!(), &mut |_| {
        Ok(bytes.clone())
    })
    .unwrap();
    let kit = Kit::single(inst);
    let song = Song::from_smf(&smf(), RATE).unwrap();
    let music = Player::new(song.clone(), 8).bake(&kit, u64::from(RATE));
    let frames = music.len() / 2;
    assert!(
        frames as u64 >= song.length,
        "bake stopped before the song ended"
    );

    let mut mixer = Mixer::new(Config {
        rate: RATE,
        buses: 2,
        ..Config::default()
    });
    let sounds = [Pcm {
        samples: &music,
        rate: RATE,
        stereo: true,
    }];
    mixer.apply(Command::Play {
        voice: VoiceId(1),
        play: Play {
            sound: SoundId(0),
            bus: Bus(1),
            ..Play::default()
        },
    });
    let mut out = vec![0.0f32; music.len()];
    mixer.render(&sounds[..], &mut out);

    // Same signal up to the mixer's own gain: normalised correlation close to 1.
    let dot: f64 = music
        .iter()
        .zip(&out)
        .map(|(a, b)| f64::from(*a) * f64::from(*b))
        .sum();
    let norm = |x: &[f32]| {
        x.iter()
            .map(|s| {
                let v = f64::from(*s);
                v * v
            })
            .sum::<f64>()
            .sqrt()
    };
    let corr = dot / (norm(&music) * norm(&out));
    assert!(
        corr > 0.999,
        "mixer output differs from the baked song: correlation {corr}"
    );

    let mut after = vec![0.0f32; 2 * 256];
    mixer.render(&sounds[..], &mut after);
    assert_eq!(
        mixer.stats().voices,
        0,
        "music voice still playing after its end"
    );
}
