//! Text in the 3D world: signs, names over heads, numbers that rise from a hit.

use knorke_math::{Srgba8, Vec3};
use knorke_scene3d::blend::BLEND_ALPHA;
use knorke_scene3d::sprite::{SPRITE_BILLBOARD, SPRITE_NO_SHADOW, Sprite};
use knorke_scene3d::texture::Texture;
use knorke_text::{Font, Style, draw_rgba8, layout};

/// A text as a picture that is transparent around the letters.
#[derive(Clone, Debug)]
pub struct Sign {
    /// For [`Textures::add`](knorke_scene3d::Textures::add).
    pub texture: Texture,
    /// Its width against its height.
    pub shape: f32,
    /// The height of a line against that of the picture.
    line: f32,
}

impl Sign {
    /// Draws `text` in `color`, with a rim of `rim.0` texels in `rim.1` around the letters (0 = none). `font` should
    /// be about as large as the text gets on the screen. `None` if nothing shows.
    pub fn new(
        font: &Font,
        text: &str,
        style: &Style,
        color: Srgba8,
        rim: (u8, Srgba8),
    ) -> Option<Self> {
        let mut glyphs = Vec::new();
        let size = layout(font, text, style, &mut glyphs);
        // room for the rim, and one texel so that no edge is cut when it is seen from the side
        let wide = i32::from(rim.0);
        let edge = wide + 1;
        let [w, h] = [size.width, size.height].map(|v| (v + 2 * edge) as u32);
        if glyphs.is_empty() {
            return None;
        }
        // what is transparent mixes into the edges from afar
        let around = if wide > 0 { rim.1 } else { color };
        let clear = [around.r, around.g, around.b, 0];
        let mut canvas = clear.repeat((w * h) as usize);
        let mut lay = |at: [i32; 2], c: Srgba8| {
            draw_rgba8(&mut canvas, (w, h), font, &glyphs, at, [c.r, c.g, c.b, c.a]);
        };
        for y in -wide..=wide {
            for x in -wide..=wide {
                if x * x + y * y <= wide * wide + wide && (x, y) != (0, 0) {
                    lay([edge + x, edge + y], rim.1);
                }
            }
        }
        lay([edge; 2], color);
        Some(Self {
            texture: Texture::from_rgba(w as usize, h as usize, &canvas)?.smoothed(),
            shape: w as f32 / h as f32,
            line: font.line_height() as f32 / h as f32,
        })
    }

    /// The sign as `texture` with its bottom centre at `at`, turned to the eye, its lines `line` world units high.
    pub fn sprite(&self, texture: i32, at: Vec3, line: f32) -> Sprite {
        let height = line / self.line;
        Sprite {
            position: at,
            width: height * self.shape,
            height,
            texture,
            flags: SPRITE_BILLBOARD | SPRITE_NO_SHADOW,
            yaw: 0.0,
            light: 1.0,
            tag: 0,
            alpha: 1.0,
            blend: BLEND_ALPHA,
        }
    }
}
