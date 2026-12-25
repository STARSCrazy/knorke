//! Single hairs as the figure editor writes them: `<hairstyle>.haar`, version 1
//! (`docs/3d/figurenformat.md`).

use knorke_scene3d::{HairPoint, Hairs};

const HEAD: usize = 32;
/// Shares and shades stand in this many parts.
const UNIT: f32 = 8192.0;

/// FNV-1a over the triangles, each index as four bytes: tells whether the hairs were laid for them.
fn sum_of(indices: &[u32]) -> u32 {
    let bytes = indices.iter().flat_map(|i| i.to_le_bytes());
    bytes.fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    })
}

/// The hairs in `bytes`, which lie on the triangles `indices` of a part as its file gives them.
/// What they hold for triangle a, b, c comes out for a, c, b, as
/// [`Model::from_mesh`](crate::model::Model::from_mesh) turns them.
pub(crate) fn read(bytes: &[u8], indices: &[u32]) -> Result<Hairs, String> {
    let words = bytes.as_chunks::<4>().0;
    let head: [u32; 6] = match words.first_chunk() {
        Some(head) if bytes.len() >= HEAD => head.map(u32::from_le_bytes),
        _ => return Err("no .haar file".into()),
    };
    let [magic, version, count, per, triangles, sum] = head;
    if magic != u32::from_le_bytes(*b"KHAR") || version != 1 {
        return Err("no .haar file of version 1".into());
    }
    let (count, per) = (count as usize, per as usize);
    let whole = count.checked_mul(per).and_then(|n| n.checked_mul(12));
    let whole = whole.and_then(|n| n.checked_add(8 * count + HEAD));
    if whole != Some(bytes.len()) || per < 2 {
        return Err(format!(
            "{} bytes for {count} hairs of {per} points",
            bytes.len()
        ));
    }
    if triangles as usize != indices.len() / 3 || sum != sum_of(indices) {
        return Err("the hairs were laid for another mesh".into());
    }
    let points = count * per;
    let (triangle, rest) = bytes[HEAD..].split_at(4 * points);
    let (share, rest) = rest.split_at(4 * points);
    let (lift, rest) = rest.split_at(2 * points);
    let (shade, rest) = rest.split_at(2 * points);
    let triangle = triangle.as_chunks::<4>().0.iter();
    let share = share.as_chunks::<4>().0.iter();
    let (lift, shade) = (lift.as_chunks::<2>().0, shade.as_chunks::<2>().0);
    let spots = triangle.zip(share).zip(lift.iter().zip(shade));
    let points = spots.map(|((&t, &[b0, b1, c0, c1]), (&out, &light))| HairPoint {
        triangle: u32::from_le_bytes(t),
        shares: [[c0, c1], [b0, b1]].map(|s| f32::from(i16::from_le_bytes(s)) / UNIT),
        out: f32::from(i16::from_le_bytes(out)) * 1e-6,
        light: f32::from(u16::from_le_bytes(light)) / UNIT,
    });
    let points: Vec<_> = points.collect();
    if points.iter().any(|p| p.triangle >= triangles) {
        return Err(format!("a hair past {triangles} triangles"));
    }
    // half of each at its root; how it shines beside the others comes last and is not read
    let widths = rest.as_chunks::<4>().0.iter().take(count);
    let widths: Vec<f32> = widths.map(|&w| 2.0 * f32::from_le_bytes(w)).collect();
    if !widths.iter().all(|w| (0.0..=Hairs::WIDEST).contains(w)) {
        return Err("a hair thicker than half a millimetre".into());
    }
    Ok(Hairs::new(per, points, widths))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One hair of two points on the second of two triangles.
    fn file(indices: &[u32]) -> Vec<u8> {
        let mut f = b"KHAR".to_vec();
        for w in [
            1,
            1,
            2,
            indices.len() as u32 / 3,
            sum_of(indices),
            0,
            0,
            1,
            1,
        ] {
            f.extend(w.to_le_bytes());
        }
        for x in [2048_i16, 4096, -8192, 0, 500, -500, 8192, 16384] {
            f.extend(x.to_le_bytes());
        }
        for x in [0.000_05_f32, 0.5] {
            f.extend(x.to_le_bytes());
        }
        f
    }

    #[test]
    fn a_hair_keeps_its_place_on_the_turned_triangle() {
        let indices = [0, 1, 2, 2, 1, 3];
        let hairs = read(&file(&indices), &indices).unwrap();
        let at = |shares, out, light| HairPoint {
            triangle: 1,
            shares,
            out,
            light,
        };
        let known = [at([0.5, 0.25], 0.0005, 1.0), at([0.0, -1.0], -0.0005, 2.0)];
        assert_eq!(hairs.points(), known);
        assert_eq!((hairs.per(), hairs.widths()), (2, &[0.0001][..]));
    }

    #[test]
    fn what_does_not_fit_says_so() {
        let indices = [0, 1, 2, 2, 1, 3];
        let good = file(&indices);
        assert!(read(&good, &[0, 1, 2, 2, 3, 1]).is_err(), "another mesh");
        assert!(read(&good[..good.len() - 1], &indices).is_err(), "cut off");
        assert!(read(&good[..8], &indices).is_err(), "no head");
        let with = |at: usize, x: u8| {
            let mut bad = good.clone();
            bad[at] = x;
            read(&bad, &indices)
        };
        assert!(with(4, 2).is_err(), "another version");
        assert!(with(11, 255).is_err(), "more hairs than bytes");
        assert!(with(32, 2).is_err(), "no such triangle");
    }
}
