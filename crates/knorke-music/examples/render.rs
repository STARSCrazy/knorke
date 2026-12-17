//! Renders a MIDI file with an SFZ instrument set to a WAV file.
//!
//! `cargo run --release -p knorke-music --example render -- song.mid --sfz <file.sfz|kit dir> out.wav
//! [--rate 44100] [--voices 96] [--reverb 0.15] [--tail 3] [--peak 0.9]`
//!
//! The kit folder may hold a `kit.txt` (see `knorke_music::Kit`). Only the samples the song
//! needs are loaded. The mix is scaled so that its peak is `--peak` (0 turns that off) and a
//! level report is printed: the raw peak and overs before scaling, then peak, RMS, clipped
//! samples, the largest step between frames and the largest kink (second difference, a click
//! detector).

use knorke_music::{Kit, Player, Reverb, Song, wav};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    reason = "host tool: wall-clock timing of loading and rendering, level report outside the simulation"
)]
fn run() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let (mut midi, mut sfz, mut out) = (None, None, None);
    let (mut rate, mut voices, mut reverb, mut tail, mut peak) =
        (44_100u32, 96usize, 0.15f32, 3.0f32, 0.9f32);
    while let Some(a) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--sfz" => sfz = Some(PathBuf::from(value("--sfz")?)),
            "--rate" => rate = value("--rate")?.parse().map_err(|_| "bad --rate")?,
            "--voices" => voices = value("--voices")?.parse().map_err(|_| "bad --voices")?,
            "--reverb" => reverb = value("--reverb")?.parse().map_err(|_| "bad --reverb")?,
            "--tail" => tail = value("--tail")?.parse().map_err(|_| "bad --tail")?,
            "--peak" => peak = value("--peak")?.parse().map_err(|_| "bad --peak")?,
            _ if midi.is_none() => midi = Some(PathBuf::from(a)),
            _ => out = Some(PathBuf::from(a)),
        }
    }
    let (midi, sfz, out) = (
        midi.ok_or("usage: render song.mid --sfz <file.sfz|dir> out.wav")?,
        sfz.ok_or("--sfz <file.sfz|dir> is missing")?,
        out.ok_or("output .wav path is missing")?,
    );
    let song = Song::from_smf(&std::fs::read(&midi).map_err(|e| e.to_string())?, rate)
        .map_err(|e| e.to_string())?;
    let t = std::time::Instant::now();
    let kit = Kit::load(&sfz, &song).map_err(|e| e.to_string())?;
    let n: usize = kit.instruments.iter().map(|i| i.samples.len()).sum();
    let mib: usize = kit
        .instruments
        .iter()
        .flat_map(|i| &i.samples)
        .map(|s| s.data.len() * 4)
        .sum::<usize>()
        >> 20;
    eprintln!(
        "loaded {} instruments, {n} samples, {mib} MiB in {:.1} s",
        kit.instruments.len(),
        t.elapsed().as_secs_f32()
    );
    for (i, inst) in kit.instruments.iter().enumerate() {
        if !inst.missing.is_empty() {
            eprintln!(
                "instrument {i}: {} sample files missing, e.g. {}",
                inst.missing.len(),
                inst.missing[0]
            );
        }
    }

    let mut player = Player::new(song.clone(), voices);
    if reverb > 0.0 {
        player = player.with_reverb(Reverb::new(rate, 0.6, 0.4, reverb));
    }
    let t = std::time::Instant::now();
    let mut mix = player.bake(&kit, (tail * rate as f32) as u64);
    let secs = mix.len() as f32 / 2.0 / rate as f32;
    eprintln!(
        "rendered {secs:.1} s of audio in {:.2} s",
        t.elapsed().as_secs_f32()
    );

    let top = mix.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let over = mix.iter().filter(|s| s.abs() >= 1.0).count();
    eprintln!("raw mix: peak {top:.3}, {over} samples at or over full scale");
    if peak > 0.0 && top > 0.0 {
        let g = peak / top;
        mix.iter_mut().for_each(|s| *s *= g);
        eprintln!("normalised by {g:.3}");
    }
    let rms = (mix.iter().map(|s| s * s).sum::<f32>() / mix.len().max(1) as f32).sqrt();
    let clipped = mix.iter().filter(|s| s.abs() >= 1.0).count();
    let step = mix
        .chunks(2)
        .zip(mix.chunks(2).skip(1))
        .map(|(a, b)| (b[0] - a[0]).abs().max((b[1] - a[1]).abs()))
        .fold(0.0f32, f32::max);
    // A click is a kink: a jump the neighbours do not predict (second difference).
    let kink = mix
        .windows(6)
        .step_by(2)
        .map(|w| {
            (w[0] - 2.0 * w[2] + w[4])
                .abs()
                .max((w[1] - 2.0 * w[3] + w[5]).abs())
        })
        .fold(0.0f32, f32::max);
    eprintln!(
        "peak {:.3}  rms {:.3}  clipped {clipped}  max frame step {step:.3}  max kink {kink:.3}",
        mix.iter().fold(0.0f32, |m, s| m.max(s.abs())),
        rms
    );
    std::fs::write(&out, wav::encode_16(&mix, 2, rate)).map_err(|e| e.to_string())?;
    eprintln!("wrote {}", out.display());
    Ok(())
}
