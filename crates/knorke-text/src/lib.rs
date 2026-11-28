//! Text (ADR 0025): bitmap and TrueType fonts end in one form, [`Font`] – a coverage atlas
//! plus metrics per character. Layout and drawing exist once for both.
//!
//! [`layout`] writes pen positions into a buffer the caller keeps, so steady-state frames
//! allocate nothing (ADR 0006). [`draw_rgba8`] blends glyphs into an RGBA8 canvas on the CPU;
//! a GPU path uses the same atlas as a texture and lives with the module that draws.

#![no_std]
extern crate alloc;

mod font;
mod layout;
#[cfg(feature = "ttf")]
mod ttf;
pub mod ui;

pub use font::{BAD_GRID, Font, GlyphMetrics};
pub use layout::{Align, Glyph, Measure, Style, draw_rgba8, layout};
#[cfg(feature = "ttf")]
pub use ttf::{ATLAS_FULL, TTF};
