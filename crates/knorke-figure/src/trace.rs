//! What a figure leaves behind and takes along: footprints in soft ground, splashes where its
//! feet go through water, and clothes that get wet and dry again. For the picture only.
//!
//! Once a picture the host gives [`Traces::follow`] where the soles are
//! ([`Figure::soles`](crate::body::Figure::soles)) and what is there ([`Floor`]). Then it puts
//! [`Traces::prints`] into `Scene3d::stains`, [`Traces::drops`] into its draw list and
//! [`Traces::wet`] into [`Actor::wet`](crate::body::Actor::wet).

use std::collections::VecDeque;

use knorke_math::{Srgba8, Vec2, Vec3, det};
use knorke_scene3d::{Bubbles, Burst, Stain, Wet};

/// What is at a place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Floor {
    /// Height of the ground.
    pub ground: f32,
    /// Height of the water over it; not above `ground`: there is none.
    pub water: f32,
    /// It takes footprints: what its colour is multiplied by where it is pressed in.
    pub soft: Option<Srgba8>,
}

impl Floor {
    fn deep(&self) -> f32 {
        det::max(self.water - self.ground, 0.0)
    }
}

/// So many footprints stay; the oldest goes first.
const PRINTS: usize = 160;
/// Half as wide as a print with its rim.
const PRINT: f32 = 0.062;
/// A sole this near to the ground and slower than this stands on it.
const STANDS: (f32, f32) = (0.06, 0.7);
/// A foot this far from its last print makes a new one.
const STRIDE: f32 = 0.18;
/// Seconds until water has smoothed a print.
const WASHED: f32 = 0.5;
/// Seconds until soaked clothes are dry, and metres a second the water in them sinks.
const DRIES: (f32, f32) = (75.0, 0.006);
/// How far water climbs in clothes over its surface.
const CLIMBS: f32 = 0.05;
/// In water this deep it swims, and gets wet to its hair, however high its feet are.
const SWIMS: f32 = 1.4;
/// Metres a second that wetness climbs.
const SOAKS: f32 = 3.0;
/// Seconds from one puff of air under water to the next.
const BREATHES: f32 = 3.2;
/// Water less deep than this only wets the soles.
const PUDDLE: f32 = 0.02;

/// One print: heel, ball, and how much of it is left.
#[derive(Clone, Copy, Debug)]
struct Print {
    at: [Vec3; 2],
    color: Srgba8,
    left: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Foot {
    /// Below the ankle in the last picture; `None` = there was none.
    was: Option<Vec3>,
    /// Where its last print is.
    print: Option<Vec3>,
    /// Seconds since its last splash.
    since: f32,
    /// It was in the water.
    under: bool,
}

/// The traces of one figure.
#[derive(Clone, Debug, Default)]
pub struct Traces {
    feet: [Foot; 2],
    prints: VecDeque<Print>,
    bursts: Vec<Burst>,
    bubbles: Vec<Bubbles>,
    /// Seconds its head has been under water; 0 = it is not.
    under: f32,
    /// How far up it is wet, from its lowest sole, and how much.
    wet: Wet,
    /// Height of the lowest sole.
    low: f32,
    count: u32,
}

impl Traces {
    /// Follows the figure to its `soles`, `seconds` after the last picture; `time` is the one
    /// given to [`Traces::drops`].
    pub fn follow(
        &mut self,
        soles: [[Vec3; 2]; 2],
        seconds: f32,
        time: f64,
        floor: impl Fn(Vec2) -> Floor,
    ) {
        if seconds <= 0.0 {
            return;
        }
        let over = |v: Vec3| floor(Vec2::new(v.x, v.z));
        // the sea comes back for what was left on the sand
        self.prints.retain_mut(|p| {
            if over(p.at[0]).deep() > 0.004 {
                p.left -= seconds / WASHED;
            }
            p.left > 0.0
        });
        self.bursts.retain(|b| !b.over(time));
        self.low = det::min(soles[0][0].y, soles[1][0].y);
        let (mut deepest, mut thrown) = (0.0_f32, 0.0_f32);
        for (foot, sole) in self.feet.iter_mut().zip(soles) {
            let [heel, ball] = sole;
            let was = foot.was.replace(heel).unwrap_or(heel);
            let speed = (heel - was) * (1.0 / seconds);
            let fast = Vec2::new(speed.x, speed.z).length();
            let here = over(heel);
            foot.since += seconds;
            if speed.length() > 15.0 {
                // it was put there
                (foot.print, foot.under) = (None, false);
                continue;
            }
            let deep = here.deep();
            if deep > SWIMS {
                deepest = 2.0;
            } else if deep > PUDDLE {
                deepest = det::max(deepest, here.water - self.low);
            }
            let under = deep > 0.004 && heel.y < here.water;
            // in shallow water each step hits it, a leg in deeper water ploughs through
            let high = here.water - heel.y < 0.5;
            let hits = under && high && !foot.under && (fast + speed.y.abs()) > 0.5;
            let ploughs = under && high && foot.since > 0.09 && fast > 1.1 && deep > 0.08;
            foot.under = under;
            if hits || ploughs {
                let much = det::min(0.25 * fast + 0.35 * speed.y.abs(), 1.6)
                    * det::min(0.35 + deep / 0.12, 1.0);
                self.count = self.count.wrapping_add(1);
                self.bursts.push(Burst {
                    at: Vec3::new(heel.x, here.water, heel.z) + (ball - heel) * 0.6,
                    wide: 0.11,
                    speed: Vec3::new(0.35 * speed.x, 0.6 + 1.3 * much, 0.35 * speed.z),
                    loose: 0.5 + 0.9 * much,
                    drops: (45.0 + 130.0 * much) as u32,
                    size: 0.01 + 0.01 * much,
                    born: time,
                    seed: self.count,
                });
                foot.since = 0.0;
                thrown = det::max(thrown, 0.22 * much);
            }
            let Some(color) = here.soft.filter(|_| deep < PUDDLE) else {
                continue;
            };
            let far = foot.print.is_none_or(|p| (p - heel).length() > STRIDE);
            let stands = fast < STANDS.1 && heel.y - here.ground < STANDS.0;
            if far && stands && ball.y - over(ball).ground < STANDS.0 {
                foot.print = Some(heel);
                if self.prints.len() == PRINTS {
                    self.prints.pop_front();
                }
                let down = |v: Vec3| Vec3::new(v.x, over(v).ground, v.z);
                self.prints.push_back(Print {
                    at: [down(heel), down(ball)],
                    color,
                    left: 1.0,
                });
            }
        }
        // drying from above, and as a whole
        self.wet.much = det::max(self.wet.much - seconds / DRIES.0, 0.0);
        self.wet.to = det::max(self.wet.to - seconds * DRIES.1, 0.0);
        let to = if deepest > 0.0 {
            deepest + CLIMBS + thrown
        } else {
            0.0
        };
        if to > 0.0 {
            // what dried above the water stays dry
            let kept = if self.wet.much > 0.3 {
                self.wet.to
            } else {
                0.0
            };
            self.wet = Wet {
                to: det::max(kept, det::min(to, kept + seconds * SOAKS)),
                much: 1.0,
                ..Wet::default()
            };
        }
    }

    /// Lets out air under water: call it once a picture after [`Traces::follow`] with where its
    /// `mouth` is.
    pub fn breathe(&mut self, mouth: Vec3, seconds: f32, time: f64, floor: impl Fn(Vec2) -> Floor) {
        self.bubbles.retain(|b| !b.over(time));
        let level = floor(Vec2::new(mouth.x, mouth.z)).water;
        if mouth.y > level - 0.05 {
            self.under = 0.0;
            return;
        }
        let was = self.under;
        self.under += seconds;
        self.count = self.count.wrapping_add(1);
        let some = Bubbles {
            at: mouth,
            wide: 0.02,
            count: 24,
            size: 0.035,
            long: 0.7,
            to: level,
            born: time,
            seed: self.count,
        };
        if was == 0.0 {
            // what it took down with it, in its hair and clothes
            self.bubbles.push(Bubbles {
                wide: 0.35,
                count: 90,
                size: 0.012,
                long: 0.9,
                ..some
            });
        } else if (was / BREATHES).floor() < (self.under / BREATHES).floor() {
            self.bubbles.push(some);
        }
    }

    /// How wet the figure is now.
    pub fn wet(&self) -> Wet {
        Wet {
            to: self.low + self.wet.to,
            // cloth stays dark for long and then dries fast
            much: 1.0 - (1.0 - self.wet.much) * (1.0 - self.wet.much),
            ..Wet::default()
        }
    }

    /// The footprints.
    pub fn prints(&self) -> impl Iterator<Item = Stain> + '_ {
        self.prints.iter().map(|p| {
            let fade = |v: u8| (255.0 + (f32::from(v) - 255.0) * p.left) as u8;
            let color = Srgba8::rgb(fade(p.color.r), fade(p.color.g), fade(p.color.b));
            let [heel, ball] = p.at;
            Stain {
                at: (heel + ball) * 0.5,
                radius: PRINT,
                normal: Vec3::new(0.0, 1.0, 0.0),
                // no more than the sole of who stands in it
                depth: 0.03,
                color,
                soft: 0.5,
                ragged: 0.08,
                along: (ball - heel) * 0.5,
                dent: 0.9 * p.left,
            }
        })
    }

    /// The splashes; their drops are where [`Burst::drops`] says.
    pub fn splashes(&self) -> &[Burst] {
        &self.bursts
    }

    /// The drops in the air at `time`: where, how large and how opaque.
    pub fn drops(&self, time: f64) -> impl Iterator<Item = (Vec3, f32, f32)> + '_ {
        self.bursts.iter().flat_map(move |b| b.drops(time))
    }

    /// The bubbles in the water at `time`: where, how large and how opaque.
    pub fn bubbles(&self, time: f64) -> impl Iterator<Item = (Vec3, f32, f32)> + '_ {
        self.bubbles.iter().flat_map(move |b| b.rising(time))
    }

    /// The spray between them, see [`Burst::spray`].
    pub fn spray(&self, time: f64) -> impl Iterator<Item = (Vec3, f32, f32)> + '_ {
        self.bursts.iter().flat_map(move |b| b.spray(time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Walks along +x for `steps` half strides of 0.7 metres; the feet swing 0.12 high.
    fn walk(t: &mut Traces, from: &mut (f32, u32), steps: u32, floor: impl Fn(Vec2) -> Floor) {
        for _ in 0..steps {
            for k in 0..30 {
                let part = (k as f32 + 1.0) / 30.0;
                let swings = from.1 as usize % 2;
                let foot = |side: usize| {
                    let (x, y) = if side == swings {
                        let lift = 0.48 * part * (1.0 - part);
                        (from.0 - 0.7 + 1.4 * part, lift)
                    } else {
                        (from.0, 0.0)
                    };
                    let heel = Vec3::new(x, y + floor(Vec2::ZERO).ground, 0.2 * side as f32);
                    [heel, heel + Vec3::new(0.15, 0.0, 0.0)]
                };
                let time = f64::from(from.1 * 30 + k) / 60.0;
                t.follow([foot(0), foot(1)], DT, time, &floor);
            }
            from.0 += 0.7;
            from.1 += 1;
        }
    }

    const SAND: Floor = Floor {
        ground: 0.5,
        water: 0.0,
        soft: Some(Srgba8::rgb(150, 140, 130)),
    };

    #[test]
    fn each_step_leaves_a_print_until_water_takes_it() {
        let (mut t, mut from) = (Traces::default(), (0.0, 0));
        walk(&mut t, &mut from, 10, |_| SAND);
        let prints = t.prints().count();
        assert!((10..=12).contains(&prints), "{prints}");
        assert!(t.splashes().is_empty() && t.wet().much == 0.0);
        let under = Floor {
            water: 0.51,
            ..SAND
        };
        walk(
            &mut t,
            &mut from,
            3,
            |at| if at.x < 5.0 { under } else { SAND },
        );
        assert!(t.prints().all(|s| s.at.x >= 4.9));
        walk(&mut t, &mut from, 400, |_| SAND);
        assert_eq!(t.prints().count(), PRINTS);
    }

    #[test]
    fn water_splashes_and_soaks_as_deep_as_it_is_and_dries_again() {
        let (mut t, mut from) = (Traces::default(), (0.0, 0));
        let pool = Floor { water: 0.8, ..SAND };
        walk(&mut t, &mut from, 4, |_| pool);
        assert!(!t.splashes().is_empty() && t.prints().next().is_none());
        assert!(t.drops(from.1 as f64 * 0.5).all(|d| d.0.y >= 0.8));
        let wet = t.wet();
        assert!(wet.much == 1.0 && wet.to > 0.8 && wet.to < 1.3, "{wet:?}");
        walk(&mut t, &mut from, 20, |_| SAND);
        assert!(t.wet().much > 0.8 && t.splashes().is_empty());
        walk(&mut t, &mut from, 160, |_| SAND);
        assert_eq!(t.wet().much, 0.0);
    }
}
