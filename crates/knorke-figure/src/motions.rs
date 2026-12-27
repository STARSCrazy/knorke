//! Motions made for another skeleton with the same names of joints (Unreal's), and the set every
//! figure can have ([`standard`]): those of Mesh2Motion (CC0, <https://mesh2motion.org>, many of
//! them by Quaternius), as `tools/pack_motions.py` packs them. A game with motions of its own
//! makes a [`Library`] of those.

use knorke_animation::{Aim, Clip, Pair, Report, Skeleton, judge, pace, plant, retarget, smooth};
use knorke_assets::{AssetId, Mesh, Rig, RigJoint};
use knorke_math::Vec3;
use knorke_types::Diagnostic;

use crate::gait::{Kind, Legs, Shoes};
use crate::model::{Model, clip_of, joints_of};
use crate::wrong;

/// Which of its motions a guard uses, in the order of [`MOTIONS`](crate::model::MOTIONS).
const USED: [&str; 6] = [
    "idle-subtle",
    "walk",
    "pistol-idle",
    "pistol-shoot",
    "death-a",
    "jog",
];

/// The joints and what each points at, without the side. Parents first.
const TRUNK: [&str; 6] = [
    "pelvis", "spine_01", "spine_02", "spine_03", "neck_01", "head",
];
const LIMBS: [[&str; 2]; 7] = [
    ["clavicle", ""],
    ["upperarm", "lowerarm"],
    ["lowerarm", "hand"],
    ["thigh", "calf"],
    ["calf", "foot"],
    ["foot", ""],
    ["ball", ""],
];
const FINGERS: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];

/// The standard motions, for [`Library::new`].
pub fn standard() -> Result<Rig, Diagnostic> {
    let file = include_bytes!("../assets/motions.glb");
    Rig::from_glb(file, &AssetId::parse("motions")?)
}

/// Motions a machine made from words ([`COVER`](crate::steer::COVER) and
/// [`BORED`](crate::steer::BORED)), for a [`Library`] of its own that is
/// [`mended`](Library::mended).
pub fn made() -> Result<Rig, Diagnostic> {
    let file = include_bytes!("../assets/made.glb");
    Rig::from_glb(file, &AssetId::parse("made")?)
}

/// A puppet, the body for a figure that has none.
pub fn mannequin() -> Result<Mesh, Diagnostic> {
    let file = include_bytes!("../assets/puppet.glb");
    Mesh::from_glb(file, &AssetId::parse("puppet")?)
}

/// Units a second from which on a motion that goes round is a walk.
const WALKS: f32 = 0.4;
/// Seconds before and after that take the shaking out of a joint.
const SHAKES: f32 = 0.04;
const LOOP: &str = "_loop";

fn plain(name: &str) -> &str {
    name.strip_suffix(LOOP).unwrap_or(name)
}

/// A library read from its file, and how its joints match those of a guard.
pub struct Library<'a> {
    rig: &'a Rig,
    theirs: Skeleton,
    ours: Skeleton,
    pairs: Vec<Pair>,
    /// Ankles and toes.
    feet: Vec<[u16; 2]>,
    scale: f32,
    legs: Legs,
    shoes: Shoes,
    mends: bool,
}

impl<'a> Library<'a> {
    /// Matches the skeleton of `rig` with that of `guard`.
    pub fn new(rig: &'a Rig, guard: &Mesh) -> Result<Self, Diagnostic> {
        Self::matched(rig, guard).map_err(wrong)
    }

    fn matched(rig: &'a Rig, guard: &Mesh) -> Result<Self, String> {
        let own = guard.rig.as_ref().ok_or("the guard has no skin")?;
        let find = |rig: &Rig, name: &str| {
            let named = |j: &RigJoint| j.name.eq_ignore_ascii_case(name);
            let i = rig.joints.iter().position(named);
            i.map(|i| i as u16)
                .ok_or_else(|| format!("no joint `{name}`"))
        };
        let both = |name: &str| Ok::<_, String>([find(rig, name)?, find(own, name)?]);
        let pair = |[from, to]: [u16; 2], aim| Pair { from, to, aim };
        let mut pairs = Vec::new();
        for name in TRUNK {
            pairs.push(pair(both(name)?, Aim::Same));
        }
        let mut feet = Vec::new();
        for side in ["l", "r"] {
            let limb = |name: &str| both(&format!("{name}_{side}"));
            let finger = |name: &str, i: u32| both(&format!("{name}_0{i}_{side}"));
            for [name, tip] in LIMBS {
                let aim = match tip {
                    "" => Aim::Same,
                    tip => Aim::Tip(limb(tip)?),
                };
                pairs.push(pair(limb(name)?, aim));
                if name == "lowerarm" {
                    let palm = Aim::Palm {
                        tip: finger("middle", 1)?,
                        across: [finger("index", 1)?, finger("pinky", 1)?],
                    };
                    pairs.push(pair(limb("hand")?, palm));
                }
            }
            for name in FINGERS {
                for i in 1..=3 {
                    let aim = if i < 3 {
                        Aim::Tip(finger(name, i + 1)?)
                    } else {
                        Aim::Parent
                    };
                    pairs.push(pair(finger(name, i)?, aim));
                }
            }
            feet.extend([limb("foot")?, limb("ball")?]);
        }
        let theirs = Skeleton::new(joints_of(rig)).map_err(|d| d.message)?;
        let ours = Skeleton::new(joints_of(own)).map_err(|d| d.message)?;
        let hip = both("thigh_l")?;
        let scale = ours.rest(hip[1]).translation.y / theirs.rest(hip[0]).translation.y;
        let ours_of = |name: &str| both(name).map(|b| b[1]);
        let side = |s: &str| {
            let of = |name: &str| ours_of(&format!("{name}_{s}"));
            Ok::<_, String>([of("thigh")?, of("calf")?, of("foot")?, of("ball")?])
        };
        let legs = Legs {
            pelvis: ours_of("pelvis")?,
            spine: [
                ours_of("spine_01")?,
                ours_of("spine_02")?,
                ours_of("spine_03")?,
            ],
            sides: [side("l")?, side("r")?],
        };
        Ok(Self {
            legs,
            shoes: Shoes::default(),
            mends: false,
            rig,
            theirs,
            ours,
            pairs,
            feet,
            scale,
        })
    }

    /// Its motions from now on for a guard in `shoes`.
    pub fn in_shoes(self, shoes: Shoes) -> Self {
        Self { shoes, ..self }
    }

    /// Its motions from now on without shaking, on the floor and with feet that stay where they
    /// step: for motions a machine made ([`knorke_animation::plant`]).
    pub fn mended(self) -> Self {
        Self {
            mends: true,
            ..self
        }
    }

    /// The motion `name` for the guard; one whose name in the file ends in `_loop` starts over
    /// at its end.
    pub fn clip(&self, name: &str) -> Option<Clip> {
        let clip = (self.rig.clips.iter()).find(|c| plain(&c.name) == name)?;
        let clip = Clip {
            looped: clip.name.ends_with(LOOP),
            ..clip_of(clip)
        };
        let (from, to) = (&self.theirs, &self.ours);
        let clip = retarget(&clip, from, to, &self.pairs, &self.feet, self.scale);
        let clip = if self.mends {
            plant(&smooth(&clip, to, SHAKES), to, &self.legs())
        } else {
            clip
        };
        let kind = if name == USED[0] {
            Kind::Stand
        } else if clip.looped && self.pace(&clip) > WALKS {
            Kind::Walk
        } else {
            Kind::Other
        };
        Some(self.shoes.wear(clip, to, &self.legs, kind))
    }

    /// The names of its motions.
    pub fn names(&self) -> impl Iterator<Item = &'a str> + use<'a> {
        self.rig.clips.iter().map(|c| plain(&c.name))
    }

    /// Units a second the guard goes in `clip`.
    pub fn pace(&self, clip: &Clip) -> f32 {
        let feet: Vec<u16> = self.feet.iter().map(|f| f[1]).collect();
        pace(clip, &self.ours, &feet)
    }

    fn legs(&self) -> knorke_animation::Legs {
        knorke_animation::Legs {
            hips: self.legs.pelvis,
            sides: self.legs.sides,
        }
    }

    /// `clip`, one of its motions, in numbers.
    pub fn judge(&self, clip: &Clip) -> Report {
        judge(clip, &self.ours, &self.legs())
    }

    /// A figure of lines at `count` even times of `clip`. A line is where it ends, and how far to
    /// the left its joint is at rest, which tells the left limbs from the right ones.
    pub fn lines(&self, clip: &Clip, count: u32) -> Vec<Vec<([Vec3; 2], f32)>> {
        let ours: Vec<u16> = self.pairs.iter().map(|p| p.to).collect();
        (0..count)
            .map(|k| {
                let mut pose = Vec::new();
                self.ours.rest_pose(&mut pose);
                clip.sample(clip.duration * k as f32 / count as f32, &mut pose);
                self.ours.palette(&mut pose);
                let at = |j: u16| pose[usize::from(j)].apply(self.ours.rest(j).translation);
                let above = |j: u16| {
                    let mut above = self.ours.joints()[usize::from(j)].parent;
                    while let Some(p) = above.filter(|p| !ours.contains(p)) {
                        above = self.ours.joints()[usize::from(p)].parent;
                    }
                    above
                };
                (ours.iter().filter_map(|&j| {
                    Some(([at(above(j)?), at(j)], self.ours.rest(j).translation.x))
                }))
                .collect()
            })
            .collect()
    }

    /// Gives `guard` the motions it uses, where the library has them.
    pub fn teach(&self, guard: &mut Model) {
        for (slot, name) in guard.clips.iter_mut().zip(USED) {
            if let Some(clip) = self.clip(name) {
                *slot = Some(clip);
            }
        }
        let speed = |i: usize| guard.clips[i].as_ref().map_or(0.0, |c| self.pace(c));
        guard.paces = [speed(1), speed(5)];
    }
}
