//! Output palette and ordered (Bayer) dithering; the palette lives in `knorke-scene3d`, so the
//! GPU look pass looks colours up the same way.

pub(crate) use knorke_math::BAYER4;
pub(crate) use knorke_scene3d::palette::Palette;
