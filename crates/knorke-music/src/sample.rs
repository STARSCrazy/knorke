//! Decoded sample data and the loader errors.

use knorke_types::{Diagnostic, DiagnosticCode};

/// A file is not a usable WAV file.
pub const WAV: DiagnosticCode = DiagnosticCode::new("knorke.music.wav");
/// A file is not a usable FLAC file.
pub const FLAC: DiagnosticCode = DiagnosticCode::new("knorke.music.flac");
/// An SFZ text or a kit map is broken.
pub const SFZ: DiagnosticCode = DiagnosticCode::new("knorke.music.sfz");
/// A MIDI file is broken or of an unsupported kind.
pub const MIDI: DiagnosticCode = DiagnosticCode::new("knorke.music.midi");
/// A file could not be read.
pub const IO: DiagnosticCode = DiagnosticCode::new("knorke.music.io");

pub(crate) fn err(code: DiagnosticCode, msg: impl Into<String>) -> Diagnostic {
    Diagnostic::error(code, msg)
}

/// Decoded PCM: `f32` in `-1..=1`, one or two interleaved channels.
#[derive(Clone, Debug, PartialEq)]
pub struct Sample {
    /// Sample rate in Hz.
    pub rate: u32,
    /// 1 or 2.
    pub channels: u8,
    /// Interleaved samples.
    pub data: Vec<f32>,
    /// Loop `(first, last)` frame (last inclusive) from the file's own loop chunk, if any.
    pub file_loop: Option<(u32, u32)>,
}

impl Sample {
    /// Number of frames.
    pub fn frames(&self) -> usize {
        self.data.len() / usize::from(self.channels)
    }
}
