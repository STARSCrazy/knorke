//! What is usually wrong with motions a machine made, from a text, a video or key by key: feet
//! that slide, a floor that drifts, limbs that shake, and everything moving at once. [`judge`]
//! puts it in numbers, for one who cannot see it; the others mend it.
//!
//! All of it allocates; do it when loading.

use knorke_math::{Quat, Vec3, Vec3Ext, det};

use crate::retarget::arc;
use crate::{Clip, Key, Skeleton, Track, Xform};

/// Key frames a second these work with and write.
const RATE: f32 = 60.0;
/// A foot this near its height at rest, by the length of the leg, and this slow up and down, in
/// legs a second, stands.
const NEAR: f32 = 0.035;
const CALM: f32 = 0.35;
/// Faster over the floor, in legs a second, a foot slides on purpose.
const GLIDES: f32 = 0.6;
/// Frames a foot stands at least.
const STANDS: usize = 4;
/// Seconds before and after standing in which a foot comes to its place and leaves it.
const EASE: f32 = 0.1;
/// Half the time in which a foot touches the floor at least once; a longer flight counts as a
/// drift of the floor.
const FLIGHT: f32 = 0.5;

/// The joints that carry a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Legs {
    /// The hips, parent of the legs.
    pub hips: u16,
    /// Per leg the hip, the knee, the ankle and the ball of the foot, each the child of the one before.
    pub sides: [[u16; 4]; 2],
}

/// A motion in numbers, in units and seconds of the skeleton.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    /// How fast it goes, on the spot or not.
    pub pace: f32,
    /// Steps a minute; 0 for none.
    pub steps: f32,
    /// Part of the time at least one foot stands.
    pub stands: f32,
    /// The farthest a foot slides while it stands.
    pub slips: f32,
    /// The highest the lower foot gets, and the deepest a foot gets below the floor.
    pub floats: f32,
    /// See [`Report::floats`].
    pub sinks: f32,
    /// Degrees a joint is off the middle of its neighbours in time, at the mean over all of them:
    /// shaking, and nothing else is that fast.
    pub shakes: f32,
    /// Degrees and units from the last frame to the first, beyond a usual step; only of a loop.
    pub seam: [f32; 2],
    /// How far the hips go sideways and up in all.
    pub sways: [f32; 2],
    /// Part of the joints with a track that turn by more than a degree. Few make a robot.
    pub alive: f32,
}

/// The whole motion as poses at even times.
struct Film {
    /// Per frame every joint, relative to its parent.
    local: Vec<Vec<Xform>>,
    looped: bool,
    step: f32,
}

fn degrees(a: Quat, b: Quat) -> f32 {
    let d = a.conjugate() * b;
    let sin = Vec3::new(d.x, d.y, d.z).length();
    2.0 * det::atan2(sin, d.w.abs()).to_degrees()
}

fn level(v: Vec3) -> Vec3 {
    Vec3::new(v.x, 0.0, v.z)
}

impl Film {
    fn new(clip: &Clip, skeleton: &Skeleton) -> Self {
        let count = det::max((clip.duration * RATE).round(), 1.0) as usize;
        let step = clip.duration / count as f32;
        // the last frame of a loop is its first
        let frames = if clip.looped { count } else { count + 1 };
        let local = (0..frames)
            .map(|k| {
                let mut pose = Vec::new();
                skeleton.rest_pose(&mut pose);
                clip.sample(step * k as f32, &mut pose);
                pose
            })
            .collect();
        Self {
            local,
            looped: clip.looped,
            step,
        }
    }

    /// The frame `by` after `k`: round a loop, else at most the first or last.
    fn near(&self, k: usize, by: isize) -> usize {
        let (n, k) = (self.local.len() as isize, k as isize + by);
        (if self.looped {
            k.rem_euclid(n)
        } else {
            k.clamp(0, n - 1)
        }) as usize
    }

    fn clip(&self, like: &Clip, joints: &[u16]) -> Clip {
        let mut tracks = like.tracks.clone();
        for &joint in joints {
            if tracks.iter().all(|t| t.joint != joint) {
                tracks.push(Track {
                    joint,
                    keys: Vec::new(),
                });
            }
        }
        let count = self.local.len() + usize::from(self.looped);
        for t in &mut tracks {
            let key = |k: usize| Key {
                time: self.step * k as f32,
                xform: self.local[k % self.local.len()][usize::from(t.joint)],
            };
            t.keys = (0..count).map(key).collect();
        }
        Clip { tracks, ..*like }
    }

    /// Per frame where every joint is.
    fn placed(&self, skeleton: &Skeleton) -> Vec<Vec<Xform>> {
        let mut all = self.local.clone();
        for pose in &mut all {
            skeleton.to_model(pose);
        }
        all
    }
}

/// What the balls of the feet do.
struct Feet {
    /// Per foot and frame where it is, its height that at rest.
    at: [Vec<Vec3>; 2],
    /// Per foot the first frame and the number of frames it stands, the first below the count.
    spans: [Vec<(usize, usize)>; 2],
    /// How far the floor moves in a frame: a loop on the spot has it move back.
    floor: Vec3,
    /// How often one comes down.
    steps: usize,
}

impl Feet {
    fn new(film: &Film, skeleton: &Skeleton, legs: &Legs) -> Self {
        let n = film.local.len();
        let placed = film.placed(skeleton);
        let long = {
            let [hip, .., ball] = legs.sides[0].map(|j| skeleton.rest(j).translation);
            hip.y - ball.y
        };
        let at = legs.sides.map(|[.., ball]| {
            let up = Vec3::new(0.0, skeleton.rest(ball).translation.y, 0.0);
            let place = |pose: &Vec<Xform>| pose[usize::from(ball)].translation - up;
            placed.iter().map(place).collect::<Vec<Vec3>>()
        });
        // `floor` moves the feet along with it in a frame, where that is known
        let spans = |floor: Option<Vec3>| {
            [0, 1].map(|i| {
                let foot = &at[i];
                let stands: Vec<bool> = (0..n)
                    .map(|k| {
                        let (a, b) = (film.near(k, -1), film.near(k, 1));
                        let climbs = (foot[b].y - foot[a].y) / (2.0 * film.step);
                        let glides = floor.map_or(0.0, |floor| {
                            let steps = if film.looped { 2 } else { b - a } as f32;
                            let way = level(foot[b] - foot[a]) * (1.0 / steps);
                            (way - floor).length() / film.step
                        });
                        foot[k].y < NEAR * long
                            && climbs.abs() < CALM * long
                            && glides < GLIDES * long
                    })
                    .collect();
                let mut spans = Vec::new();
                if stands.iter().all(|&s| s) {
                    spans.push((0, n));
                    return spans;
                }
                for k in 0..n {
                    let starts = stands[k] && (k == 0 && !film.looped || !stands[film.near(k, -1)]);
                    if starts {
                        let most = if film.looped { n } else { n - k };
                        let long = (0..most).take_while(|j| stands[(k + j) % n]).count();
                        if long >= STANDS {
                            spans.push((k, long));
                        }
                    }
                }
                spans
            })
        };
        let mut feet = Self {
            spans: spans(None),
            at: at.clone(),
            floor: Vec3::default(),
            steps: 0,
        };
        if film.looped {
            // the middle one of all steps, so that a foot that still lands does not count
            let mut steps: Vec<Vec3> = (0..2)
                .flat_map(|i| feet.spans[i].iter().map(move |s| (i, *s)))
                .flat_map(|(i, (from, long))| {
                    let foot = &feet.at[i];
                    (from..from + long - 1).map(move |k| level(foot[(k + 1) % n] - foot[k % n]))
                })
                .collect();
            if !steps.is_empty() {
                let mid = steps.len() / 2;
                steps.sort_unstable_by(|a, b| a.x.total_cmp(&b.x));
                feet.floor.x = steps[mid].x;
                steps.sort_unstable_by(|a, b| a.z.total_cmp(&b.z));
                feet.floor.z = steps[mid].z;
            }
        }
        // one that never leaves the floor does not step
        let low = feet.spans.iter().flatten();
        feet.steps = low.filter(|&&(_, long)| long < n).count();
        feet.spans = spans(Some(feet.floor));
        feet
    }

    /// Where foot `i` stands during `span`, as at its first frame.
    fn place(&self, i: usize, (from, long): (usize, usize)) -> Vec3 {
        let n = self.at[i].len();
        let sum = (0..long).fold(Vec3::default(), |sum, k| {
            sum + self.at[i][(from + k) % n] - self.floor * k as f32
        });
        sum * (1.0 / long as f32)
    }
}

/// Puts `clip` in numbers.
///
/// # Panics
/// If `legs` names a joint the skeleton does not have; so do the others here.
pub fn judge(clip: &Clip, skeleton: &Skeleton, legs: &Legs) -> Report {
    let film = Film::new(clip, skeleton);
    let feet = Feet::new(&film, skeleton, legs);
    let n = film.local.len();
    let seconds = det::max(clip.duration, 1e-6);
    let mut slips = 0.0;
    let mut stands = vec![false; n];
    for i in 0..2 {
        for &(from, long) in &feet.spans[i] {
            let place = feet.place(i, (from, long));
            for k in 0..long {
                let at = feet.at[i][(from + k) % n] - feet.floor * k as f32;
                slips = det::max(slips, level(at - place).length());
                stands[(from + k) % n] = true;
            }
        }
    }
    let lowest = |k: usize| det::min(feet.at[0][k].y, feet.at[1][k].y);
    let floats = (0..n).map(lowest).fold(0.0, det::max);
    let sinks = -(0..n).map(lowest).fold(0.0, det::min);

    let turn = |k: usize, j: u16| film.local[k][usize::from(j)].rotation;
    let (mut shakes, mut alive) = (0.0, 0);
    for t in &clip.tracks {
        for k in 1..n.saturating_sub(1) {
            let ends = [k - 1, k + 1].map(|k| film.local[k][usize::from(t.joint)]);
            shakes += degrees(ends[0].mix(ends[1], 0.5).rotation, turn(k, t.joint));
        }
        let first = turn(0, t.joint);
        alive += usize::from((0..n).any(|k| degrees(first, turn(k, t.joint)) > 1.0));
    }
    let tracks = det::max(clip.tracks.len() as f32, 1.0);
    let hips: Vec<Vec3> = film
        .placed(skeleton)
        .iter()
        .map(|pose| pose[usize::from(legs.hips)].translation)
        .collect();
    let mut seam = [0.0; 2];
    if clip.looped {
        for t in &clip.tracks {
            let (Some(a), Some(b)) = (t.keys.first(), t.keys.last()) else {
                continue;
            };
            let gap = (b.xform.translation - a.xform.translation).length();
            seam = [
                det::max(seam[0], degrees(a.xform.rotation, b.xform.rotation)),
                det::max(seam[1], gap),
            ];
        }
    }
    let range = |of: fn(&Vec3) -> f32| {
        let (low, high) = hips.iter().map(of).fold((f32::MAX, f32::MIN), |(a, b), v| {
            (det::min(a, v), det::max(b, v))
        });
        high - low
    };
    let whole = level(hips[n - 1] - hips[0]).length() / seconds;
    Report {
        pace: if clip.looped {
            feet.floor.length() / film.step
        } else {
            whole
        },
        steps: feet.steps as f32 * 60.0 / seconds,
        stands: stands.iter().filter(|&&s| s).count() as f32 / n as f32,
        slips,
        floats,
        sinks,
        shakes: shakes / (tracks * det::max(n as f32 - 2.0, 1.0)),
        seam,
        sways: [range(|v| v.x), range(|v| v.y)],
        alive: alive as f32 / tracks,
    }
}

/// Takes the shaking out of `clip`: every joint goes to the mean of what it does up to `seconds`
/// before and after. 0.03 to 0.05 is enough for shaking; more takes the force out of blows.
pub fn smooth(clip: &Clip, skeleton: &Skeleton, seconds: f32) -> Clip {
    let film = Film::new(clip, skeleton);
    let wide = (seconds / film.step).round() as isize;
    let mut out = film.local.clone();
    for (k, pose) in out.iter_mut().enumerate() {
        for t in &clip.tracks {
            let j = usize::from(t.joint);
            let here = film.local[k][j].rotation;
            let (mut at, mut turn, mut all) = (Vec3::default(), [0.0; 4], 0.0);
            for by in -wide..=wide {
                let weight = 1.0 - by.unsigned_abs() as f32 / (wide + 1) as f32;
                let x = film.local[film.near(k, by)][j];
                let q = x.rotation;
                let side = if q.dot(here) < 0.0 { -weight } else { weight };
                for (sum, v) in turn.iter_mut().zip([q.x, q.y, q.z, q.w]) {
                    *sum += v * side;
                }
                at += x.translation * weight;
                all += weight;
            }
            let [x, y, z, w] = turn;
            pose[j] = Xform::new(at * (1.0 / all), Quat::from_xyzw(x, y, z, w).normalize());
        }
    }
    let film = Film { local: out, ..film };
    film.clip(clip, &[])
}

/// Lets joints come after what moves them: each of `late` does what it does in `clip` so many
/// seconds later. A few hundredths, more from the chest to the head and from the shoulder to the
/// hand, take the stiffness out of a motion made of key poses. Not for hands that hold something.
pub fn follow(clip: &Clip, skeleton: &Skeleton, late: &[(u16, f32)]) -> Clip {
    let film = Film::new(clip, skeleton);
    let mut out = film.clip(clip, &[]);
    let mut pose = Vec::new();
    for t in &mut out.tracks {
        let Some(&(_, by)) = late.iter().find(|l| l.0 == t.joint) else {
            continue;
        };
        for key in &mut t.keys {
            skeleton.rest_pose(&mut pose);
            clip.sample(key.time - by, &mut pose);
            key.xform = pose[usize::from(t.joint)];
        }
    }
    out
}

/// Puts the body on the floor and its feet where they stand: what the floor drifts goes out of
/// the hips, knees bend where a foot would go below it, and while a foot stands, hip and knee
/// turn so that it stays where it is, on the spot of a loop as well. Jumps of up to a second
/// stay.
pub fn plant(clip: &Clip, skeleton: &Skeleton, legs: &Legs) -> Clip {
    let mut film = Film::new(clip, skeleton);
    let n = film.local.len();
    ground(&mut film, skeleton, legs);
    lift(&mut film, skeleton, legs);

    let feet = Feet::new(&film, skeleton, legs);
    let ease = (EASE / film.step).round() as isize;
    for i in 0..2 {
        // how far the foot has to move, and how much of that a frame takes
        let mut moves = vec![(Vec3::default(), 0.0); n];
        for &(from, long) in &feet.spans[i] {
            let place = feet.place(i, (from, long));
            let last = long as isize - 1;
            for k in -ease..=last + ease {
                let frame = from as isize + k;
                if !film.looped && !(0..n as isize).contains(&frame)
                    || long == n && k != k.clamp(0, last)
                {
                    continue;
                }
                let frame = frame.rem_euclid(n as isize) as usize;
                let off = (k - k.clamp(0, last)).unsigned_abs() as f32 / (ease + 1) as f32;
                let weight = 1.0 - off * off * (3.0 - 2.0 * off);
                if weight > moves[frame].1 {
                    // off the ground it keeps the way it had to move at the edge
                    let edge = k.clamp(0, last);
                    let was = feet.at[i][(from + edge as usize) % n];
                    let to = place + feet.floor * edge as f32;
                    moves[frame] = (level(to - was), weight);
                }
            }
        }
        for (pose, (by, weight)) in film.local.iter_mut().zip(moves) {
            if weight > 0.0 {
                step(pose, skeleton, legs.sides[i], by * weight);
            }
        }
    }
    let mut joints = vec![legs.hips];
    joints.extend(legs.sides.iter().flat_map(|s| &s[..3]));
    film.clip(clip, &joints)
}

/// Takes the drift of the floor out of the hips. What goes up or down for less than a second is
/// a jump or a bend of the knees, so of the lower foot those peaks go out both ways first.
fn ground(film: &mut Film, skeleton: &Skeleton, legs: &Legs) {
    let n = film.local.len();
    let feet = Feet::new(film, skeleton, legs);
    let wide = (FLIGHT / film.step).round() as isize;
    // beyond its ends, that a short stand at the start counts as well
    let far = 4 * wide;
    let mut floor: Vec<f32> = (-far..n as isize + far)
        .map(|k| film.near(0, k))
        .map(|k| det::min(feet.at[0][k].y, feet.at[1][k].y))
        .collect();
    for pick in [det::min, det::max, det::max, det::min] {
        floor = around(&floor, wide as usize, |near| {
            near.iter().copied().reduce(pick).unwrap_or(0.0)
        });
    }
    floor = around(&floor, wide as usize, |near| {
        near.iter().sum::<f32>() / near.len() as f32
    });
    let placed = film.placed(skeleton);
    let hips = usize::from(legs.hips);
    let above = skeleton.joints()[hips].parent;
    let floor = &floor[far as usize..];
    for ((pose, placed), floor) in film.local.iter_mut().zip(&placed).zip(floor) {
        let turn = above.map_or(Quat::IDENTITY, |p| placed[usize::from(p)].rotation);
        pose[hips].translation += turn.inv_rotate(Vec3::new(0.0, -floor, 0.0));
    }
}

/// `of` what is up to `wide` before and after each of `values`.
fn around(values: &[f32], wide: usize, of: impl Fn(&[f32]) -> f32) -> Vec<f32> {
    let most = values.len();
    (0..most)
        .map(|k| of(&values[k.saturating_sub(wide)..(k + wide + 1).clamp(0, most)]))
        .collect()
}

/// Bends the knees where a foot is below the floor.
fn lift(film: &mut Film, skeleton: &Skeleton, legs: &Legs) {
    let feet = Feet::new(film, skeleton, legs);
    for (side, at) in legs.sides.iter().zip(&feet.at) {
        for (pose, foot) in film.local.iter_mut().zip(at) {
            if foot.y < 0.0 {
                step(pose, skeleton, *side, Vec3::new(0.0, -foot.y, 0.0));
            }
        }
    }
}

/// Moves the foot of a leg by `by` with hip and knee. The foot stays turned as it is.
fn step(pose: &mut [Xform], skeleton: &Skeleton, [hip, knee, ankle, _]: [u16; 4], by: Vec3) {
    let mut placed = pose.to_vec();
    skeleton.to_model(&mut placed);
    let leg = [hip, knee, ankle].map(|j| placed[usize::from(j)]);
    let Some([upper, lower]) = bend(&leg, leg[2].translation + by, Vec3::default()) else {
        return;
    };
    let above = skeleton.joints()[usize::from(hip)].parent;
    let above = above.map_or(Quat::IDENTITY, |p| placed[usize::from(p)].rotation);

    pose[usize::from(hip)].rotation = (above.conjugate() * upper).normalize();
    pose[usize::from(knee)].rotation = (upper.conjugate() * lower).normalize();
    pose[usize::from(ankle)].rotation = (lower.conjugate() * leg[2].rotation).normalize();
}

/// Brings the last joint of a leg (hip, knee, ankle) to `to`, turned like that. `joints` are
/// those of `pose` with the figure at `place`; for `ahead` see [`bend`].
pub(crate) fn stem(
    pose: &mut [Xform],
    joints: &[Xform],
    skeleton: &Skeleton,
    place: Xform,
    leg: [u16; 3],
    to: Xform,
    ahead: Vec3,
) {
    let above = skeleton.joints()[usize::from(leg[0])].parent;
    let above = above.map_or(place, |p| joints[usize::from(p)]).rotation;
    let [hip, knee, ankle] = leg.map(usize::from);
    let at = [hip, knee, ankle].map(|j| joints[j]);
    let [thigh, shin] =
        bend(&at, to.translation, ahead).unwrap_or([at[0].rotation, at[1].rotation]);
    pose[hip].rotation = (above.conjugate() * thigh).normalize();
    pose[knee].rotation = (thigh.conjugate() * shin).normalize();
    pose[ankle].rotation = (shin.conjugate() * to.rotation).normalize();
}

/// How thigh and shin turn for the last joint of a leg (hip, knee, ankle) to come to `to`. The
/// knee stays on the side it is on; a straight one goes the way of `bias`, or there is `None`.
pub(crate) fn bend([h, k, a]: &[Xform; 3], to: Vec3, bias: Vec3) -> Option<[Quat; 2]> {
    let (thigh, shin) = (k.translation - h.translation, a.translation - k.translation);
    let (l, m) = (thigh.length(), shin.length());
    let to = to - h.translation;
    let far = to.length().clamp((l - m).abs() + 1e-4, (l + m) * 0.9999);
    let way = to.normalized();
    // the knee stays on the side it is on
    let old = (a.translation - h.translation).normalized();
    let out = arc(old, way).rotate(thigh - old * thigh.dot(old)) + bias;
    let out = out - way * out.dot(way);
    let bent = out.length();
    if bent < 1e-5 {
        return None;
    }
    let along = (l * l + far * far - m * m) / (2.0 * far);
    let aside = det::max(l * l - along * along, 0.0).sqrt();
    let bend = way * along + out * (aside / bent);
    let upper = arc(thigh, bend) * h.rotation;
    let lower = arc(shin, way * far - bend) * k.rotation;
    Some([upper, lower])
}
