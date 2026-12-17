//! A small stereo room reverb (Freeverb layout: parallel comb filters into series allpasses).
//! All buffers are allocated in [`Reverb::new`]; processing is per frame and allocation free.

const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS: [usize; 4] = [556, 441, 341, 225];
const SPREAD: usize = 23;

#[derive(Debug)]
struct Comb {
    buf: Vec<f32>,
    at: usize,
    lp: f32,
}

#[derive(Debug)]
struct Allpass {
    buf: Vec<f32>,
    at: usize,
}

/// Stereo reverb.
#[derive(Debug)]
pub struct Reverb {
    combs: [Vec<Comb>; 2],
    allpass: [Vec<Allpass>; 2],
    feedback: f32,
    damp: f32,
    quiet: usize,
    window: usize,
    /// Wet level.
    pub wet: f32,
}

impl Reverb {
    pub(crate) fn silent(&self) -> bool {
        self.wet == 0. || self.quiet >= self.window
    }

    pub(crate) fn reset(&mut self) {
        for c in self.combs.iter_mut().flatten() {
            c.at = 0;
            c.lp = 0.;
            c.buf.fill(0.);
        }
        for a in self.allpass.iter_mut().flatten() {
            a.at = 0;
            a.buf.fill(0.);
        }
        self.quiet = self.window;
    }

    /// A reverb for `rate` Hz. `room` (0..1) is the decay length, `damp` (0..1) how fast
    /// highs die away, `wet` the level added to the dry signal.
    pub fn new(rate: u32, room: f32, damp: f32, wet: f32) -> Self {
        let scale = |n: usize, extra: usize| ((n + extra) * rate as usize / 44_100).max(1);
        let side = |extra: usize| {
            (
                COMBS
                    .iter()
                    .map(|&n| Comb {
                        buf: vec![0.0; scale(n, extra)],
                        at: 0,
                        lp: 0.0,
                    })
                    .collect::<Vec<_>>(),
                ALLPASS
                    .iter()
                    .map(|&n| Allpass {
                        buf: vec![0.0; scale(n, extra)],
                        at: 0,
                    })
                    .collect::<Vec<_>>(),
            )
        };
        let (cl, al) = side(0);
        let (cr, ar) = side(SPREAD);
        // Cover the longest path before declaring a silent gap to be the end.
        let window = scale(1617, SPREAD) + ALLPASS.iter().map(|&n| scale(n, SPREAD)).sum::<usize>();
        Self {
            window,
            quiet: window,
            combs: [cl, cr],
            allpass: [al, ar],
            feedback: 0.7 + 0.28 * room.clamp(0.0, 1.0),
            damp: damp.clamp(0.0, 0.99),
            wet,
        }
    }

    /// Adds the reverb of interleaved stereo `buf` to `buf`.
    pub fn process(&mut self, buf: &mut [f32]) {
        for f in buf.as_chunks_mut::<2>().0 {
            let input = (f[0] + f[1]) * 0.015;
            let mut wet = [0.0f32; 2];
            for ch in 0..2 {
                let mut sum = 0.0;
                for c in &mut self.combs[ch] {
                    let y = c.buf[c.at];
                    c.lp = y * (1.0 - self.damp) + c.lp * self.damp;
                    c.buf[c.at] = input + c.lp * self.feedback;
                    c.at += 1;
                    if c.at == c.buf.len() {
                        c.at = 0;
                    }
                    sum += y;
                }
                for a in &mut self.allpass[ch] {
                    let y = a.buf[a.at];
                    a.buf[a.at] = sum + y * 0.5;
                    sum = y - sum;
                    a.at += 1;
                    if a.at == a.buf.len() {
                        a.at = 0;
                    }
                }
                wet[ch] = sum;
            }
            if input != 0. || wet.iter().any(|v| (v * self.wet).abs() > 1e-6) {
                self.quiet = 0;
            } else {
                self.quiet = self.quiet.saturating_add(1);
            }
            f[0] += wet[0] * self.wet;
            f[1] += wet[1] * self.wet;
        }
    }
}
