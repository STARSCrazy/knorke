//! WAV files: PCM 8/16/24/32 bit and 32-bit float, mono or stereo, with the loop of a `smpl` chunk.

use crate::sample::{Sample, WAV, err};
use knorke_types::Diagnostic;

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Decodes a WAV file.
pub fn decode(bytes: &[u8]) -> Result<Sample, Diagnostic> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(err(WAV, "not a RIFF/WAVE file"));
    }
    let mut fmt: Option<(u16, u16, u32, u16)> = None;
    let mut data: Option<&[u8]> = None;
    let mut file_loop = None;
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32le(bytes, at + 4) as usize;
        let end = (at + 8)
            .checked_add(len)
            .filter(|&n| n <= bytes.len())
            .ok_or_else(|| err(WAV, "truncated chunk"))?;
        let body = &bytes[at + 8..end];
        match id {
            b"fmt " if body.len() >= 16 => {
                let mut tag = u16le(body, 0);
                if tag == 0xFFFE && body.len() >= 26 {
                    tag = u16le(body, 24);
                }
                fmt = Some((tag, u16le(body, 2), u32le(body, 4), u16le(body, 14)));
            }
            b"data" => data = Some(body),
            b"smpl" if body.len() >= 36 + 24 && u32le(body, 28) > 0 => {
                // First loop: id, type, start, end (inclusive), fraction, count.
                file_loop = Some((u32le(body, 36 + 8), u32le(body, 36 + 12)));
            }
            _ => {}
        }
        at = end + (len & 1);
    }
    let (tag, channels, rate, bits) = fmt.ok_or_else(|| err(WAV, "no fmt chunk"))?;
    let data = data.ok_or_else(|| err(WAV, "no data chunk"))?;
    if !(1..=2).contains(&channels) || rate == 0 {
        return Err(err(WAV, format!("{channels} channels at {rate} Hz")));
    }
    let width = usize::from(bits / 8);
    let n = data.len() / width.max(1);
    let one = |i: usize| -> f32 {
        let b = &data[i * width..];
        match (tag, bits) {
            (1, 8) => (f32::from(b[0]) - 128.0) / 128.0,
            (1, 16) => f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0,
            (1, 24) => (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0,
            (1, 32) => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0,
            _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        }
    };
    if !matches!((tag, bits), (1, 8 | 16 | 24 | 32) | (3, 32)) {
        return Err(err(WAV, format!("format {tag} with {bits} bits")));
    }
    if n == 0 || !data.len().is_multiple_of(width * usize::from(channels)) {
        return Err(err(WAV, "empty or incomplete PCM frame"));
    }
    let data: Vec<f32> = (0..n).map(one).collect();
    if tag == 3 && !data.iter().all(|v| v.is_finite()) {
        return Err(err(WAV, "non-finite sample"));
    }
    Ok(Sample {
        rate,
        channels: channels as u8,
        data,
        file_loop,
    })
}

/// Writes 16-bit PCM WAV bytes (interleaved `samples`), with a clamp. For tools and tests.
pub fn encode_16(samples: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let len = samples.len() * 2;
    let mut b = Vec::with_capacity(44 + len);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + len as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    b.extend_from_slice(&(channels * 2).to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(len as u32).to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
        b.extend_from_slice(&v.to_le_bytes());
    }
    b
}
