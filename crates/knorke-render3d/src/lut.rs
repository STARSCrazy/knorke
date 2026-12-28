//! A colour table over the finished picture, as image editors and grading tools write it.
use knorke_types::{Diagnostic, DiagnosticCode};

/// The text is no `.cube` file with a colour table of 2 to 64 steps a side.
pub const RENDER3D_LUT: DiagnosticCode = DiagnosticCode::new("knorke.render3d.lut.invalid");

/// What becomes of each colour: a cube of colours over red, green and blue in sRGB values, mixed
/// between its steps. The colour mood of a scene can so be made in any program that writes
/// `.cube` files, on a screenshot of the game. Hand it to `Renderer3d::set_lut`.
#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    /// What `scene3d_lut.hlsli` reads: the smallest colour with the steps a side, the largest
    /// colour, then the table, red fastest.
    rows: Vec<[f32; 4]>,
}

impl Lut {
    /// Reads the text of a `.cube` file (Adobe, "Cube LUT Specification 1.0"): `LUT_3D_SIZE` 2 to
    /// 64, `DOMAIN_MIN`, `DOMAIN_MAX` or DaVinci Resolve's `LUT_3D_INPUT_RANGE` in their place,
    /// `TITLE` and comments. Tables over one channel and anything else fail with [`RENDER3D_LUT`],
    /// which names the line.
    pub fn from_cube(text: &str) -> Result<Self, Diagnostic> {
        let mut side = 0;
        let (mut low, mut high) = ([0.0; 3], [1.0; 3]);
        let mut rows = vec![[0.0; 4]; 2];
        for (k, line) in text.lines().enumerate() {
            let bad = |why: &str| {
                Diagnostic::error(RENDER3D_LUT, format!("line {}: {why}: {line}", k + 1))
            };
            let line = line.trim_start_matches('\u{feff}').trim();
            let word = line.split_whitespace().next().unwrap_or("#");
            if word.starts_with('#') || word == "TITLE" {
                continue;
            }
            let colour = |text: &str| {
                let mut numbers = text.split_whitespace().map(|n| n.parse::<f32>());
                let mut next = || numbers.next()?.ok().filter(|n| n.is_finite());
                let colour = [next()?, next()?, next()?];
                numbers.next().is_none().then_some(colour)
            };
            let rest = line[word.len()..].trim();
            let three = || colour(rest).ok_or_else(|| bad("three numbers go here"));
            match word {
                "LUT_3D_SIZE" => {
                    side = rest.parse().unwrap_or(0);
                    if !(2..=64).contains(&side) {
                        return Err(bad("a table has 2 to 64 steps a side"));
                    }
                }
                "DOMAIN_MIN" => low = three()?,
                "DOMAIN_MAX" => high = three()?,
                "LUT_3D_INPUT_RANGE" => {
                    let [from, to, _] =
                        colour(&format!("{rest} 0")).ok_or_else(|| bad("two numbers go here"))?;
                    (low, high) = ([from; 3], [to; 3]);
                }
                _ => {
                    let [r, g, b] = colour(line).ok_or_else(|| bad("not known here"))?;
                    rows.push([r, g, b, 0.0]);
                }
            }
        }
        let whole = |why: String| Err(Diagnostic::error(RENDER3D_LUT, why));
        if side == 0 {
            return whole("no LUT_3D_SIZE".into());
        }
        let (has, wants) = (rows.len() - 2, side * side * side);
        if has != wants {
            return whole(format!(
                "{has} colours where {side} steps a side need {wants}"
            ));
        }
        if (0..3).any(|c| low[c] >= high[c]) {
            return whole(format!(
                "DOMAIN_MIN {low:?} is not below DOMAIN_MAX {high:?}"
            ));
        }
        rows[0] = [low[0], low[1], low[2], side as f32];
        rows[1] = [high[0], high[1], high[2], 0.0];
        Ok(Self { rows })
    }

    /// The buffer the shader reads.
    #[cfg_attr(not(feature = "gpu"), allow(dead_code, reason = "for the renderer"))]
    pub(crate) fn rows(&self) -> &[[f32; 4]] {
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cube_file_is_read_and_a_broken_one_names_its_line() {
        let corners = "0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 0.5\n";
        let head = "TITLE \"warm\"\n# by hand\n\nLUT_3D_SIZE 2\n";
        let lut = Lut::from_cube(&format!("{head}DOMAIN_MAX 2 2 2\n{corners}")).unwrap();
        assert_eq!(
            lut.rows()[..2],
            [[0.0, 0.0, 0.0, 2.0], [2.0, 2.0, 2.0, 0.0]]
        );
        assert_eq!(lut.rows()[3], [1.0, 0.0, 0.0, 0.0], "red goes first");
        assert_eq!(lut.rows()[9], [1.0, 1.0, 0.5, 0.0]);
        let resolve = format!("{head}LUT_3D_INPUT_RANGE 0.0 2.0\n{corners}");
        assert_eq!(Lut::from_cube(&resolve).unwrap(), lut);
        for (text, says) in [
            (corners.to_string(), "no LUT_3D_SIZE"),
            (format!("LUT_3D_SIZE 65\n{corners}"), "line 1"),
            (format!("LUT_1D_SIZE 2\n{corners}"), "line 1"),
            (format!("{head}{corners}0 0 0\n"), "9 colours"),
            (format!("{head}0 0 nan\n{corners}"), "line 5"),
            (format!("{head}LUT_3D_INPUT_RANGE 1\n"), "two numbers"),
            (format!("{head}DOMAIN_MIN 0 1 0\n{corners}"), "DOMAIN_MIN"),
        ] {
            let error = Lut::from_cube(&text).unwrap_err();
            assert_eq!(error.code, RENDER3D_LUT);
            assert!(error.message.contains(says), "{}", error.message);
        }
    }
}
