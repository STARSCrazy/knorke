//! Motions in numbers and as a sheet of pictures, for one who cannot watch them.
//!
//! ```sh
//! cargo run --release -p knorke-figure --features body --example motions -- walk jog
//! cargo run ... -- --file mine.glb --mend --sheet sheet.png attack
//! ```
//!
//! Without names all of them. `--file` takes a file whose joints are called as Unreal's, else it
//! is the standard set. `--mend` shows them mended. The sheet has two rows per motion, from the
//! side and from the front, twelve pictures each; left limbs are orange, right ones blue.

use knorke_assets::{AssetId, Rig};
use knorke_figure::motions::{Library, mannequin, standard};
use knorke_math::Vec3;

const SIZE: usize = 160;
const COUNT: usize = 12;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (mut names, mut file, mut sheet, mut mend) = (Vec::new(), None, None, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--file" => file = args.next(),
            "--sheet" => sheet = args.next(),
            "--mend" => mend = true,
            _ => names.push(arg),
        }
    }
    let rig = match file {
        Some(path) => Rig::from_glb(
            &std::fs::read(path)?,
            &AssetId::parse("motions").map_err(|d| d.message)?,
        ),
        None => standard(),
    }
    .map_err(|d| d.message)?;
    let body = mannequin().map_err(|d| d.message)?;
    let mut library = Library::new(&rig, &body).map_err(|d| d.message)?;
    if mend {
        library = library.mended();
    }
    if names.is_empty() {
        names = library.names().map(String::from).collect();
    }
    let (width, height) = (SIZE * COUNT, 2 * SIZE * names.len());
    let mut picture = vec![
        24_u8;
        if sheet.is_some() {
            3 * width * height
        } else {
            0
        }
    ];
    println!(
        "{:<28}{:>6}{:>7}{:>7}{:>8}{:>7}{:>7}{:>7}{:>7}{:>7}{:>7}{:>9}{:>7}",
        "motion",
        "s",
        "m/s",
        "steps",
        "stands%",
        "slipcm",
        "highcm",
        "deepcm",
        "shake",
        "seam",
        "swaycm",
        "bouncecm",
        "alive%"
    );
    for (row, name) in names.iter().enumerate() {
        let clip = library.clip(name).ok_or(format!("no motion `{name}`"))?;
        let r = library.judge(&clip);
        println!(
            "{name:<28}{:>6.2}{:>7.2}{:>7.0}{:>8.0}{:>7.1}{:>7.1}{:>7.1}{:>7.2}{:>7.1}{:>7.1}{:>9.1}{:>7.0}",
            clip.duration,
            r.pace,
            r.steps,
            100.0 * r.stands,
            100.0 * r.slips,
            100.0 * r.floats,
            100.0 * r.sinks,
            r.shakes,
            r.seam[0],
            100.0 * r.sways[0],
            100.0 * r.sways[1],
            100.0 * r.alive
        );
        if sheet.is_none() {
            continue;
        }
        for (column, lines) in library.lines(&clip, COUNT as u32).iter().enumerate() {
            for (view, side) in [true, false].into_iter().enumerate() {
                let corner = [column * SIZE, (2 * row + view) * SIZE];
                let mut line = |[a, b]: [Vec3; 2], colour| {
                    draw(&mut picture, width, corner, side, [a, b], colour);
                };
                line(
                    [Vec3::new(-1.0, 0.0, -1.0), Vec3::new(1.0, 0.0, 1.0)],
                    [90, 90, 90],
                );
                for &([a, b], left) in lines {
                    let colour = match left {
                        _ if (b - a).length() < 0.045 => continue,
                        x if x > 0.03 => [255, 150, 60],
                        x if x < -0.03 => [90, 170, 255],
                        _ => [230, 230, 230],
                    };
                    line([a, b], colour);
                }
            }
        }
    }
    if let Some(path) = sheet {
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut png = png::Encoder::new(file, width as u32, height as u32);
        png.set_color(png::ColorType::Rgb);
        png.write_header()?.write_image_data(&picture)?;
    }
    Ok(())
}

/// A line two pixels wide, in a cell that shows two metres and a bit.
fn draw(
    picture: &mut [u8],
    width: usize,
    corner: [usize; 2],
    side: bool,
    ends: [Vec3; 2],
    colour: [u8; 3],
) {
    let size = SIZE as f32;
    let [a, b] = ends.map(|p| {
        let across = if side { p.z } else { p.x };
        [(0.5 + across / 2.2) * size, (0.94 - p.y / 2.2) * size]
    });
    for k in 0..=2 * SIZE {
        let t = k as f32 / (2 * SIZE) as f32;
        let [x, y] = [0, 1].map(|i| a[i] + (b[i] - a[i]) * t);
        for (x, y) in [(x, y), (x + 1.0, y), (x, y + 1.0)] {
            if (0.0..size).contains(&x) && (0.0..size).contains(&y) {
                let at = 3 * ((corner[1] + y as usize) * width + corner[0] + x as usize);
                picture[at..at + 3].copy_from_slice(&colour);
            }
        }
    }
}
