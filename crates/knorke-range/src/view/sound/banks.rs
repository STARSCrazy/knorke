//! Optional local voice banks. All file access and envelope analysis happen
//! before opening the device. Playback uses two existing mixer voices.
use super::{Cue, HELD_AIR, Performance, RATE, actor_layers, breath, clips};
use knorke_audio::Command;
use knorke_integration::performance::Style;
use std::{io, path::Path};

const NAMES: [&str; 6] = ["voice0", "voice1", "voice2", "long0", "long1", "long2"];
type Levels = [[f32; 12]; 6];

// Calculate the ten-bin articulation curve once, outside the audio callback.
fn read_take(file: &Path, expected: usize) -> io::Result<(Vec<f32>, [f32; 12])> {
    let mut levels = [0.; 12];
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "{}: expected {expected} non-silent mono PCM samples at 48 kHz",
                file.display()
            ),
        )
    };
    let mut stream = std::fs::File::open(file)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", file.display())))?;
    if stream.metadata()?.len() != (2 * expected) as u64 {
        return Err(invalid());
    }
    let mut bytes = vec![0; 2 * expected];
    io::Read::read_exact(&mut stream, &mut bytes)?;
    let pcm = breath(&bytes);
    let mut peak = 0_f32;
    for (j, bin) in pcm.chunks_exact(expected / 10).enumerate() {
        let power = bin.iter().map(|x| x * x).sum::<f32>().sqrt();
        levels[j + 1] = power;
        peak = peak.max(power);
    }
    if peak < 0.001 {
        return Err(invalid());
    }
    for x in &mut levels {
        *x /= peak;
    }
    Ok((pcm, levels))
}

/// One built-in bank and zero or more user-selected local directories.
#[derive(Default)]
pub struct Banks {
    custom: Vec<Levels>,
    selected: usize,
    style: Style,
    soft: Option<u32>,
}

impl Banks {
    /// Load paths in platform search-path syntax, defaulting to embedded audio.
    pub fn configured() -> io::Result<(Self, Vec<Vec<f32>>)> {
        let paths = std::env::var_os("KNORKE_VOICE_BANKS").unwrap_or_default();
        let (mut banks, data) =
            Self::load(std::env::split_paths(&paths).filter(|p| !p.as_os_str().is_empty()))?;
        banks.style = match std::env::var("KNORKE_REACTION").as_deref() {
            Ok("quiet") => Style::Quiet,
            Ok("expressive") => Style::Expressive,
            Ok("balanced" | "") | Err(std::env::VarError::NotPresent) => Style::Balanced,
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "KNORKE_REACTION must be balanced, quiet or expressive",
                ));
            }
        };
        Ok((banks, data))
    }

    /// Reject malformed banks before installing any sounds on the device.
    pub fn load(
        paths: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> io::Result<(Self, Vec<Vec<f32>>)> {
        let mut sounds = Vec::from(clips());
        let mut custom = Vec::new();
        for path in paths {
            let mut levels = [[0.; 12]; 6];
            let mut takes = Vec::new();
            for (i, name) in NAMES.iter().enumerate() {
                let file = path.as_ref().join(format!("{name}.pcm"));
                let cue = if i < 3 { Cue::Pant } else { Cue::Held };
                let expected = (cue.tone_duration(i % 3) * RATE as f32).round() as usize;
                let (pcm, envelope) = read_take(&file, expected)?;
                levels[i] = envelope;
                takes.push(pcm);
            }
            // The first twelve IDs are shared ambience, reflexes and air.
            // Append just the 15 voiced layers per additional bank.
            for cue in super::BREATHS.into_iter().chain([Cue::Held]) {
                let first = if cue == Cue::Held { 3 } else { 0 };
                for (i, take) in takes[first..first + 3].iter().enumerate() {
                    // A softer performance of the same articulation can stand
                    // in for the short exhale. Retain the same mixer IDs, pause
                    // and jaw contour. Older banks need no additional files.
                    if cue == Cue::Puff {
                        let alt = path.as_ref().join(format!("puff{i}.pcm"));
                        if alt.try_exists()? {
                            let (pcm, curve) = read_take(&alt, take.len())?;
                            if curve
                                .iter()
                                .zip(levels[i])
                                .any(|(a, b)| (a - b).abs() > 0.05)
                            {
                                return Err(io::Error::new(
                                    io::ErrorKind::InvalidData,
                                    format!(
                                        "{}: amplitude contour differs from voice{i}.pcm",
                                        alt.display()
                                    ),
                                ));
                            }
                            sounds.push(super::padded(cue, &pcm));
                            continue;
                        }
                    }
                    sounds.push(super::padded(cue, take));
                }
            }
            custom.push(levels);
        }
        let selected = usize::from(!custom.is_empty());
        // Append once per mixer, independent of the number of voice banks.
        let soft = Some(sounds.len() as u32);
        sounds.extend([
            breath(include_bytes!("../../../assets/breath/pant-soft.pcm")),
            breath(include_bytes!("../../../assets/breath/puff-soft.pcm")),
            breath(include_bytes!("../../../assets/breath/breath-soft.pcm")),
            breath(include_bytes!("../../../assets/breath/breath-light.pcm")),
            breath(include_bytes!("../../../assets/breath/breath-low.pcm")),
        ]);
        Ok((
            Self {
                soft,
                custom,
                selected,
                style: Style::Balanced,
            },
            sounds,
        ))
    }

    /// Select the next bank for subsequent cues. Zero is the built-in voice.
    pub fn cycle(&mut self) -> usize {
        self.selected = (self.selected + 1) % (1 + self.custom.len());
        self.selected
    }

    /// Switch delivery independently of the voice bank.
    pub fn next_style(&mut self) -> Style {
        self.style = match self.style {
            Style::Balanced => Style::Quiet,
            Style::Quiet => Style::Expressive,
            Style::Expressive => Style::Balanced,
        };
        self.style
    }

    /// Apply at character initialization and after switching banks.
    pub fn bind(&self, actor: &mut Performance) {
        actor.style = self.style;
        actor.contours = self.selected.checked_sub(1).map(|i| self.custom[i]);
    }

    /// Choose a quieter intake beneath voiced accents and during recovery.
    /// F9 changes only the voice. No extra mixer voice or random clock is needed.
    pub fn commands(&self, cue: Cue, actor: &Performance) -> [Command; 2] {
        let mut commands = actor_layers(cue, actor);
        let (air, tone, _) = actor.layers();
        if let Some(first) = self.soft
            && let Command::Play { play, .. } = &mut commands[0]
        {
            // Do not let the recorded exhale double the consonant-like attack
            // of a short take. A sigh already contains its own voiced release.
            match cue {
                Cue::Pant | Cue::Puff => {
                    if tone > 0. || air < 0.64 {
                        play.sound.0 = first + u32::from(cue == Cue::Puff);
                    }
                    play.gain *= if tone > 0. { 0.67 } else { 0.78 };
                }
                Cue::Breath => {
                    // Consecutive breaths can have almost identical pitch.
                    // Rotate the recordings without changing their timing.
                    let take = actor.breath_take();
                    if take != 0 {
                        play.sound.0 = first + 1 + u32::from(take);
                    }
                    play.gain *= [0.26, 0.63, 0.70, 0.58][usize::from(take)];
                }
                Cue::Sigh => play.gain *= 0.70,
                _ => {}
            }
        }
        if self.selected > 0
            && let Command::Play { play, .. } = &mut commands[1]
        {
            let id = play.sound.0 as usize;
            let index = id - 12 - usize::from(id > HELD_AIR);
            play.sound.0 = (28 + (self.selected - 1) * 15 + index) as u32;
            if cue == Cue::Sigh {
                play.gain *= 0.32;
            }
        }
        commands
    }
}
