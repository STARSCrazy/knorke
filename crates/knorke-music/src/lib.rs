//! Sample-based music of the Knorke Engine (ADR 0041).
//!
//! Plays real recorded instruments (orchestra, piano, guitars, drums) from free sample
//! libraries in the SFZ format, driven by Standard MIDI files:
//!
//! - [`wav`] and [`flac`] decode sample files to [`Sample`].
//! - [`sfz`] parses SFZ text into [`Region`]s (key and velocity zones, loops, envelope);
//!   [`Instrument`] loads the samples they name, only those a [`Usage`] needs.
//! - [`Sampler`] is the voice engine: pitch by resampling (cubic interpolation), ADSR, loops,
//!   exclusive groups, sustain pedal, pitch bend, volume, expression, pan.
//! - [`Song`] reads Standard MIDI files (format 0 and 1) and places every event on an exact
//!   output frame; [`Player`] runs song, [`Kit`] (program to instrument) and sampler, with an
//!   optional [`Reverb`].
//!
//! Like `knorke-audio` this crate has no device and no thread: the host lends a stereo `f32`
//! buffer to [`Player::render`] (or [`Sampler::render`]) and decides what happens with it,
//! for example writing a WAV file, feeding a device callback, or lending a rendered stretch to
//! the `knorke-audio` mixer as PCM. Loading allocates and reads files; after that rendering
//! allocates nothing (contract test `no_alloc_music`). Output is deterministic: all state
//! advances per output frame, all math goes through `knorke_math::det`, and the result does
//! not depend on the sizes of the buffers the host passes.

pub mod flac;
mod instrument;
mod kit;
mod player;
mod reverb;
mod sample;
mod sampler;
pub mod sfz;
mod song;
pub mod wav;

pub use instrument::{Instrument, Usage};
pub use kit::{Kit, Target, parse_map};
pub use player::Player;
pub use reverb::Reverb;
pub use sample::{FLAC, IO, MIDI, SFZ, Sample, WAV};
pub use sampler::Sampler;
pub use sfz::{LoopMode, Region};
pub use song::{Event, Kind, Part, Song};
