//! FLAC decoder (fixed and LPC subframes, Rice residuals, all stereo modes, 4..32 bit).
//! Checksums (CRC8/CRC16, MD5) are not verified; a damaged stream shows up as a decode error
//! or as noise, and the samples are only ever loaded from files the user chose.

use crate::sample::{FLAC, Sample, err};
use knorke_types::Diagnostic;

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn eof() -> Diagnostic {
        err(FLAC, "unexpected end of data")
    }

    fn read(&mut self, n: u32) -> Result<u64, Diagnostic> {
        let mut v = 0u64;
        let mut left = n;
        while left > 0 {
            let byte = *self.d.get(self.pos >> 3).ok_or_else(Self::eof)?;
            let avail = 8 - (self.pos & 7) as u32;
            let take = avail.min(left);
            let bits = (u64::from(byte) >> (avail - take)) & ((1 << take) - 1);
            v = (v << take) | bits;
            self.pos += take as usize;
            left -= take;
        }
        Ok(v)
    }

    fn signed(&mut self, n: u32) -> Result<i64, Diagnostic> {
        if n == 0 {
            return Ok(0);
        }
        let v = self.read(n)? as i64;
        Ok((v << (64 - n)) >> (64 - n))
    }

    /// Zeros before the next one bit.
    fn unary(&mut self) -> Result<u64, Diagnostic> {
        let mut n = 0u64;
        loop {
            let byte = *self.d.get(self.pos >> 3).ok_or_else(Self::eof)?;
            let shift = (self.pos & 7) as u32;
            let rest = byte << shift;
            if rest != 0 {
                let z = rest.leading_zeros();
                self.pos += z as usize + 1;
                return Ok(n + u64::from(z));
            }
            n += u64::from(8 - shift);
            self.pos += (8 - shift) as usize;
        }
    }

    fn align(&mut self) {
        self.pos = (self.pos + 7) & !7;
    }
}

fn residual(
    r: &mut Bits<'_>,
    out: &mut [i64],
    block: usize,
    order: usize,
) -> Result<(), Diagnostic> {
    let method = r.read(2)?;
    if method > 1 {
        return Err(err(FLAC, "bad residual coding method"));
    }
    let (pbits, escape) = if method == 0 { (4, 15) } else { (5, 31) };
    let porder = r.read(4)? as u32;
    let parts = 1usize << porder;
    if block >> porder < order || !block.is_multiple_of(parts) {
        return Err(err(FLAC, "bad partition order"));
    }
    let mut at = order;
    for p in 0..parts {
        let n = (block >> porder) - if p == 0 { order } else { 0 };
        let k = r.read(pbits)? as u32;
        if k == escape {
            let bits = r.read(5)? as u32;
            for o in &mut out[at..at + n] {
                *o = r.signed(bits)?;
            }
        } else {
            for o in &mut out[at..at + n] {
                let q = r.unary()?;
                let u = (q << k) | r.read(k)?;
                *o = ((u >> 1) as i64) ^ -((u & 1) as i64);
            }
        }
        at += n;
    }
    Ok(())
}

fn reconstruct(prediction: i128, residual: i64, bps: u32) -> Result<i64, Diagnostic> {
    let value = prediction + i128::from(residual);
    let limit = 1i128 << (bps - 1);
    if !(-limit..limit).contains(&value) {
        return Err(err(FLAC, "sample exceeds bit depth"));
    }
    Ok(value as i64)
}

fn subframe(r: &mut Bits<'_>, out: &mut [i64], bps: u32) -> Result<(), Diagnostic> {
    let block = out.len();
    r.read(1)?;
    let kind = r.read(6)? as u32;
    let wasted = if r.read(1)? == 1 {
        let zeros = r.unary()?;
        if zeros + 1 >= u64::from(bps) {
            return Err(err(FLAC, "invalid wasted bits"));
        }
        zeros as u32 + 1
    } else {
        0
    };
    let bps = bps - wasted;
    match kind {
        0 => out.fill(r.signed(bps)?),
        1 => {
            for o in out.iter_mut() {
                *o = r.signed(bps)?;
            }
        }
        8..=12 => {
            let order = (kind - 8) as usize;
            if order > block {
                return Err(err(FLAC, "block shorter than predictor order"));
            }
            for o in &mut out[..order] {
                *o = r.signed(bps)?;
            }
            residual(r, out, block, order)?;
            const FIXED: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];
            for i in order..block {
                let mut p = 0i128;
                for (j, c) in FIXED[order].iter().enumerate() {
                    p += i128::from(*c) * i128::from(out[i - 1 - j]);
                }
                out[i] = reconstruct(p, out[i], bps)?;
            }
        }
        32..=63 => {
            let order = (kind - 31) as usize;
            if order > block {
                return Err(err(FLAC, "block shorter than predictor order"));
            }
            for o in &mut out[..order] {
                *o = r.signed(bps)?;
            }
            let precision = r.read(4)? as u32 + 1;
            let shift = r.signed(5)?;
            if precision > 15 || shift < 0 {
                return Err(err(FLAC, "bad LPC parameters"));
            }
            let mut coef = [0i64; 32];
            for c in &mut coef[..order] {
                *c = r.signed(precision)?;
            }
            residual(r, out, block, order)?;
            for i in order..block {
                let mut p = 0i128;
                for (j, c) in coef[..order].iter().enumerate() {
                    p += i128::from(*c) * i128::from(out[i - 1 - j]);
                }
                out[i] = reconstruct(p >> shift, out[i], bps)?;
            }
        }
        _ => return Err(err(FLAC, "reserved subframe type")),
    }
    if wasted > 0 {
        for o in out.iter_mut() {
            *o <<= wasted;
        }
    }
    Ok(())
}

/// Decodes a FLAC stream (mono or stereo) to `f32`.
pub fn decode(bytes: &[u8]) -> Result<Sample, Diagnostic> {
    if bytes.len() < 42 || &bytes[0..4] != b"fLaC" {
        return Err(err(FLAC, "not a FLAC file"));
    }
    let mut at = 4;
    let mut info = None;
    loop {
        let h = *bytes.get(at).ok_or_else(Bits::eof)?;
        let len = bytes
            .get(at + 1..at + 4)
            .map(|b| (usize::from(b[0]) << 16) | (usize::from(b[1]) << 8) | usize::from(b[2]))
            .ok_or_else(Bits::eof)?;
        if len > bytes.len() - at - 4 {
            return Err(Bits::eof());
        }
        if h & 0x7F == 0 {
            if len != 34 || info.is_some() {
                return Err(err(FLAC, "bad STREAMINFO"));
            }
            let b = bytes.get(at + 4..at + 4 + 18).ok_or_else(Bits::eof)?;
            let rate = (u32::from(b[10]) << 12) | (u32::from(b[11]) << 4) | u32::from(b[12] >> 4);
            let channels = u32::from((b[12] >> 1) & 7) + 1;
            let bps = (u32::from(b[12] & 1) << 4 | u32::from(b[13] >> 4)) + 1;
            let total = (u64::from(b[13] & 15) << 32)
                | (u64::from(b[14]) << 24)
                | (u64::from(b[15]) << 16)
                | (u64::from(b[16]) << 8)
                | u64::from(b[17]);
            info = Some((rate, channels, bps, total));
        }
        at += 4 + len;
        if h & 0x80 != 0 {
            break;
        }
    }
    let (rate, channels, bps_info, total) = info.ok_or_else(|| err(FLAC, "no STREAMINFO"))?;
    if !(1..=2).contains(&channels) || rate == 0 {
        return Err(err(FLAC, format!("{channels} channels at {rate} Hz")));
    }
    let nch = channels as usize;
    if bps_info < 4 {
        return Err(err(FLAC, "bad bit depth"));
    }
    // STREAMINFO is untrusted. Grow only as we decode complete frames.
    let mut data = Vec::new();
    let scale = 1.0 / (1u64 << (bps_info - 1)) as f32;
    let mut r = Bits {
        d: bytes,
        pos: at * 8,
    };
    let mut buf: Vec<Vec<i64>> = vec![Vec::new(); nch];
    while (r.pos >> 3) < bytes.len() {
        if r.read(14)? != 0x3FFE {
            return Err(err(FLAC, "lost frame sync"));
        }
        r.read(2)?;
        let bs_code = r.read(4)? as u32;
        let sr_code = r.read(4)?;
        let assign = r.read(4)? as u32;
        let ss_code = r.read(3)?;
        r.read(1)?;
        let lead = r.read(8)? as u8;
        for _ in 0..lead.leading_ones().saturating_sub(1) {
            r.read(8)?;
        }
        let block = match bs_code {
            1 => 192,
            2..=5 => 576 << (bs_code - 2),
            6 => r.read(8)? as usize + 1,
            7 => r.read(16)? as usize + 1,
            8..=15 => 256 << (bs_code - 8),
            _ => return Err(err(FLAC, "reserved block size")),
        };
        match sr_code {
            12 => {
                r.read(8)?;
            }
            13 | 14 => {
                r.read(16)?;
            }
            _ => {}
        }
        r.read(8)?;
        let bps = match ss_code {
            0 => bps_info,
            1 => 8,
            2 => 12,
            4 => 16,
            5 => 20,
            6 => 24,
            7 => 32,
            _ => return Err(err(FLAC, "reserved sample size")),
        };
        if bps != bps_info {
            return Err(err(FLAC, "inconsistent bit depth"));
        }
        let frame_channels = match assign {
            0..=7 => assign as usize + 1,
            8..=10 => 2,
            _ => return Err(err(FLAC, "reserved channel assignment")),
        };
        if frame_channels != nch {
            return Err(err(FLAC, "channel count changes inside the stream"));
        }
        for (c, b) in buf.iter_mut().enumerate() {
            b.clear();
            b.resize(block, 0);
            let extra = u32::from(
                (assign == 8 && c == 1) || (assign == 9 && c == 0) || (assign == 10 && c == 1),
            );
            subframe(&mut r, b, bps + extra)?;
        }
        r.align();
        r.read(16)?;
        match assign {
            8 => {
                for i in 0..block {
                    buf[1][i] = buf[0][i] - buf[1][i];
                }
            }
            9 => {
                for i in 0..block {
                    buf[0][i] += buf[1][i];
                }
            }
            10 => {
                for i in 0..block {
                    let side = buf[1][i];
                    let mid = (buf[0][i] << 1) | (side & 1);
                    buf[0][i] = (mid + side) >> 1;
                    buf[1][i] = (mid - side) >> 1;
                }
            }
            _ => {}
        }
        data.try_reserve(block * nch)
            .map_err(|_| err(FLAC, "sample too large"))?;
        for i in 0..block {
            for c in &buf {
                data.push(c[i] as f32 * scale);
            }
        }
    }
    if data.is_empty() || (total != 0 && (data.len() / nch) as u64 != total) {
        return Err(err(FLAC, "wrong frame count"));
    }
    Ok(Sample {
        rate,
        channels: channels as u8,
        data,
        file_loop: None,
    })
}
