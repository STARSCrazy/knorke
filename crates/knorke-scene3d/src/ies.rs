//! IES profiles: how much light a real lamp sends in each direction, as its maker measured it (IESNA LM-63, the
//! `.ies` files of lamp makers), read into a [`Texture`] for [`LightMask::Profile`](crate::light::LightMask).

use knorke_math::linear_to_srgb;
use knorke_types::{Diagnostic, DiagnosticCode};

use crate::texture::Texture;

/// The text is no LM-63 file, or its numbers do not fit together.
pub const IES_FORMAT: DiagnosticCode = DiagnosticCode::new("knorke.scene3d.ies.format");
/// A tilt table, photometry of type A or B, or horizontal angles that are neither symmetric nor go all around.
pub const IES_UNSUPPORTED: DiagnosticCode = DiagnosticCode::new("knorke.scene3d.ies.unsupported");

/// Texels of the texture: one every 5 degrees around the lamp, one every degree from its middle to its back.
const AROUND: usize = 72;
const DOWN: usize = 181;
/// More angles than any measurement has.
const MOST: usize = 4096;

/// The light of a lamp by direction, 1 where it is brightest.
#[derive(Clone, Debug, PartialEq)]
pub struct IesProfile {
    /// Degrees from the lamp's middle, rising.
    vertical: Vec<f32>,
    /// Degrees around it, rising from 0 to 0, 90, 180 or 360.
    horizontal: Vec<f32>,
    /// Per horizontal angle the light at each vertical one.
    light: Vec<f32>,
}

fn broken(what: &str) -> Diagnostic {
    Diagnostic::error(IES_FORMAT, format!("not an LM-63 file: {what}"))
}

/// The place of `v` between two of the rising `steps`: the lower one and the share of the next. `None` outside.
fn between(steps: &[f32], v: f32) -> Option<(usize, f32)> {
    let last = steps.len() - 1;
    if v < steps[0] || v > steps[last] {
        return None;
    }
    let low = steps.partition_point(|&s| s <= v).clamp(1, last.max(1)) - 1;
    let wide = steps.get(low + 1).map_or(0.0, |next| next - steps[low]);
    Some((
        low,
        if wide > 0.0 {
            (v - steps[low]) / wide
        } else {
            0.0
        },
    ))
}

impl IesProfile {
    /// Reads the text of an LM-63 file (1986, 1991, 1995, 2002) with `TILT=NONE` and photometry of type C.
    pub fn parse(text: &str) -> Result<Self, Diagnostic> {
        let mut lines = text.lines();
        let tilt = lines.find_map(|l| l.trim().strip_prefix("TILT="));
        let tilt = tilt.ok_or_else(|| broken("no TILT line"))?;
        if tilt.trim() != "NONE" {
            let what = format!("TILT={} is not read, only NONE", tilt.trim());
            return Err(Diagnostic::error(IES_UNSUPPORTED, what));
        }
        let words = lines.flat_map(|l| l.split(|c: char| c.is_whitespace() || c == ','));
        let mut numbers = words
            .filter(|w| !w.is_empty())
            .map(|w| w.parse::<f32>().ok().filter(|v| v.is_finite()));
        let mut next = || {
            numbers
                .next()
                .flatten()
                .ok_or_else(|| broken("a number is missing"))
        };
        // lamps, lumens of each, factor on the light, both counts of angles, type, unit, width, length, height,
        // ballast, reserved, watts: only the counts and the type matter to the shares
        let mut head = [0.0; 13];
        for v in &mut head {
            *v = next()?;
        }
        let [vertical, horizontal] = [head[3], head[4]].map(|n| n as usize);
        if vertical < 1 || horizontal < 1 || vertical > MOST || horizontal > MOST {
            return Err(broken("the counts of angles"));
        }
        if head[5] != 1.0 {
            let what = format!(
                "photometry of type {} is not read, only type C (1)",
                head[5]
            );
            return Err(Diagnostic::error(IES_UNSUPPORTED, what));
        }
        let mut read = |n: usize| (0..n).map(|_| next()).collect::<Result<Vec<_>, _>>();
        let (vertical, horizontal) = (read(vertical)?, read(horizontal)?);
        let rising = |a: &[f32]| a.windows(2).all(|p| p[0] < p[1]);
        if !rising(&vertical) || !rising(&horizontal) {
            return Err(broken("the angles do not rise"));
        }
        let last = horizontal[horizontal.len() - 1];
        if horizontal[0] != 0.0 || ![0.0, 90.0, 180.0, 360.0].contains(&last) {
            let what = format!("horizontal angles from {} to {last}", horizontal[0]);
            return Err(Diagnostic::error(IES_UNSUPPORTED, what));
        }
        let mut light = read(vertical.len() * horizontal.len())?;
        let most = light.iter().copied().fold(0.0, knorke_math::det::max);
        if !(most > 0.0) {
            return Err(broken("no light in any direction"));
        }
        for v in &mut light {
            *v = knorke_math::det::max(*v / most, 0.0);
        }
        Ok(Self {
            vertical,
            horizontal,
            light,
        })
    }

    /// Share of the light, 0..1, `vertical` degrees (0 to 180) from the lamp's middle and `horizontal` degrees (0 to
    /// 360) around it.
    pub fn share(&self, vertical: f32, horizontal: f32) -> f32 {
        let around = match self.horizontal[self.horizontal.len() - 1] {
            0.0 => 0.0,
            // measured on one side or in one quarter: the others mirror it
            90.0 => 90.0 - (horizontal % 180.0 - 90.0).abs(),
            180.0 => 180.0 - (horizontal - 180.0).abs(),
            _ => horizontal,
        };
        let down = between(&self.vertical, vertical);
        let (Some((v, dv)), Some((h, dh))) = (down, between(&self.horizontal, around)) else {
            return 0.0;
        };
        let row = self.vertical.len();
        let at = |h: usize, v: usize| self.light.get(h * row + v).copied().unwrap_or(0.0);
        let along =
            |h: usize| at(h, v) * (1.0 - dv) + if dv > 0.0 { at(h, v + 1) * dv } else { 0.0 };
        along(h) * (1.0 - dh) + if dh > 0.0 { along(h + 1) * dh } else { 0.0 }
    }

    /// The profile as a texture for [`LightMask::Profile`](crate::light::LightMask): around the lamp to the right,
    /// from its middle to its back downwards.
    pub fn texture(&self) -> Texture {
        let texels = (0..DOWN * AROUND).flat_map(|k| {
            let share = self.share(
                (k / AROUND) as f32,
                (k % AROUND) as f32 * 360.0 / AROUND as f32,
            );
            let c = (linear_to_srgb(share) * 255.0).round() as u8;
            [c, c, c, 255]
        });
        let texels: Vec<u8> = texels.collect();
        Texture::from_rgba(AROUND, DOWN, &texels).expect("as many texels as the size says")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(header: &str, tilt: &str, numbers: &str) -> String {
        format!("{header}\r\n[TEST] 1\r\nTILT={tilt}\r\n{numbers}\r\n")
    }

    #[test]
    fn profiles_of_every_symmetry_are_read() {
        // one plane: the same all around; numbers run over the lines as they like
        let round = "1 1000 1.0 3 1 1 2 0 0 0\r\n1 1 50\r\n0 45, 90\r\n0\r\n200 100\r\n0";
        for header in [
            "IESNA:LM-63-2002",
            "IESNA:LM-63-1995",
            "IESNA91",
            "A LAMP OF 1986",
        ] {
            let p = IesProfile::parse(&file(header, "NONE", round)).unwrap();
            let at = [
                (0.0, 0.0),
                (45.0, 77.0),
                (22.5, 180.0),
                (67.5, 359.0),
                (91.0, 0.0),
            ];
            let is = at.map(|(v, h)| p.share(v, h));
            assert_eq!(is, [1.0, 0.5, 0.75, 0.25, 0.0], "{header}");
        }
        // a quarter, a half and the whole round, 100 at horizontal 0 and falling
        let of = |horizontal: &str, light: &str| {
            let n = horizontal.split(' ').count();
            let numbers = format!("1 -1 1 2 {n} 1 1 0 0 0 1 1 9 0 180 {horizontal} {light}");
            IesProfile::parse(&file("IESNA91", "NONE", &numbers)).unwrap()
        };
        let quarter = of("0 90", "100 100 20 20");
        let half = of("0 90 180", "100 100 20 20 60 60");
        let whole = of("0 90 180 270 360", "100 100 20 20 60 60 0 0 100 100");
        let turn = [0.0, 45.0, 90.0, 180.0, 270.0, 315.0, 360.0];
        let shares = |p: &IesProfile| turn.map(|h| (p.share(90.0, h) * 100.0).round());
        assert_eq!(
            shares(&quarter),
            [100.0, 60.0, 20.0, 100.0, 20.0, 60.0, 100.0]
        );
        assert_eq!(shares(&half), [100.0, 60.0, 20.0, 60.0, 20.0, 60.0, 100.0]);
        assert_eq!(shares(&whole), [100.0, 60.0, 20.0, 60.0, 0.0, 50.0, 100.0]);
        let t = whole.texture();
        assert_eq!((t.width, t.height), (AROUND, DOWN));
        let code = |share: f32| (linear_to_srgb(share) * 255.0).round() as u8;
        assert_eq!(
            t.texels[90 * AROUND + AROUND / 4][0],
            code(0.2),
            "90 degrees around"
        );
    }

    #[test]
    fn what_cannot_be_read_says_so() {
        let code = |text: &str| IesProfile::parse(text).unwrap_err().code;
        let numbers = |s: &str| code(&file("IESNA91", "NONE", s));
        assert_eq!(code("a text about lamps"), IES_FORMAT);
        assert_eq!(code(&file("IESNA91", "INCLUDE", "1 2 3")), IES_UNSUPPORTED);
        assert_eq!(
            numbers("1 1000 1 2 1 1 2 0 0 0 1 1 50 0 90 0 5"),
            IES_FORMAT,
            "one light short"
        );
        assert_eq!(
            numbers("1 1000 1 2 1 1 2 0 0 0 1 1 50 0 90 0 5 x"),
            IES_FORMAT
        );
        assert_eq!(
            numbers("1 1000 1 2 1 1 2 0 0 0 1 1 50 90 0 0 5 5"),
            IES_FORMAT,
            "falling"
        );
        assert_eq!(
            numbers("1 1000 1 2 1 1 2 0 0 0 1 1 50 0 90 0 0 0"),
            IES_FORMAT,
            "dark"
        );
        assert_eq!(
            numbers("1 1 1 9e9 1 1 2 0 0 0 1 1 50 0 90 0 5 5"),
            IES_FORMAT
        );
        assert_eq!(
            numbers("1 1 1 2 1 2 2 0 0 0 1 1 50 0 90 0 5 5"),
            IES_UNSUPPORTED,
            "type B"
        );
        assert_eq!(
            numbers("1 1 1 1 2 1 2 0 0 0 1 1 50 0 0 270 5 5"),
            IES_UNSUPPORTED
        );
    }
}
