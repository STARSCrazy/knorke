//! Reader for Radiance pictures (`.hdr`), the usual form of a sky that was photographed with all
//! its brightness.
use knorke_types::{Diagnostic, DiagnosticCode};

use crate::texture::Texture;

/// The bytes are no Radiance picture this reads, or end too early.
pub const SCENE3D_HDR: DiagnosticCode = DiagnosticCode::new("knorke.scene3d.hdr.invalid");

fn invalid(what: &str) -> Diagnostic {
    Diagnostic::error(SCENE3D_HDR, format!("not a readable .hdr picture: {what}"))
}

/// Reads a Radiance picture (RGBE, top row first) as a texture for
/// [`Sky::picture`](crate::Sky::picture). Its texels keep the shared exponent
/// ([`Texture::radiance`]), so the whole range survives at 8 bits a channel; as the texture of a
/// surface it is of no use.
///
/// # Errors
/// [`SCENE3D_HDR`] for other bytes, for XYZE, and for pictures stored in another order of rows
/// or by the run lengths of before 1991.
pub fn read_hdr(bytes: &[u8]) -> Result<Texture, Diagnostic> {
    let mut rest = bytes;
    let mut line = || {
        let end = rest.iter().position(|&b| b == b'\n')?;
        let (line, after) = rest.split_at(end);
        rest = &after[1..];
        std::str::from_utf8(line).ok()
    };
    if !line().is_some_and(|l| l.starts_with("#?")) {
        return Err(invalid("no header"));
    }
    loop {
        match line() {
            Some("") => break,
            Some(l) if l.starts_with("FORMAT=") && l != "FORMAT=32-bit_rle_rgbe" => {
                return Err(invalid(l));
            }
            Some(_) => {}
            None => return Err(invalid("the header has no end")),
        }
    }
    let size = line().unwrap_or_default();
    let words: Vec<&str> = size.split(' ').collect();
    let side = |s: &str| s.parse().ok().filter(|n| (1..=32_767).contains(n));
    let (height, width): (usize, usize) = match words[..] {
        ["-Y", h, "+X", w] => side(h).zip(side(w)),
        _ => None,
    }
    .ok_or_else(|| invalid(size))?;

    let mut texels = Vec::new();
    let short = || invalid("it ends too early");
    for _ in 0..height {
        let row = texels.len();
        let packed = matches!(rest, [2, 2, high, low, ..]
            if usize::from(*high) * 256 + usize::from(*low) == width);
        if !packed {
            let (flat, after) = rest.split_at_checked(4 * width).ok_or_else(short)?;
            texels.extend_from_slice(flat.as_chunks::<4>().0);
            if texels[row..].iter().any(|t| t[..3] == [1; 3]) {
                return Err(invalid("old run lengths"));
            }
            rest = after;
            continue;
        }
        rest = &rest[4..];
        texels.resize(row + width, [0; 4]);
        for channel in 0..4 {
            let mut x = 0;
            while x < width {
                let (&count, after) = rest.split_first().ok_or_else(short)?;
                // above 128 one byte so many times, else so many bytes
                let run = count > 128;
                let n = usize::from(if run { count - 128 } else { count });
                let (values, after) = after
                    .split_at_checked(if run { 1 } else { n })
                    .ok_or_else(short)?;
                if n == 0 || x + n > width {
                    return Err(invalid("a run leaves its row"));
                }
                let to = &mut texels[row + x..row + x + n];
                for (texel, &value) in to.iter_mut().zip(values.iter().cycle()) {
                    texel[channel] = value;
                }
                x += n;
                rest = after;
            }
        }
    }
    Ok(Texture::of_radiance(width, height, texels))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(size: &str, data: &[u8]) -> Vec<u8> {
        let head = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n{size}\n");
        [head.as_bytes(), data].concat()
    }

    #[test]
    fn rows_are_read_flat_and_packed() {
        let flat = picture("-Y 1 +X 2", &[128, 0, 0, 129, 0, 64, 0, 140]);
        let t = read_hdr(&flat).unwrap();
        assert_eq!((t.width, t.height, t.radiance), (2, 1, true));
        assert_eq!(t.texels, [[128, 0, 0, 129], [0, 64, 0, 140]]);

        // eight texels: red as a run, green as they are, blue and exponent as runs
        let mut row = vec![2, 2, 0, 8, 128 + 8, 200, 8];
        row.extend(0..8);
        row.extend([128 + 8, 7, 128 + 3, 130, 128 + 5, 131]);
        let t = read_hdr(&picture("-Y 1 +X 8", &row)).unwrap();
        assert_eq!(t.texels[2], [200, 2, 7, 130]);
        assert_eq!(t.texels[7], [200, 7, 7, 131]);
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        for bytes in [
            b"P6\n1 1\n".to_vec(),
            picture("+Y 1 +X 1", &[1, 2, 3, 4]),
            picture("-Y 2 +X 1", &[1, 2, 3, 4]),
            picture("-Y 1 +X 8", &[2, 2, 0, 8, 128 + 9, 1]),
        ] {
            assert_eq!(read_hdr(&bytes).unwrap_err().code, SCENE3D_HDR);
        }
    }

    #[test]
    fn a_smaller_level_is_as_bright() {
        // one bright texel among dark ones
        let mut texels = vec![[128, 128, 128, 128]; 4];
        texels[0] = [128, 0, 0, 136];
        let t = Texture::of_radiance(2, 2, texels);
        let [r, g, _, e] = t.mips[0].texels[0];
        let of = |m: u8| f32::from(m) * 2.0_f32.powi(i32::from(e) - 136);
        assert!((of(r) - (128.0 + 1.5) / 4.0).abs() < 0.3, "{}", of(r));
        assert!(of(g) < 0.6);
    }
}
