//! How large to draw so that a frame takes no longer than it may.

/// Picks the share of the target's width and height the 3D picture is drawn at, by how long the
/// last frames took: less when they take too long, more when there is time to spare. The host draws
/// at that size and brings the picture to its target with `Upscaler`.
///
/// It reads no clock. Tell it the time of the work, not of the frame: with vertical sync a frame
/// always takes as long as the screen shows it, and the share would never rise.
///
/// It goes down at once and up only after a second's worth of quiet frames, longer each time the
/// larger picture turned out too slow, so the picture does not pump. Every other size makes the
/// renderer's maps anew, which is why there are only a few.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicResolution {
    target: f32,
    smallest: f32,
    steps: u32,
    /// From 0 (smallest) to `steps` (all of it).
    step: u32,
    /// Smoothed time of a frame at this step, in ms; `None` = none seen yet.
    taken: Option<f32>,
    /// Frames since the last step, and of those the ones in a row with time to spare.
    since: u32,
    spare: u32,
    /// Frames with time to spare before the next step up.
    wait: u32,
    /// Whether the last step went up.
    rose: bool,
}

/// Frames until the time at a new size counts: the first ones carry the making of the maps and
/// frames that were still under way.
const SETTLE: u32 = 4;
const WAIT: u32 = 60;
/// Longest wait, reached when step after step up was too slow.
const WAIT_MOST: u32 = 60 * 16;

impl DynamicResolution {
    /// Frames may take `target` ms; the picture gets no smaller than the share `smallest` of the
    /// target's sides (0.5 = half as wide and high, a quarter of the pixels), in `steps` equal
    /// steps from there to all of it.
    pub fn new(target: f32, smallest: f32, steps: u32) -> Self {
        let steps = steps.max(1);
        Self {
            target: target.max(0.1),
            smallest: smallest.clamp(0.1, 1.0),
            steps,
            step: steps,
            taken: None,
            since: 0,
            spare: 0,
            wait: WAIT,
            rose: false,
        }
    }

    /// The share of the target's width and height to draw at.
    pub fn share(&self) -> f32 {
        self.share_of(self.step)
    }

    fn share_of(&self, step: u32) -> f32 {
        self.smallest + (1.0 - self.smallest) * step as f32 / self.steps as f32
    }

    /// Takes in that the last frame, drawn at [`share`](Self::share), took `ms`, and gives the
    /// share for the next one.
    pub fn next(&mut self, ms: f32) -> f32 {
        self.since += 1;
        if self.since <= SETTLE || !ms.is_finite() {
            return self.share();
        }
        let taken = self.taken.map_or(ms, |t| t + (ms - t) * 0.2);
        self.taken = Some(taken);
        // as if all of the time went into pixels; what does not makes a step up come out cheaper
        let at = |step: u32| taken * (self.share_of(step) / self.share()).powi(2);
        if taken > self.target && self.step > 0 && self.since > 2 * SETTLE {
            let fits = (0..self.step).rev().find(|&s| at(s) <= 0.95 * self.target);
            if self.rose && self.since < WAIT {
                // hardly up and too slow: this size is not worth another try soon
                self.wait = (self.wait * 2).min(WAIT_MOST);
            }
            self.go(fits.unwrap_or(0));
        } else if self.step < self.steps && at(self.step + 1) <= 0.9 * self.target {
            self.spare += 1;
            if self.spare >= self.wait {
                self.go(self.step + 1);
            }
        } else {
            self.spare = 0;
        }
        self.share()
    }

    fn go(&mut self, step: u32) {
        self.rose = step > self.step;
        (self.step, self.since, self.spare, self.taken) = (step, 0, 0, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use knorke_types::{splitmix64, unit_f32};

    /// The shares over `frames` frames that take `fixed` ms and `pixels` ms for a whole picture,
    /// give or take a tenth.
    fn run(r: &mut DynamicResolution, frames: u64, fixed: f32, pixels: f32) -> Vec<f32> {
        let noise = |k| 0.9 + 0.2 * unit_f32(splitmix64(k));
        (0..frames)
            .map(|k| r.next((fixed + pixels * r.share().powi(2)) * noise(k)))
            .collect()
    }

    fn changes(shares: &[f32]) -> usize {
        shares.windows(2).filter(|w| w[0] != w[1]).count()
    }

    #[test]
    fn it_finds_a_size_that_fits_and_stays_there() {
        let mut r = DynamicResolution::new(10.0, 0.5, 5);
        assert_eq!(changes(&run(&mut r, 1000, 2.0, 6.0)), 0, "all fits");
        assert_eq!(r.share(), 1.0);
        // twice the pixels' work: 2 + 16 share² <= 10 from 0.7 on down
        let heavy = run(&mut r, 3000, 2.0, 16.0);
        assert!(heavy[40] <= 0.7 && r.share() >= 0.6, "{heavy:?}");
        let late = &heavy[1500..];
        assert!(changes(late) <= 4, "calm: {}", changes(late));
        let slow = late.iter().filter(|s| **s > 0.7).count();
        assert!(slow * 20 < late.len(), "{slow} frames too large");
        // the work is gone: back to all of it
        run(&mut r, 6000, 2.0, 5.0);
        assert_eq!(r.share(), 1.0);
        // far too much: the smallest, and no smaller
        run(&mut r, 200, 30.0, 30.0);
        assert_eq!(r.share(), 0.5);
        assert_eq!(r.next(f32::NAN), 0.5);
    }

    #[test]
    fn a_short_load_that_takes_several_steps_down_is_soon_forgotten() {
        let mut r = DynamicResolution::new(10.0, 0.5, 5);
        // most of the time does not go into pixels, so each step down gains less than it promised
        let down = run(&mut r, 120, 8.0, 6.0);
        assert!(changes(&down) >= 3 && r.share() == 0.5, "{down:?}");
        // five steps up of a second each
        run(&mut r, 5 * 70, 2.0, 5.0);
        assert_eq!(r.share(), 1.0);
    }
}
