//! Problem reports written while a game runs (Plan 17, "Fehlerbericht ohne Absturz", ADR 0039).
//!
//! The player presses a key, the game stops, takes a screenshot, and the player marks areas
//! on it and writes what is wrong. This crate holds the part every game shares: the report
//! as data and writing it to a folder.
//!
//! A report becomes the folder `<dir>/<id>/` with
//! - `screenshot.png` – the picture as it was,
//! - `marked.png` – the same picture with the marked areas drawn in and numbered,
//! - `report.md` – the text, the marks with their notes and the meta data, readable by
//!   people and agents,
//!
//! and one line in `<dir>/issues.md`, the list of all reports (`- [ ] <id> …`; tick it off
//! when the problem is solved). Ids count up: `0001`, `0002`, …, taken from the folders
//! already there, so several games or runs can share one list.
//!
//! The game owns the window, the pause and the input; nothing here opens a window or reads
//! the screen (ADR 0002). Writing files is a host tool's job, so the game calls this, not a
//! simulation module.
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use knorke_types::{Diagnostic, DiagnosticCode};

/// The picture could not be written or the folder could not be made.
pub const IO_ERROR: DiagnosticCode = DiagnosticCode::new("knorke.report.io");
/// The picture's size does not match its pixels.
pub const BAD_IMAGE: DiagnosticCode = DiagnosticCode::new("knorke.report.image");

/// Highest id; more reports than this in one folder are refused.
pub const MAX_ID: u32 = 9999;

/// A marked area of the screenshot, in its pixels, with the player's note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width (a negative or zero width is drawn as a point).
    pub w: i32,
    /// Height.
    pub h: i32,
    /// What is wrong there; may be empty.
    pub note: String,
}

/// A screenshot: `width * height` pixels, 4 bytes each (red, green, blue, alpha), rows from
/// the top.
#[derive(Clone, Copy, Debug)]
pub struct Image<'a> {
    /// Pixels in a row.
    pub width: u32,
    /// Rows.
    pub height: u32,
    /// The pixels.
    pub rgba: &'a [u8],
}

/// One report.
#[derive(Clone, Debug, Default)]
pub struct Report<'a> {
    /// What the player wrote. The first line is the title in the list.
    pub text: String,
    /// The marked areas, in the order they were drawn (numbered from 1).
    pub marks: Vec<Mark>,
    /// Name and value pairs the game adds: version, mission, frame, settings, memory …
    pub meta: Vec<(String, String)>,
    /// The screenshot, if there is one.
    pub image: Option<Image<'a>>,
}

/// Colour of the marks in `marked.png` (bright red, seen on dark and light pictures).
const MARK_RGBA: [u8; 4] = [255, 40, 40, 255];
/// Line width of a mark in pixels.
const MARK_LINE: i32 = 2;

/// Writes `report` into a new numbered folder in `dir` (made if missing) and adds a line to
/// `dir/issues.md`. Returns the new folder.
pub fn write_report(dir: &Path, report: &Report<'_>, date: &str) -> Result<PathBuf, Diagnostic> {
    if let Some(img) = report.image {
        check_image(img)?;
    }
    fs::create_dir_all(dir).map_err(|e| io(dir, &e))?;
    let id = next_id(dir)?;
    let name = format!("{id:04}");
    let folder = dir.join(&name);
    fs::create_dir(&folder).map_err(|e| io(&folder, &e))?;
    if let Some(img) = report.image {
        write_png(
            &folder.join("screenshot.png"),
            img.width,
            img.height,
            img.rgba,
        )?;
        let mut marked = img.rgba.to_vec();
        for (n, m) in report.marks.iter().enumerate() {
            draw_mark(&mut marked, img.width, img.height, m, n + 1);
        }
        write_png(&folder.join("marked.png"), img.width, img.height, &marked)?;
    }
    let md = report_markdown(&name, report, date);
    fs::write(folder.join("report.md"), md).map_err(|e| io(&folder, &e))?;
    let line = issue_line(&name, report, date);
    let list = dir.join("issues.md");
    let fresh = !list.exists();
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&list)
        .map_err(|e| io(&list, &e))?;
    if fresh {
        f.write_all(b"# Issues\n\nOne line per report; tick it off when solved.\n\n")
            .map_err(|e| io(&list, &e))?;
    }
    f.write_all(line.as_bytes()).map_err(|e| io(&list, &e))?;
    Ok(folder)
}

/// The title of a report: its first non-empty line, or `(no text)`.
pub fn title(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("(no text)")
}

/// The line `issues.md` gets for a report.
pub fn issue_line(id: &str, report: &Report<'_>, date: &str) -> String {
    let marks = match report.marks.len() {
        0 => String::new(),
        1 => ", 1 mark".to_string(),
        n => format!(", {n} marks"),
    };
    format!(
        "- [ ] [{id}]({id}/report.md) {date}: {}{marks}\n",
        title(&report.text)
    )
}

/// The text of `report.md`.
pub fn report_markdown(id: &str, report: &Report<'_>, date: &str) -> String {
    let mut s = String::new();
    // Writing to a String does not fail.
    let _ = writeln!(s, "# {id}: {}\n\n{date}\n", title(&report.text));
    let _ = writeln!(s, "{}\n", report.text.trim());
    if report.image.is_some() {
        s.push_str("![marked](marked.png)\n\n");
    }
    if !report.marks.is_empty() {
        s.push_str("## Marks\n\n");
        for (n, m) in report.marks.iter().enumerate() {
            let _ = writeln!(
                s,
                "{}. x {} y {} w {} h {}: {}",
                n + 1,
                m.x,
                m.y,
                m.w,
                m.h,
                if m.note.trim().is_empty() {
                    "-"
                } else {
                    m.note.trim()
                }
            );
        }
        s.push('\n');
    }
    if !report.meta.is_empty() {
        s.push_str("## Meta\n\n");
        for (k, v) in &report.meta {
            let _ = writeln!(s, "- {k}: {v}");
        }
    }
    s
}

fn check_image(img: Image<'_>) -> Result<(), Diagnostic> {
    let want = u64::from(img.width) * u64::from(img.height) * 4;
    if img.width == 0 || img.height == 0 || img.rgba.len() as u64 != want {
        return Err(Diagnostic::error(
            BAD_IMAGE,
            format!(
                "image {}x{} needs {want} bytes, has {}",
                img.width,
                img.height,
                img.rgba.len()
            ),
        ));
    }
    Ok(())
}

/// One more than the highest numbered folder in `dir`.
fn next_id(dir: &Path) -> Result<u32, Diagnostic> {
    let mut high = 0;
    for entry in fs::read_dir(dir).map_err(|e| io(dir, &e))?.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.len() == 4
            && entry.path().is_dir()
            && let Ok(n) = name.parse::<u32>()
        {
            high = high.max(n);
        }
    }
    if high >= MAX_ID {
        return Err(Diagnostic::error(IO_ERROR, "no report id left").at(dir.display().to_string()));
    }
    Ok(high + 1)
}

fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), Diagnostic> {
    let file = fs::File::create(path).map_err(|e| io(path, &e))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc
        .write_header()
        .map_err(|e| Diagnostic::error(IO_ERROR, e.to_string()).at(path.display().to_string()))?;
    w.write_image_data(rgba)
        .map_err(|e| Diagnostic::error(IO_ERROR, e.to_string()).at(path.display().to_string()))
}

fn io(path: &Path, e: &std::io::Error) -> Diagnostic {
    Diagnostic::error(IO_ERROR, e.to_string()).at(path.display().to_string())
}

fn put(rgba: &mut [u8], width: u32, height: u32, x: i32, y: i32) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
        return;
    }
    let i = (y as usize * width as usize + x as usize) * 4;
    rgba[i..i + 4].copy_from_slice(&MARK_RGBA);
}

/// 3x5 digits for the mark numbers, one row per byte, bit 2 = left.
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 3, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];
/// Pixels per dot of a digit.
const DIGIT_SCALE: i32 = 2;

fn draw_mark(rgba: &mut [u8], width: u32, height: u32, m: &Mark, number: usize) {
    let (x0, y0) = (m.x, m.y);
    let (x1, y1) = (m.x + m.w.max(1) - 1, m.y + m.h.max(1) - 1);
    for t in 0..MARK_LINE {
        for x in x0..=x1 {
            put(rgba, width, height, x, y0 + t);
            put(rgba, width, height, x, y1 - t);
        }
        for y in y0..=y1 {
            put(rgba, width, height, x0 + t, y);
            put(rgba, width, height, x1 - t, y);
        }
    }
    // The number just above the top left corner (inside if there is no room).
    let text = number.to_string();
    let top = if y0 - 6 * DIGIT_SCALE >= 0 {
        y0 - 6 * DIGIT_SCALE
    } else {
        y0 + MARK_LINE + 1
    };
    for (k, c) in text.bytes().enumerate() {
        let d = DIGITS[usize::from(c - b'0')];
        let left = x0 + k as i32 * 4 * DIGIT_SCALE;
        for (row, bits) in d.iter().enumerate() {
            for col in 0..3 {
                if bits & (4 >> col) != 0 {
                    for sy in 0..DIGIT_SCALE {
                        for sx in 0..DIGIT_SCALE {
                            put(
                                rgba,
                                width,
                                height,
                                left + col * DIGIT_SCALE + sx,
                                top + row as i32 * DIGIT_SCALE + sy,
                            );
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("knorke-report-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn writes_numbered_folders_and_one_list() {
        let dir = temp("list");
        let px = vec![10u8; 8 * 6 * 4];
        let r = Report {
            text: "\n  Agent stuck at the gate\nmore words".into(),
            marks: vec![Mark {
                x: 1,
                y: 1,
                w: 4,
                h: 3,
                note: "here".into(),
            }],
            meta: vec![("mission".into(), "15".into())],
            image: Some(Image {
                width: 8,
                height: 6,
                rgba: &px,
            }),
        };
        let a = write_report(&dir, &r, "2026-12-05 12:00").unwrap();
        let b = write_report(
            &dir,
            &Report {
                text: String::new(),
                ..Default::default()
            },
            "d",
        )
        .unwrap();
        assert_eq!(a.file_name().unwrap(), "0001");
        assert_eq!(b.file_name().unwrap(), "0002");
        assert!(a.join("screenshot.png").is_file() && a.join("marked.png").is_file());
        assert!(!b.join("screenshot.png").exists());
        let list = fs::read_to_string(dir.join("issues.md")).unwrap();
        assert!(list.contains(
            "- [ ] [0001](0001/report.md) 2026-12-05 12:00: Agent stuck at the gate, 1 mark\n"
        ));
        assert!(list.contains("- [ ] [0002](0002/report.md) d: (no text)\n"));
        assert_eq!(list.matches("# Issues").count(), 1);
        let md = fs::read_to_string(a.join("report.md")).unwrap();
        assert!(md.contains("1. x 1 y 1 w 4 h 3: here") && md.contains("- mission: 15"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn marks_are_drawn_into_the_copy_only() {
        let dir = temp("mark");
        let px = vec![0u8; 40 * 30 * 4];
        let r = Report {
            marks: vec![Mark {
                x: 5,
                y: 15,
                w: 10,
                h: 8,
                note: String::new(),
            }],
            image: Some(Image {
                width: 40,
                height: 30,
                rgba: &px,
            }),
            ..Default::default()
        };
        let f = write_report(&dir, &r, "d").unwrap();
        let read = |name: &str| {
            let dec = png::Decoder::new(fs::File::open(f.join(name)).unwrap());
            let mut reader = dec.read_info().unwrap();
            let mut buf = vec![0; reader.output_buffer_size()];
            reader.next_frame(&mut buf).unwrap();
            buf
        };
        let plain = read("screenshot.png");
        let marked = read("marked.png");
        assert!(plain.iter().all(|&b| b == 0));
        let at = |x: usize, y: usize| &marked[(y * 40 + x) * 4..(y * 40 + x) * 4 + 4];
        assert_eq!(at(5, 15), &MARK_RGBA);
        assert_eq!(at(14, 22), &MARK_RGBA);
        assert_eq!(at(9, 19), &[0, 0, 0, 0], "inside stays clear");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_image_size_is_refused() {
        let dir = temp("bad");
        let px = vec![0u8; 10];
        let r = Report {
            image: Some(Image {
                width: 4,
                height: 4,
                rgba: &px,
            }),
            ..Default::default()
        };
        assert_eq!(write_report(&dir, &r, "d").unwrap_err().code, BAD_IMAGE);
        let _ = fs::remove_dir_all(&dir);
    }
}
