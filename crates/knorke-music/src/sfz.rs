//! SFZ text: the subset samplers need for orchestral, piano, drum and guitar libraries.
//!
//! Understood headers: `<control>` (`default_path`), `<global>`, `<master>`, `<group>`,
//! `<region>`; `#define $NAME value` and `#include "file"`. Understood opcodes per region:
//! `sample`, `key`, `lokey`, `hikey`, `pitch_keycenter`, `lovel`, `hivel`, `tune`, `transpose`,
//! `pitch_keytrack`, `volume`, `pan`, `offset`, `end`, `loop_mode`, `loop_start`, `loop_end`,
//! `ampeg_attack/decay/sustain/release`, `amp_veltrack`, `group`, `off_by`, `trigger`,
//! `lorand`/`hirand`, `seq_length`/`seq_position`, controller conditions `loccN`/`hiccN`
//! (with `<control> set_ccN` start values) and keyswitches (`sw_lokey`, `sw_hikey`,
//! `sw_default`, `sw_last`). Everything else (filters, LFOs, CC
//! modulation, effects) is ignored without error, so a library that uses it still loads and
//! plays, only plainer. Release triggers (`trigger=release*`) are skipped.

use crate::sample::{SFZ, err};
use knorke_math::det;
use knorke_types::Diagnostic;
use std::collections::BTreeMap;

/// How a region loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopMode {
    /// Plays once; a note off fades it.
    NoLoop,
    /// Plays to its end and ignores note off (drums).
    OneShot,
    /// Loops until it fades out.
    Continuous,
    /// Loops while the key is down, then plays on to the end.
    Sustain,
}

/// One zone of an instrument, with every value resolved and in engine units.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    /// Sample file as written in the SFZ (default path applied, `/` separators).
    pub sample: String,
    /// Index into [`crate::Instrument::samples`]; `None` while the file is not loaded.
    pub sample_index: Option<usize>,
    /// Lowest key.
    pub lokey: u8,
    /// Highest key.
    pub hikey: u8,
    /// Lowest velocity.
    pub lovel: u8,
    /// Highest velocity.
    pub hivel: u8,
    /// Key at which the sample plays at its own pitch.
    pub center: u8,
    /// Pitch change per key in cents (100 normal, 0 for drums).
    pub keytrack: f32,
    /// Fine tuning in cents (`tune` plus 100 per `transpose` semitone).
    pub tune: f32,
    /// Gain in dB.
    pub volume_db: f32,
    /// Position `-1` (left) to `1` (right).
    pub pan: f32,
    /// First frame played.
    pub offset: u32,
    /// Last frame played (inclusive), if set.
    pub end: Option<u32>,
    /// Loop behaviour; `None` means: use the loop in the sample file, if there is one.
    pub loop_mode: Option<LoopMode>,
    /// Loop start frame, if set.
    pub loop_start: Option<u32>,
    /// Loop end frame (inclusive), if set.
    pub loop_end: Option<u32>,
    /// Envelope times in seconds.
    pub attack: f32,
    /// Decay in seconds.
    pub decay: f32,
    /// Sustain level `0..=1`.
    pub sustain: f32,
    /// Release in seconds.
    pub release: f32,
    /// How much velocity changes the level, `0..=1`.
    pub veltrack: f32,
    /// Exclusive group (a new note of the group cuts voices whose `off_by` is this number).
    pub group: u32,
    /// Group that cuts this region's voices.
    pub off_by: u32,
    /// Random range `lorand..hirand` (a deterministic per-note value picks the region).
    pub rand: (f32, f32),
    /// Round robin: `(length, position)`, position counted from 1; length 0 means unused.
    pub seq: (u32, u32),
    /// Controller conditions `(controller, lowest, highest)` from `loccN`/`hiccN`: the region
    /// plays only while every controller is in range.
    pub cc: Vec<(u8, u8, u8)>,
    /// Keyswitch: the region plays only after this key of the switch range was last played.
    pub sw_last: Option<u8>,
}

type Opcodes = BTreeMap<String, String>;

/// A note name (`c4`, `f#3`, `eb2`; `c4` is 60) or a number.
pub fn note(text: &str) -> Option<u8> {
    let t = text.trim();
    if let Ok(n) = t.parse::<i32>() {
        return u8::try_from(n).ok().filter(|&n| n < 128);
    }
    let b = t.to_ascii_lowercase().into_bytes();
    let base: i32 = match b.first()? {
        b'c' => 0,
        b'd' => 2,
        b'e' => 4,
        b'f' => 5,
        b'g' => 7,
        b'a' => 9,
        b'b' => 11,
        _ => return None,
    };
    let mut i = 1;
    let mut acc = 0;
    match b.get(1) {
        Some(b'#') => {
            acc = 1;
            i = 2;
        }
        Some(b'b') => {
            acc = -1;
            i = 2;
        }
        _ => {}
    }
    let oct: i32 = std::str::from_utf8(&b[i..]).ok()?.parse().ok()?;
    if !(-2..=10).contains(&oct) {
        return None;
    }
    u8::try_from(12 * (oct + 1) + base + acc)
        .ok()
        .filter(|&n| n < 128)
}

fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        rest = rest[i + 2..].split_once("*/").map_or("", |(_, r)| r);
    }
    out.push_str(rest);
    out.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Applies `#define` and `#include` (also in the middle of a line); `read` returns an
/// included file's text. Later `#define`s of a name win.
fn preprocess(
    text: &str,
    read: &mut dyn FnMut(&str) -> Result<String, Diagnostic>,
    defines: &mut Vec<(String, String)>,
    depth: u32,
) -> Result<String, Diagnostic> {
    if depth > 8 {
        return Err(err(SFZ, "#include nested too deep"));
    }
    let mut out = String::new();
    for line in strip_comments(text).lines() {
        let mut rest = line;
        loop {
            let t = rest.trim_start();
            if let Some(r) = t.strip_prefix("#define") {
                let r = r.trim();
                let (name, value) = r.split_once(char::is_whitespace).unwrap_or((r, ""));
                defines.push((name.to_string(), value.trim().to_string()));
                break;
            }
            let Some(i) = rest.find("#include") else {
                out.push_str(&substitute(rest, defines));
                out.push('\n');
                break;
            };
            out.push_str(&substitute(&rest[..i], defines));
            let after = rest[i + 8..].trim_start();
            let (path, tail) = match after.strip_prefix('"').and_then(|a| a.split_once('"')) {
                Some((p, t)) => (p, t),
                None => return Err(err(SFZ, "#include without a quoted file name")),
            };
            let inner = read(&path.replace('\\', "/"))?;
            out.push_str(&preprocess(&inner, read, defines, depth + 1)?);
            out.push('\n');
            rest = tail;
        }
    }
    Ok(out)
}

fn substitute(text: &str, defines: &[(String, String)]) -> String {
    let mut l = text.to_string();
    // Longest names first, so `$KEY2` is not eaten by `$KEY`; among equal names the newest.
    let mut order: Vec<&(String, String)> = defines.iter().rev().collect();
    order.sort_by_key(|d| std::cmp::Reverse(d.0.len()));
    for (name, value) in order {
        if l.contains(name.as_str()) {
            l = l.replace(name.as_str(), value);
        }
    }
    l
}

fn ident_end(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
        i += 1;
    }
    i
}

enum Token {
    Header(String),
    Opcode(String, String),
}

fn tokens(text: &str) -> Vec<Token> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
        } else if b[i] == b'<' {
            let end = text[i..].find('>').map_or(b.len(), |e| i + e);
            out.push(Token::Header(text[i + 1..end].trim().to_string()));
            i = end + 1;
        } else {
            let k = ident_end(b, i);
            if k >= b.len() || b[k] != b'=' || k == i {
                // Stray text: skip the word.
                i = k.max(i + 1);
                continue;
            }
            let start = k + 1;
            let mut j = start;
            while j < b.len() {
                if b[j] == b'<' {
                    break;
                }
                if b[j].is_ascii_whitespace() {
                    let mut n = j;
                    while n < b.len() && b[n].is_ascii_whitespace() {
                        n += 1;
                    }
                    let e = ident_end(b, n);
                    if e > n && e < b.len() && b[e] == b'=' {
                        break;
                    }
                    j = n;
                } else {
                    j += 1;
                }
            }
            out.push(Token::Opcode(
                text[i..k].to_ascii_lowercase(),
                text[start..j.min(b.len())].trim().to_string(),
            ));
            i = j;
        }
    }
    out
}

fn num(o: &Opcodes, key: &str) -> Option<f32> {
    o.get(key)?.trim().parse().ok()
}

fn key_of(o: &Opcodes, key: &str) -> Option<u8> {
    note(o.get(key)?)
}

fn uint(o: &Opcodes, key: &str) -> Option<u32> {
    o.get(key)?.trim().parse().ok()
}

fn conditions(o: &Opcodes) -> Vec<(u8, u8, u8)> {
    let mut out: Vec<(u8, u8, u8)> = Vec::new();
    for (k, v) in o {
        let (hi, n) = match (k.strip_prefix("locc"), k.strip_prefix("hicc")) {
            (Some(n), _) => (false, n),
            (_, Some(n)) => (true, n),
            _ => continue,
        };
        let (Ok(n), Ok(v)) = (n.parse::<u8>(), v.trim().parse::<u8>()) else {
            continue;
        };
        if n > 127 {
            continue;
        }
        let at = out.iter().position(|c| c.0 == n).unwrap_or_else(|| {
            out.push((n, 0, 127));
            out.len() - 1
        });
        if hi {
            out[at].2 = v.min(127);
        } else {
            out[at].1 = v.min(127);
        }
    }
    out
}

fn region(o: &Opcodes, default_path: &str) -> Result<Option<Region>, Diagnostic> {
    let Some(sample) = o.get("sample") else {
        return Ok(None);
    };
    let sample = sample.replace('\\', "/");
    // A -1 key range disables note triggers (e.g. Salamander pedal noises).
    if sample.is_empty()
        || ["key", "lokey", "hikey"]
            .iter()
            .any(|k| o.get(*k).is_some_and(|v| v == "-1"))
        || o.get("trigger")
            .is_some_and(|t| t.trim().starts_with("release"))
    {
        return Ok(None);
    }
    for k in ["key", "lokey", "hikey", "pitch_keycenter"] {
        if o.contains_key(k) && key_of(o, k).is_none() {
            return Err(err(SFZ, format!("invalid {k}")));
        }
    }
    let key = key_of(o, "key");
    let lokey = key.or(key_of(o, "lokey")).unwrap_or(0);
    let hikey = key.or(key_of(o, "hikey")).unwrap_or(127);
    let center = key_of(o, "pitch_keycenter").or(key).unwrap_or(60);
    let loop_mode = o.get("loop_mode").and_then(|m| match m.trim() {
        "no_loop" => Some(LoopMode::NoLoop),
        "one_shot" => Some(LoopMode::OneShot),
        "loop_continuous" => Some(LoopMode::Continuous),
        "loop_sustain" => Some(LoopMode::Sustain),
        _ => None,
    });
    let r = Region {
        sample: format!("{default_path}{sample}"),
        sample_index: None,
        lokey,
        hikey,
        lovel: uint(o, "lovel").map_or(0, |v| v.min(127) as u8),
        hivel: uint(o, "hivel").map_or(127, |v| v.min(127) as u8),
        center,
        keytrack: num(o, "pitch_keytrack").unwrap_or(100.0),
        tune: num(o, "tune").unwrap_or(0.0) + 100.0 * num(o, "transpose").unwrap_or(0.0),
        volume_db: num(o, "volume").unwrap_or(0.0),
        pan: (num(o, "pan").unwrap_or(0.0) / 100.0).clamp(-1.0, 1.0),
        offset: uint(o, "offset").unwrap_or(0),
        end: uint(o, "end"),
        loop_mode,
        loop_start: uint(o, "loop_start").or(uint(o, "loopstart")),
        loop_end: uint(o, "loop_end").or(uint(o, "loopend")),
        attack: det::max(num(o, "ampeg_attack").unwrap_or(0.0), 0.0),
        decay: det::max(num(o, "ampeg_decay").unwrap_or(0.0), 0.0),
        sustain: (num(o, "ampeg_sustain").unwrap_or(100.0) / 100.0).clamp(0.0, 1.0),
        release: det::max(num(o, "ampeg_release").unwrap_or(0.0), 0.0),
        veltrack: (num(o, "amp_veltrack").unwrap_or(100.0) / 100.0).clamp(0.0, 1.0),
        group: uint(o, "group").unwrap_or(0),
        off_by: uint(o, "off_by").unwrap_or(0),
        rand: (
            num(o, "lorand").unwrap_or(0.0),
            num(o, "hirand").unwrap_or(1.0),
        ),
        seq: (
            uint(o, "seq_length").unwrap_or(0),
            uint(o, "seq_position").unwrap_or(1),
        ),
        cc: conditions(o),
        sw_last: key_of(o, "sw_last"),
    };
    if r.lokey > r.hikey || r.lovel > r.hivel {
        return Err(err(SFZ, "reversed key or velocity range"));
    }
    Ok(Some(r))
}

fn note_switch(o: &Opcodes, range: &mut Option<(u8, u8)>, default: &mut Option<u8>) {
    if let (Some(lo), Some(hi)) = (key_of(o, "sw_lokey"), key_of(o, "sw_hikey")) {
        *range = Some((lo, hi));
    }
    if let Some(d) = key_of(o, "sw_default") {
        *default = Some(d);
    }
}

/// What an SFZ text holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    /// The playable regions.
    pub regions: Vec<Region>,
    /// Controller start values from `<control> set_ccN=V`.
    pub set_cc: Vec<(u8, u8)>,
    /// Keyswitch key range `sw_lokey..=sw_hikey`: notes there select articulations and sound
    /// nothing.
    pub sw_range: Option<(u8, u8)>,
    /// Keyswitch active before any switch key was played.
    pub sw_default: Option<u8>,
}

/// Parses SFZ `text`. `read` returns the text of an `#include`d file.
pub fn parse(
    text: &str,
    read: &mut dyn FnMut(&str) -> Result<String, Diagnostic>,
) -> Result<Parsed, Diagnostic> {
    let text = preprocess(text, read, &mut Vec::new(), 0)?;
    let mut default_path = String::new();
    let (mut global, mut master, mut group, mut cur) = (
        Opcodes::new(),
        Opcodes::new(),
        Opcodes::new(),
        Opcodes::new(),
    );
    // 0 = none, 1 control, 2 global, 3 master, 4 group, 5 region.
    let mut scope = 0u8;
    let mut regions = Vec::new();
    let mut set_cc = Vec::new();
    let (mut sw_range, mut sw_default) = (None, None);
    for t in tokens(&text) {
        match t {
            Token::Header(h) => {
                if scope == 5 {
                    let mut all = global.clone();
                    all.extend(master.clone());
                    all.extend(group.clone());
                    all.extend(cur.clone());
                    note_switch(&all, &mut sw_range, &mut sw_default);
                    regions.extend(region(&all, &default_path)?);
                }
                cur.clear();
                scope = match h.as_str() {
                    "control" => 1,
                    "global" => {
                        global.clear();
                        master.clear();
                        group.clear();
                        2
                    }
                    "master" => {
                        master.clear();
                        group.clear();
                        3
                    }
                    "group" => {
                        group.clear();
                        4
                    }
                    "region" => 5,
                    _ => 0,
                };
            }
            Token::Opcode(k, v) => match scope {
                1 if k.starts_with("set_cc") => {
                    if let (Ok(n), Ok(v)) = (k[6..].parse::<u8>(), v.trim().parse::<u8>()) {
                        set_cc.push((n.min(127), v.min(127)));
                    }
                }
                1 if k == "default_path" => {
                    default_path = v.replace('\\', "/");
                    if !default_path.is_empty() && !default_path.ends_with('/') {
                        default_path.push('/');
                    }
                }
                2 => {
                    global.insert(k, v);
                }
                3 => {
                    master.insert(k, v);
                }
                4 => {
                    group.insert(k, v);
                }
                5 => {
                    cur.insert(k, v);
                }
                _ => {}
            },
        }
    }
    if scope == 5 {
        let mut all = global.clone();
        all.extend(master.clone());
        all.extend(group.clone());
        all.extend(cur.clone());
        note_switch(&all, &mut sw_range, &mut sw_default);
        regions.extend(region(&all, &default_path)?);
    }
    if regions.is_empty() {
        return Err(err(SFZ, "no playable region found"));
    }
    Ok(Parsed {
        regions,
        set_cc,
        sw_range,
        sw_default,
    })
}
