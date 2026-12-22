//! Motions for a guard from a library made for another skeleton: the Universal Animation
//! Library of Quaternius (CC0, <https://quaternius.com/packs/universalanimationlibrary.html>),
//! its `.glb` for Godot beside the guard as `models/motions.glb`.

use knorke_animation::{Aim, Clip, Pair, Skeleton, pace, retarget};
use knorke_assets::{Mesh, Rig};
use knorke_range::view::Model;

use crate::model::{clip_of, joints_of};

/// Which of its motions a guard uses, in the order of [`knorke_range::view::MOTIONS`].
const USED: [&str; 6] = [
    "Idle_Loop",
    "Walk_Loop",
    "Pistol_Idle_Loop",
    "Pistol_Shoot",
    "Death01",
    "Jog_Fwd_Loop",
];

/// Our joint (Unreal's names, without the side), the first library's name for it and the joint
/// it points at. The second library uses our names. Parents first.
const TRUNK: [[&str; 2]; 6] = [
    ["pelvis", "hips"],
    ["spine_01", "spine.001"],
    ["spine_02", "spine.002"],
    ["spine_03", "spine.003"],
    ["neck_01", "neck"],
    ["head", "head"],
];
const LIMBS: [[&str; 3]; 7] = [
    ["clavicle", "shoulder", ""],
    ["upperarm", "upper_arm", "lowerarm"],
    ["lowerarm", "forearm", "hand"],
    ["thigh", "thigh", "calf"],
    ["calf", "shin", "foot"],
    ["foot", "foot", ""],
    ["ball", "toe", ""],
];
const FINGERS: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];

/// A library read from its file, and how its joints match those of a guard.
pub(crate) struct Library<'a> {
    rig: &'a Rig,
    theirs: Skeleton,
    ours: Skeleton,
    pairs: Vec<Pair>,
    /// Ankles and toes.
    feet: Vec<[u16; 2]>,
    scale: f32,
}

impl<'a> Library<'a> {
    /// Matches the skeleton of `rig` with that of `guard`.
    pub(crate) fn new(rig: &'a Rig, guard: &Mesh) -> Result<Self, String> {
        let own = guard.rig.as_ref().ok_or("the guard has no skin")?;
        let find = |rig: &Rig, names: [&str; 2]| {
            let named = |j: &str| names.iter().any(|n| j.eq_ignore_ascii_case(n));
            let i = rig.joints.iter().position(|j| named(&j.name));
            i.map(|i| i as u16)
                .ok_or_else(|| format!("no joint `{}`", names[0]))
        };
        let both = |own_name: &str, name: &str| {
            let deform = format!("DEF-{name}");
            Ok::<_, String>([
                find(rig, [&deform, own_name])?,
                find(own, [own_name, own_name])?,
            ])
        };
        let pair = |[from, to]: [u16; 2], aim| Pair { from, to, aim };
        let mut pairs = Vec::new();
        for [own, name] in TRUNK {
            pairs.push(pair(both(own, name)?, Aim::Same));
        }
        let mut feet = Vec::new();
        for (side, dot) in [("_l", ".L"), ("_r", ".R")] {
            let limb = |own: &str| {
                let i = LIMBS.iter().position(|l| l[0] == own).unwrap_or(0);
                both(&format!("{own}{side}"), &format!("{}{dot}", LIMBS[i][1]))
            };
            let finger = |name: &str, i: u32| {
                let f = if name == "thumb" { "" } else { "f_" };
                both(
                    &format!("{name}_0{i}{side}"),
                    &format!("{f}{name}.0{i}{dot}"),
                )
            };
            let hand = |own: &str| both(&format!("{own}{side}"), &format!("{own}{dot}"));
            for [own, _, tip] in LIMBS {
                let aim = match tip {
                    "" => Aim::Same,
                    "hand" => Aim::Tip(hand(tip)?),
                    tip => Aim::Tip(limb(tip)?),
                };
                pairs.push(pair(limb(own)?, aim));
                if own == "lowerarm" {
                    let palm = Aim::Palm {
                        tip: finger("middle", 1)?,
                        across: [finger("index", 1)?, finger("pinky", 1)?],
                    };
                    pairs.push(pair(hand("hand")?, palm));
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
        let hip = both("thigh_l", "thigh.L")?;
        let scale = ours.rest(hip[1]).translation.y / theirs.rest(hip[0]).translation.y;
        Ok(Self {
            rig,
            theirs,
            ours,
            pairs,
            feet,
            scale,
        })
    }

    /// The motion `name` for the guard; one whose name ends in `_Loop` starts over at its end.
    pub(crate) fn clip(&self, name: &str) -> Option<Clip> {
        let clip = self.rig.clips.iter().find(|c| c.name == name)?;
        let mut clip = clip_of(clip);
        clip.looped = name.ends_with("_Loop");
        let (from, to) = (&self.theirs, &self.ours);
        Some(retarget(
            &clip,
            from,
            to,
            &self.pairs,
            &self.feet,
            self.scale,
        ))
    }

    /// Units a second the guard goes in `clip`.
    pub(crate) fn pace(&self, clip: &Clip) -> f32 {
        let feet: Vec<u16> = self.feet.iter().map(|f| f[1]).collect();
        pace(clip, &self.ours, &feet)
    }

    /// Gives `guard` the motions it uses, where the library has them.
    pub(crate) fn teach(&self, guard: &mut Model) {
        for (slot, name) in guard.clips.iter_mut().zip(USED) {
            if let Some(clip) = self.clip(name) {
                *slot = Some(clip);
            }
        }
        let speed = |i: usize| guard.clips[i].as_ref().map_or(0.0, |c| self.pace(c));
        guard.paces = [speed(1), speed(5)];
    }
}
