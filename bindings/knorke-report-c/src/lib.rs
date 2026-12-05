//! C interface of [`knorke_report`] for Syndicate (ADR 0039), header
//! `include/knorke_report.h`.
//!
//! Contract for every pointer: null where the header allows it, otherwise valid for the
//! stated length, strings UTF-8 (invalid bytes are replaced) and 0-terminated. No panic
//! crosses the boundary.
#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;

use knorke_report::{Image, Mark, Report, write_report};

/// `KR_API_VERSION`.
pub const API_VERSION: u32 = 1;

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(text: &str) {
    let c = CString::new(text.replace('\0', " ")).unwrap_or_default();
    LAST_ERROR.with(|e| *e.borrow_mut() = c);
}

/// `kr_api_version`.
#[unsafe(no_mangle)]
pub extern "C" fn kr_api_version() -> u32 {
    API_VERSION
}

/// `kr_last_error`.
#[unsafe(no_mangle)]
pub extern "C" fn kr_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// A string from C, empty for null.
///
/// # Safety
/// `p` is null or a 0-terminated string.
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: 0-terminated (contract).
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// `kr_write_report`.
///
/// # Safety
/// See the header and the crate contract.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn kr_write_report(
    dir: *const c_char,
    report_text: *const c_char,
    marks: *const KrMark,
    mark_count: u32,
    meta: *const *const c_char,
    meta_count: u32,
    rgba: *const u8,
    width: u32,
    height: u32,
    date: *const c_char,
    folder_out: *mut c_char,
    folder_cap: u32,
) -> i32 {
    let run = AssertUnwindSafe(|| -> Result<i32, String> {
        if dir.is_null()
            || (mark_count > 0 && marks.is_null())
            || (meta_count > 0 && meta.is_null())
        {
            return Err("knorke.report.argument: null pointer".into());
        }
        // SAFETY: strings and arrays as the header says (contract).
        let report = unsafe {
            let marks = if mark_count > 0 {
                std::slice::from_raw_parts(marks, mark_count as usize)
            } else {
                &[]
            };
            let meta = if meta_count > 0 {
                std::slice::from_raw_parts(meta, 2 * meta_count as usize)
            } else {
                &[]
            };
            let image = if rgba.is_null() {
                None
            } else {
                let len = (width as usize) * (height as usize) * 4;
                Some(Image {
                    width,
                    height,
                    rgba: std::slice::from_raw_parts(rgba, len),
                })
            };
            Report {
                text: text(report_text),
                marks: marks
                    .iter()
                    .map(|m| Mark {
                        x: m.x,
                        y: m.y,
                        w: m.w,
                        h: m.h,
                        note: text(m.note),
                    })
                    .collect(),
                meta: meta
                    .chunks(2)
                    .map(|kv| (text(kv[0]), text(kv[1])))
                    .collect(),
                image,
            }
        };
        // SAFETY: 0-terminated strings (contract).
        let (dir, date) = unsafe { (text(dir), text(date)) };
        let folder = write_report(Path::new(&dir), &report, &date)
            .map_err(|d| format!("{}: {} ({})", d.code, d.message, d.path.unwrap_or_default()))?;
        if !folder_out.is_null() && folder_cap > 0 {
            let s = folder.display().to_string();
            let n = s.len().min(folder_cap as usize - 1);
            // SAFETY: room for folder_cap bytes (contract).
            unsafe {
                std::ptr::copy_nonoverlapping(s.as_ptr(), folder_out.cast::<u8>(), n);
                *folder_out.add(n) = 0;
            }
        }
        let id = folder
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.parse::<i32>().ok())
            .unwrap_or(0);
        Ok(id)
    });
    match catch_unwind(run) {
        Ok(Ok(id)) => {
            set_error("");
            id
        }
        Ok(Err(e)) => {
            set_error(&e);
            0
        }
        Err(_) => {
            set_error("knorke.report.panic: internal error");
            0
        }
    }
}

/// `kr_mark`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct KrMark {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
    /// Note, may be null.
    pub note: *const c_char,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_through_the_c_form() {
        let dir = std::env::temp_dir().join(format!("knorke-report-c-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let d = CString::new(dir.display().to_string()).unwrap();
        let t = CString::new("Car drives through a wall").unwrap();
        let note = CString::new("here").unwrap();
        let marks = [KrMark {
            x: 0,
            y: 0,
            w: 2,
            h: 2,
            note: note.as_ptr(),
        }];
        let (k, v) = (
            CString::new("mission").unwrap(),
            CString::new("15").unwrap(),
        );
        let meta = [k.as_ptr(), v.as_ptr()];
        let px = [200u8; 4 * 4 * 4];
        let date = CString::new("2026-12-05").unwrap();
        let mut out = [0 as c_char; 512];
        // SAFETY: all pointers valid as the header says.
        let id = unsafe {
            kr_write_report(
                d.as_ptr(),
                t.as_ptr(),
                marks.as_ptr(),
                1,
                meta.as_ptr(),
                1,
                px.as_ptr(),
                4,
                4,
                date.as_ptr(),
                out.as_mut_ptr(),
                out.len() as u32,
            )
        };
        assert_eq!(id, 1);
        // SAFETY: written 0-terminated above.
        let folder = unsafe { CStr::from_ptr(out.as_ptr()) }
            .to_str()
            .unwrap()
            .to_owned();
        assert!(Path::new(&folder).join("marked.png").is_file());
        // SAFETY: a null dir is refused, nothing else is read.
        let bad = unsafe {
            kr_write_report(
                std::ptr::null(),
                t.as_ptr(),
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                0,
                std::ptr::null(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(bad, 0);
        // SAFETY: valid until the next call on this thread.
        let e = unsafe { CStr::from_ptr(kr_last_error()) }
            .to_str()
            .unwrap()
            .to_owned();
        assert!(e.starts_with("knorke.report.argument"));
        assert_eq!(kr_api_version(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
