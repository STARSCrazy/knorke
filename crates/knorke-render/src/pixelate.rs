//! Hand-drawn look for detailed meshes: a frame rendered `factor` times too large is reduced to a
//! small sprite the way a pixel artist would draw it (ADR 0029).
//!
//! Rendering a high-poly mesh directly at sprite size lets every pixel hit a random detail, which
//! reads as noise. Here the large frame is reduced block by block instead:
//!
//! 1. local contrast on lightness (unsharp mask), so bulges and hollows still read when small;
//! 2. tone: gain and gamma (hand-drawn sprites are brighter and harder than a lit render);
//! 3. block reduction: mean of the object texels, but a block with a clearly darker minority
//!    (eyes, folds, joints) takes the mean of its darkest quarter, so dark features survive;
//! 4. chroma scaled to a target (the reference sprite's median chroma), because the palette
//!    lookup otherwise drifts to grey-browns;
//! 5. palette lookup in Oklab with a light ordered dither on lightness;
//! 6. a darker rim at the bottom and sides of the silhouette.
//!
//! Empty texels (infinite depth) stay transparent. The reduction runs on its own reused buffers;
//! after the first frame of a size it does not allocate.

use knorke_math::{BAYER4, det};

/// Settings of [`Pixelate`]. `Default` is the setting tuned on the Wizardry fountain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelateOptions {
    /// Large texels per sprite pixel along each axis (the frame is `factor` times the sprite).
    pub factor: usize,
    /// Radius of the local contrast blur in large texels (0 = no local contrast).
    pub contrast_radius: usize,
    /// Strength of the local contrast.
    pub contrast: f32,
    /// Brightness gain before the gamma.
    pub gain: f32,
    /// Gamma on the sRGB values (< 1 brightens the mid tones).
    pub gamma: f32,
    /// Luma gap (0..1) between block mean and its darkest quarter from which the dark quarter
    /// wins; 0 or less = plain mean.
    pub feature: f32,
    /// Median Oklab chroma the object is scaled to; 0 = keep the chroma.
    pub target_chroma: f32,
    /// Ordered dither amplitude on Oklab lightness (0 = none).
    pub dither: f32,
    /// Darkening of the bottom and side rim of the silhouette (0..1).
    pub rim: f32,
}

impl Default for PixelateOptions {
    fn default() -> Self {
        PixelateOptions {
            factor: 4,
            contrast_radius: 6,
            contrast: 1.6,
            gain: 1.25,
            gamma: 0.85,
            feature: 0.12,
            target_chroma: 0.0,
            dither: 0.04,
            rim: 0.55,
        }
    }
}

/// The reduction with its reused buffers.
#[derive(Default)]
pub struct Pixelate {
    /// Graded large frame, sRGB 0..1.
    big: Vec<[f32; 3]>,
    /// Lightness of the large frame and its blur (and the blur's half step).
    luma: Vec<f32>,
    blur: Vec<f32>,
    tmp: Vec<f32>,
    kernel: Vec<f32>,
    /// Reduced colour per sprite pixel and whether it is covered by the object.
    small: Vec<[f32; 3]>,
    cover: Vec<bool>,
    chroma: Vec<f32>,
    /// Palette as given and in Oklab.
    palette: Vec<u8>,
    palette_lab: Vec<[f32; 3]>,
}

fn luma(c: [f32; 3]) -> f32 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        det::pow((c + 0.055) / 1.055, 2.4)
    }
}

/// sRGB (0..1) to Oklab.
pub fn oklab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(to_linear);
    let l = det::cbrt(0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_99 * b);
    let m = det::cbrt(0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b);
    let s = det::cbrt(0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b);
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// Median Oklab chroma of the opaque texels of an RGBA image: the `target_chroma` of a
/// reference sprite. `None` if no texel is opaque.
pub fn median_chroma(rgba: &[u8]) -> Option<f32> {
    let mut c: Vec<f32> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 0)
        .map(|p| {
            let [_, a, b] = oklab([p[0], p[1], p[2]].map(|v| v as f32 / 255.0));
            det::hypot(a, b)
        })
        .collect();
    if c.is_empty() {
        return None;
    }
    c.sort_by(f32::total_cmp);
    Some(c[c.len() / 2])
}

impl Pixelate {
    /// Reduces `rgba`/`depth` (`width` × `height`, as `Renderer::rgba`/`depth` hand them out)
    /// to `out` (RGBA, `width / factor` × `height / factor`) with the colours of `palette`
    /// (RGB triples). False if the sizes do not fit or the palette is empty; `out` is unchanged
    /// then.
    pub fn run(
        &mut self,
        rgba: &[u8],
        depth: &[f32],
        width: usize,
        height: usize,
        palette: &[u8],
        o: &PixelateOptions,
        out: &mut [u8],
    ) -> bool {
        let k = o.factor.max(1);
        let (sw, sh) = (width / k, height / k);
        let n = width * height;
        if rgba.len() != n * 4
            || depth.len() != n
            || out.len() != sw * sh * 4
            || palette.len() < 3
            || !palette.len().is_multiple_of(3)
        {
            return false;
        }
        self.set_palette(palette);
        self.grade(rgba, depth, width, height, o);
        self.reduce(depth, width, sw, sh, k, o.feature);
        self.write(sw, sh, o, out);
        true
    }

    fn set_palette(&mut self, palette: &[u8]) {
        if self.palette != palette {
            self.palette.clear();
            self.palette.extend_from_slice(palette);
            self.palette_lab.clear();
            self.palette_lab.extend(
                palette
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|c| oklab(c.map(|v| v as f32 / 255.0))),
            );
        }
    }

    /// Steps 1 and 2 on the large frame.
    fn grade(&mut self, rgba: &[u8], depth: &[f32], w: usize, h: usize, o: &PixelateOptions) {
        let n = w * h;
        self.big.clear();
        self.big.extend(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .map(|p| [p[0], p[1], p[2]].map(|v| v as f32 / 255.0)),
        );
        if o.contrast_radius > 0 && o.contrast != 0.0 {
            // Empty texels take the object's mean, so the blur does not pull dark sky into the rim.
            let (mut sum, mut count) = (0.0f32, 0usize);
            for (c, d) in self.big.iter().zip(depth) {
                if d.is_finite() {
                    sum += luma(*c);
                    count += 1;
                }
            }
            let fill = if count > 0 { sum / count as f32 } else { 0.0 };
            self.luma.clear();
            self.luma.extend(
                self.big
                    .iter()
                    .zip(depth)
                    .map(|(c, d)| if d.is_finite() { luma(*c) } else { fill }),
            );
            let r = o.contrast_radius;
            self.kernel.clear();
            self.kernel.extend((0..=3 * r).map(|i| {
                let x = i as f32 / r as f32;
                det::exp(-0.5 * x * x)
            }));
            let norm = self.kernel[0] + 2.0 * self.kernel[1..].iter().sum::<f32>();
            self.kernel.iter_mut().for_each(|v| *v /= norm);
            blur_pass(&self.luma, &mut self.tmp, w, h, &self.kernel, 1, w);
            blur_pass(&self.tmp, &mut self.blur, w, h, &self.kernel, w, h);
            for i in 0..n {
                let d = (self.luma[i] - self.blur[i]) * o.contrast;
                self.big[i] = self.big[i].map(|v| (v + d).clamp(0.0, 1.0));
            }
        }
        for c in &mut self.big {
            *c = c.map(|v| det::pow((v * o.gain).clamp(0.0, 1.0), o.gamma));
        }
    }

    /// Step 3.
    fn reduce(&mut self, depth: &[f32], w: usize, sw: usize, sh: usize, k: usize, feature: f32) {
        self.small.clear();
        self.cover.clear();
        let mut block: [([f32; 3], f32); 64] = [([0.0; 3], 0.0); 64];
        for sy in 0..sh {
            for sx in 0..sw {
                let mut cnt = 0usize;
                let mut sum = [0.0f32; 3];
                for y in sy * k..sy * k + k {
                    for x in sx * k..sx * k + k {
                        let i = y * w + x;
                        if !depth[i].is_finite() {
                            continue;
                        }
                        let c = self.big[i];
                        sum = std::array::from_fn(|j| sum[j] + c[j]);
                        if cnt < block.len() {
                            block[cnt] = (c, luma(c));
                        }
                        cnt += 1;
                    }
                }
                self.cover.push(cnt * 2 >= k * k);
                if cnt == 0 {
                    self.small.push([0.0; 3]);
                    continue;
                }
                let mean = sum.map(|v| v / cnt as f32);
                let kept = cnt.min(block.len());
                let dark_n = (kept / 4).max(1);
                let b = &mut block[..kept];
                b.sort_by(|a, c| a.1.total_cmp(&c.1));
                let dark = b[..dark_n]
                    .iter()
                    .fold([0.0f32; 3], |a, (c, _)| {
                        std::array::from_fn(|j| a[j] + c[j])
                    })
                    .map(|v| v / dark_n as f32);
                let pick = feature > 0.0 && luma(mean) - luma(dark) > feature;
                self.small.push(if pick { dark } else { mean });
            }
        }
    }

    /// Step 4: factor that brings the median chroma of the covered pixels to `target`.
    fn chroma_factor(&mut self, target: f32) -> f32 {
        self.chroma.clear();
        if target <= 0.0 {
            return 1.0;
        }
        for (c, cov) in self.small.iter().zip(&self.cover) {
            if *cov {
                let [_, a, b] = oklab(*c);
                self.chroma.push(det::hypot(a, b));
            }
        }
        if self.chroma.is_empty() {
            return 1.0;
        }
        let mid = self.chroma.len() / 2;
        let m = *self.chroma.select_nth_unstable_by(mid, f32::total_cmp).1;
        if m > 1e-4 { target / m } else { 1.0 }
    }

    fn nearest(&self, lab: [f32; 3]) -> usize {
        let mut best = (f32::INFINITY, 0);
        for (i, p) in self.palette_lab.iter().enumerate() {
            let d = [p[0] - lab[0], (p[1] - lab[1]) * 1.6, (p[2] - lab[2]) * 1.6];
            let d = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if d < best.0 {
                best = (d, i);
            }
        }
        best.1
    }

    /// Steps 5 and 6.
    fn write(&mut self, sw: usize, sh: usize, o: &PixelateOptions, out: &mut [u8]) {
        let kc = self.chroma_factor(o.target_chroma);
        for y in 0..sh {
            for x in 0..sw {
                let i = y * sw + x;
                let px = &mut out[i * 4..i * 4 + 4];
                if !self.cover[i] {
                    px.copy_from_slice(&[0; 4]);
                    continue;
                }
                let mut lab = oklab(self.small[i]);
                lab[0] += ((BAYER4[y % 4][x % 4] as f32 + 0.5) / 16.0 - 0.5) * o.dither;
                lab[1] *= kc;
                lab[2] *= kc;
                let mut p = self.nearest(lab);
                let empty = |xx: usize, yy: usize| !self.cover[yy * sw + xx];
                let rim = (y + 1 == sh || empty(x, y + 1))
                    || (x + 1 == sw || empty(x + 1, y))
                    || (x == 0 || empty(x - 1, y));
                if rim && o.rim > 0.0 {
                    let c = &self.palette[p * 3..p * 3 + 3];
                    let d = [c[0], c[1], c[2]].map(|v| v as f32 / 255.0 * (1.0 - o.rim));
                    p = self.nearest(oklab(d));
                }
                let c = &self.palette[p * 3..p * 3 + 3];
                px.copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }
}

/// One direction of a separable blur with clamped edges: `step` between taps, `len` taps per
/// line.
fn blur_pass(
    src: &[f32],
    dst: &mut Vec<f32>,
    w: usize,
    h: usize,
    k: &[f32],
    step: usize,
    len: usize,
) {
    dst.clear();
    dst.resize(w * h, 0.0);
    let lines = w * h / len;
    for line in 0..lines {
        let base = if step == 1 { line * w } else { line };
        for i in 0..len {
            let mut acc = src[base + i * step] * k[0];
            for (t, kv) in k.iter().enumerate().skip(1) {
                let a = i.saturating_sub(t);
                let b = (i + t).min(len - 1);
                acc += (src[base + a * step] + src[base + b * step]) * kv;
            }
            dst[base + i * step] = acc;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAL: [u8; 12] = [0, 0, 0, 255, 255, 255, 200, 160, 40, 60, 40, 10];

    fn frame(
        w: usize,
        h: usize,
        f: impl Fn(usize, usize) -> Option<[u8; 3]>,
    ) -> (Vec<u8>, Vec<f32>) {
        let mut rgba = vec![0u8; w * h * 4];
        let mut depth = vec![f32::INFINITY; w * h];
        for y in 0..h {
            for x in 0..w {
                if let Some(c) = f(x, y) {
                    rgba[(y * w + x) * 4..][..4].copy_from_slice(&[c[0], c[1], c[2], 255]);
                    depth[y * w + x] = 1.0;
                }
            }
        }
        (rgba, depth)
    }

    fn plain() -> PixelateOptions {
        PixelateOptions {
            contrast_radius: 0,
            gain: 1.0,
            gamma: 1.0,
            dither: 0.0,
            rim: 0.0,
            ..PixelateOptions::default()
        }
    }

    #[test]
    fn empty_stays_transparent_and_colours_come_from_the_palette() {
        let (rgba, depth) = frame(32, 32, |x, y| (x > 8 && y > 8).then_some([180, 150, 60]));
        let mut out = vec![9u8; 8 * 8 * 4];
        let mut p = Pixelate::default();
        assert!(p.run(
            &rgba,
            &depth,
            32,
            32,
            &PAL,
            &PixelateOptions::default(),
            &mut out
        ));
        let px = out.as_chunks::<4>().0;
        assert_eq!(px[0], [0, 0, 0, 0]);
        for c in px.iter().filter(|c| c[3] == 255) {
            assert!(
                PAL.as_chunks::<3>().0.contains(&[c[0], c[1], c[2]]),
                "{c:?}"
            );
        }
        assert!(px.iter().any(|c| c[3] == 255));
    }

    #[test]
    fn dark_feature_survives_the_reduction() {
        // A one-texel dark line in a gold field: plain mean would stay gold.
        let (rgba, depth) = frame(16, 16, |x, _| {
            Some(if x == 5 { [0, 0, 0] } else { [200, 160, 40] })
        });
        let mut out = vec![0u8; 4 * 4 * 4];
        let mut p = Pixelate::default();
        let o = PixelateOptions {
            feature: 0.12,
            ..plain()
        };
        assert!(p.run(&rgba, &depth, 16, 16, &PAL, &o, &mut out));
        assert_eq!(&out[4..7], &[0, 0, 0], "block with the line");
        assert_eq!(&out[0..3], &[200, 160, 40], "block without");
        let o = PixelateOptions {
            feature: 0.0,
            ..plain()
        };
        assert!(p.run(&rgba, &depth, 16, 16, &PAL, &o, &mut out));
        assert_ne!(&out[4..7], &[0, 0, 0], "plain mean loses it");
    }

    #[test]
    fn rim_darkens_the_bottom_edge() {
        let (rgba, depth) = frame(16, 16, |_, y| (y < 12).then_some([200, 160, 40]));
        let mut out = vec![0u8; 4 * 4 * 4];
        let o = PixelateOptions {
            rim: 0.6,
            ..plain()
        };
        assert!(Pixelate::default().run(&rgba, &depth, 16, 16, &PAL, &o, &mut out));
        let row = |y: usize| &out[(y * 4 + 1) * 4..][..3];
        assert_eq!(row(0), &[200, 160, 40]);
        assert_eq!(row(2), &[60, 40, 10]);
        assert_eq!(out[(3 * 4 + 1) * 4 + 3], 0);
    }

    #[test]
    fn wrong_sizes_are_refused_and_buffers_are_reused() {
        let (rgba, depth) = frame(16, 16, |_, _| Some([200, 160, 40]));
        let mut p = Pixelate::default();
        let mut out = vec![0u8; 3];
        assert!(!p.run(
            &rgba,
            &depth,
            16,
            16,
            &PAL,
            &PixelateOptions::default(),
            &mut out
        ));
        let mut out = vec![0u8; 4 * 4 * 4];
        assert!(!p.run(
            &rgba,
            &depth,
            16,
            16,
            &[],
            &PixelateOptions::default(),
            &mut out
        ));
        assert!(p.run(
            &rgba,
            &depth,
            16,
            16,
            &PAL,
            &PixelateOptions::default(),
            &mut out
        ));
        let caps = (p.big.capacity(), p.small.capacity(), p.blur.capacity());
        let first = out.clone();
        assert!(p.run(
            &rgba,
            &depth,
            16,
            16,
            &PAL,
            &PixelateOptions::default(),
            &mut out
        ));
        assert_eq!(
            caps,
            (p.big.capacity(), p.small.capacity(), p.blur.capacity())
        );
        assert_eq!(first, out, "same input, same picture");
    }

    #[test]
    fn median_chroma_of_grey_is_zero() {
        assert!(median_chroma(&[]).is_none());
        let c = median_chroma(&[128, 128, 128, 255, 0, 0, 0, 0]).unwrap();
        assert!(c < 1e-3, "{c}");
        assert!(median_chroma(&[200, 160, 40, 255]).unwrap() > 0.05);
    }
}
