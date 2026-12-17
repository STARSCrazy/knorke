//! A loaded instrument: regions plus the sample data they play.

use crate::sample::{IO, Sample, err};
use crate::sfz::{self, Region};
use crate::{flac, wav};
use knorke_types::Diagnostic;
use std::collections::BTreeMap;
use std::path::Path;

/// Which keys and velocities a song plays, so that only needed samples are loaded (a piano
/// library is gigabytes; a song uses a fraction).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage {
    /// Keys played.
    pub keys: [bool; 128],
    /// Velocities played.
    pub vels: [bool; 128],
}

impl Usage {
    /// Nothing used yet.
    pub const NONE: Self = Self {
        keys: [false; 128],
        vels: [false; 128],
    };
    /// Everything used.
    pub const ALL: Self = Self {
        keys: [true; 128],
        vels: [true; 128],
    };

    /// Marks one note.
    pub fn add(&mut self, key: u8, vel: u8) {
        self.keys[usize::from(key & 127)] = true;
        self.vels[usize::from(vel & 127)] = true;
    }

    fn needs(&self, r: &Region) -> bool {
        let hit = |a: &[bool; 128], lo: u8, hi: u8| {
            a[usize::from(lo)..=usize::from(hi).min(127)].contains(&true)
        };
        hit(&self.keys, r.lokey, r.hikey) && hit(&self.vels, r.lovel, r.hivel)
    }
}

/// Regions and samples of one SFZ instrument.
#[derive(Clone, Debug)]
pub struct Instrument {
    /// Decoded samples (shared between regions).
    pub samples: Vec<Sample>,
    /// Regions; those whose sample is not loaded have `sample_index == None` and stay silent.
    pub regions: Vec<Region>,
    /// Sample files named by regions that were needed but could not be read.
    pub missing: Vec<String>,
    /// Controller start values (`set_ccN`); all other controllers start at 0.
    pub cc_default: [u8; 128],
    /// Keyswitch key range; those keys select articulations and sound nothing.
    pub sw_range: Option<(u8, u8)>,
    /// Keyswitch active at the start.
    pub sw_default: Option<u8>,
}

impl Instrument {
    /// Builds an instrument from SFZ `text`. `read_text` serves `#include`s, `read_bytes`
    /// serves sample files by the path written in the SFZ. Only regions that `usage`
    /// needs are loaded (`None`: all).
    pub fn from_sfz(
        text: &str,
        usage: Option<&Usage>,
        read_text: &mut dyn FnMut(&str) -> Result<String, Diagnostic>,
        read_bytes: &mut dyn FnMut(&str) -> Result<Vec<u8>, Diagnostic>,
    ) -> Result<Self, Diagnostic> {
        let sfz::Parsed {
            mut regions,
            set_cc,
            sw_range,
            sw_default,
        } = sfz::parse(text, read_text)?;
        let mut cc_default = [0u8; 128];
        for (n, v) in set_cc {
            cc_default[usize::from(n)] = v;
        }
        let mut samples = Vec::new();
        let mut index: BTreeMap<String, Option<usize>> = BTreeMap::new();
        let mut missing = Vec::new();
        for r in &mut regions {
            // `*silence`, `*sine` and the other generators are not samples.
            if r.sample.starts_with('*') || usage.is_some_and(|u| !u.needs(r)) {
                continue;
            }
            let slot = match index.get(&r.sample) {
                Some(s) => *s,
                None => {
                    let slot = match read_bytes(&r.sample) {
                        Ok(bytes) => {
                            samples.push(decode(&r.sample, &bytes).map_err(|e| {
                                err(e.code, format!("{}: {}", r.sample, e.message))
                            })?);
                            Some(samples.len() - 1)
                        }
                        Err(_) => {
                            missing.push(r.sample.clone());
                            None
                        }
                    };
                    index.insert(r.sample.clone(), slot);
                    slot
                }
            };
            r.sample_index = slot;
        }
        if !missing.is_empty() && samples.is_empty() {
            return Err(err(
                IO,
                format!("no sample could be loaded, first missing: {}", missing[0]),
            ));
        }
        Ok(Self {
            samples,
            regions,
            missing,
            cc_default,
            sw_range,
            sw_default,
        })
    }

    /// Loads an `.sfz` file; sample paths are relative to the file.
    pub fn load_sfz(path: &Path, usage: Option<&Usage>) -> Result<Self, Diagnostic> {
        let dir = path.parent().unwrap_or(Path::new("."));
        let text = read_to_string(path)?;
        let mut inc = |p: &str| read_to_string(&dir.join(p));
        let mut bytes = |p: &str| {
            let full = dir.join(p);
            std::fs::read(&full).map_err(|e| err(IO, format!("{}: {e}", full.display())))
        };
        Self::from_sfz(&text, usage, &mut inc, &mut bytes)
    }
}

fn read_to_string(path: &Path) -> Result<String, Diagnostic> {
    std::fs::read_to_string(path).map_err(|e| err(IO, format!("{}: {e}", path.display())))
}

fn decode(name: &str, bytes: &[u8]) -> Result<Sample, Diagnostic> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".wav") {
        wav::decode(bytes)
    } else if lower.ends_with(".flac") {
        flac::decode(bytes)
    } else {
        Err(err(
            IO,
            format!("{name}: only .wav and .flac samples are supported"),
        ))
    }
}
