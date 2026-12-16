//! A kit: which instrument plays which General MIDI program, and which plays the drums.
//!
//! A kit folder holds `.sfz` files and, for several instruments, a text file `kit.txt`:
//!
//! ```text
//! # program range or `default` or `drums`, then the .sfz file (relative to this file)
//! default piano/piano.sfz
//! 40-44   strings/violin.sfz
//! 24-31   guitar.sfz
//! drums   drums.sfz
//! ```
//!
//! A single `.sfz` file (or a folder with only one) plays every channel.

use crate::instrument::{Instrument, Usage};
use crate::sample::{IO, SFZ, err};
use crate::song::{Part, Song};
use knorke_types::Diagnostic;
use std::path::{Path, PathBuf};

const NONE: u16 = u16::MAX;

/// Instruments and the program to instrument table.
#[derive(Debug)]
pub struct Kit {
    /// The loaded instruments; pass this slice to [`crate::Player::render`].
    pub instruments: Vec<Instrument>,
    programs: Vec<u16>,
    drums: u16,
}

/// One line of `kit.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Programs `from..=to`.
    Programs(u8, u8),
    /// Everything not named otherwise.
    Default,
    /// Channel 10.
    Drums,
}

/// Parses `kit.txt`.
pub fn parse_map(text: &str) -> Result<Vec<(Target, String)>, Diagnostic> {
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let bad = || {
            err(
                SFZ,
                format!(
                    "kit.txt line {}: expected `<programs|default|drums> <file.sfz>`",
                    n + 1
                ),
            )
        };
        let (what, file) = line.split_once(char::is_whitespace).ok_or_else(bad)?;
        let target = match what {
            "default" => Target::Default,
            "drums" => Target::Drums,
            r => {
                let (a, b) = r.split_once('-').unwrap_or((r, r));
                let (a, b) = (
                    a.parse::<u8>().map_err(|_| bad())?,
                    b.parse::<u8>().map_err(|_| bad())?,
                );
                if a > b || b > 127 {
                    return Err(bad());
                }
                Target::Programs(a, b)
            }
        };
        out.push((target, file.trim().to_string()));
    }
    Ok(out)
}

impl Default for Kit {
    fn default() -> Self {
        Self {
            instruments: Vec::new(),
            programs: vec![NONE; 128],
            drums: NONE,
        }
    }
}

impl Kit {
    /// A kit in which `instrument` plays every channel.
    pub fn single(instrument: Instrument) -> Self {
        Self {
            instruments: vec![instrument],
            programs: vec![0; 128],
            drums: 0,
        }
    }

    /// Loads the instruments `song` needs from `path`: an `.sfz` file or a kit folder. Only the
    /// samples of keys and velocities the song plays are read.
    pub fn load(path: &Path, song: &Song) -> Result<Self, Diagnostic> {
        let usage = song.usage();
        if path.is_file() {
            let mut all = Usage::NONE;
            for (_, u) in &usage {
                merge(&mut all, u);
            }
            return Ok(Self::single(Instrument::load_sfz(path, Some(&all))?));
        }
        let map_path = path.join("kit.txt");
        let map = if map_path.is_file() {
            let text = std::fs::read_to_string(&map_path)
                .map_err(|e| err(IO, format!("{}: {e}", map_path.display())))?;
            parse_map(&text)?
        } else {
            let mut sfz: Vec<PathBuf> = std::fs::read_dir(path)
                .map_err(|e| err(IO, format!("{}: {e}", path.display())))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sfz")))
                .collect();
            sfz.sort();
            match sfz.as_slice() {
                [one] => vec![(
                    Target::Default,
                    one.file_name().unwrap().to_string_lossy().into_owned(),
                )],
                _ => {
                    return Err(err(
                        SFZ,
                        format!(
                            "{}: no kit.txt and not exactly one .sfz file",
                            path.display()
                        ),
                    ));
                }
            }
        };
        Self::from_map(&map, &usage, |f, u| {
            Instrument::load_sfz(&path.join(f), Some(u))
        })
    }

    /// Builds a kit from a parsed map. `load` reads a file with the usage the song needs.
    fn from_map(
        map: &[(Target, String)],
        usage: &[(Part, Usage)],
        load: impl Fn(&str, &Usage) -> Result<Instrument, Diagnostic>,
    ) -> Result<Self, Diagnostic> {
        let mut kit = Self::default();
        let default_file = map
            .iter()
            .find(|(t, _)| *t == Target::Default)
            .map(|(_, f)| f.as_str());
        let file_of = |part: Part| -> Option<&str> {
            match part {
                Part::Drums => map
                    .iter()
                    .find(|(t, _)| *t == Target::Drums)
                    .map(|(_, f)| f.as_str())
                    .or(default_file),
                Part::Program(p) => map
                    .iter()
                    .rev()
                    .find(|(t, _)| matches!(t, Target::Programs(a, b) if (*a..=*b).contains(&p)))
                    .map(|(_, f)| f.as_str())
                    .or(default_file),
            }
        };
        // Usage per file, in first-use order.
        let mut files: Vec<(String, Usage)> = Vec::new();
        for (part, u) in usage {
            if let Some(f) = file_of(*part) {
                match files.iter_mut().find(|(n, _)| n == f) {
                    Some((_, all)) => merge(all, u),
                    None => files.push((f.to_string(), u.clone())),
                }
            }
        }
        for (f, u) in &files {
            kit.instruments.push(load(f, u)?);
        }
        let index = |f: &str| {
            files
                .iter()
                .position(|(n, _)| n == f)
                .map_or(NONE, |i| i as u16)
        };
        for p in 0..128u8 {
            kit.programs[usize::from(p)] = file_of(Part::Program(p)).map_or(NONE, index);
        }
        kit.drums = file_of(Part::Drums).map_or(NONE, index);
        Ok(kit)
    }

    /// The instrument index for a part, or `None` if the kit has no instrument for it.
    pub fn instrument_for(&self, part: Part) -> Option<usize> {
        let i = match part {
            Part::Drums => self.drums,
            Part::Program(p) => self.programs[usize::from(p & 127)],
        };
        (i != NONE).then_some(usize::from(i))
    }
}

fn merge(into: &mut Usage, from: &Usage) {
    for i in 0..128 {
        into.keys[i] |= from.keys[i];
        into.vels[i] |= from.vels[i];
    }
}
