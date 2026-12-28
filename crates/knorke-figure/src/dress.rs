//! Clothes and long hair for a figure that has none, measured on its body: a trial of cloth
//! and swinging joints until a model brings its own. Needs the joint names of the Unreal
//! mannequin (`pelvis`, `spine_03`, `thigh_l`, …) and the body as the largest part.

use std::collections::BTreeMap;

use knorke_animation::{Binding, Capsule, Chain, Fabric, Joint, Xform};
use knorke_assets::Mesh;
use knorke_math::{Quat, Srgba8, Vec3, Vec3Ext, det};
use knorke_scene3d::textures::Surface as Finished;
use knorke_scene3d::{Clung, Hairs, Texture, Vertex};
use knorke_types::Diagnostic;

use crate::gait::Shoes;
use crate::model::{Loose, Model, ModelPart};
use crate::wrong;

const TAU: f32 = core::f32::consts::TAU;
/// How hair swings.
const STRAND: Chain = Chain {
    joints: Vec::new(),
    link: None,
    stiffness: 2.5,
    damping: 5.0,
    air: 0.5,
};
const DOWN: Vec3 = Vec3::new(0.0, -1.0, 0.0);

/// What to put on, with long hair in any case.
#[derive(Clone, Copy, PartialEq)]
pub enum Outfit {
    /// A loose shirt and a wide skirt.
    Skirt,
    /// Tight all over, and a cloak.
    Cloak,
}

impl Outfit {
    /// By its name on the command line.
    pub fn named(name: &str) -> Option<Self> {
        match name {
            "rock" => Some(Self::Skirt),
            "umhang" => Some(Self::Cloak),
            _ => None,
        }
    }
}

/// One point of the body.
struct Spot {
    at: Vec3,
    normal: Vec3,
    binding: Binding,
}

impl Spot {
    fn joint(&self) -> u16 {
        self.binding.most()
    }
}

struct Tailor<'a> {
    names: Vec<&'a str>,
    /// Where each joint is.
    joints: Vec<Vec3>,
    /// How it is turned.
    turns: Vec<Quat>,
    spots: Vec<Spot>,
    /// Three spots per triangle.
    corners: Vec<u32>,
}

impl<'a> Tailor<'a> {
    /// Takes the measures of `model`, which was read from `mesh`.
    fn new(model: &Model, mesh: &'a Mesh) -> Result<Self, String> {
        let rig = mesh.rig.as_ref().ok_or("the file has no skin")?;
        let mut joints: Vec<Xform> = Vec::new();
        for j in &model.joints {
            let parent = j.parent.map_or(Xform::IDENTITY, |p| joints[usize::from(p)]);
            joints.push(parent.then(j.rest));
        }
        let body = model.parts.iter().max_by_key(|p| p.vertices.len());
        let body = body.ok_or("the file has no body")?;
        if body.normals.is_empty() {
            return Err("the body has no normals".into());
        }
        let mut t = Tailor {
            names: rig.joints.iter().map(|j| j.name.as_str()).collect(),
            joints: joints.iter().map(|x| x.translation).collect(),
            turns: joints.iter().map(|x| x.rotation).collect(),
            spots: Vec::new(),
            corners: Vec::new(),
        };
        let mut places = BTreeMap::new();
        for ((v, &normal), &binding) in body.vertices.iter().zip(&body.normals).zip(&body.bindings)
        {
            let key = [v.x, v.y, v.z].map(|c| (c * 1e5) as i32);
            let i = *places.entry(key).or_insert_with(|| {
                t.spots.push(Spot {
                    at: Vec3::new(v.x, v.y, v.z),
                    normal,
                    binding,
                });
                t.spots.len() as u32 - 1
            });
            t.corners.push(i);
        }
        Ok(t)
    }

    fn joint(&self, name: &str) -> Result<u16, String> {
        let i = self.names.iter().position(|n| *n == name);
        i.map(|i| i as u16)
            .ok_or_else(|| format!("no joint `{name}`"))
    }

    fn at(&self, name: &str) -> Result<Vec3, String> {
        Ok(self.joints[usize::from(self.joint(name)?)])
    }

    /// The body without the arms as seen from above at height `y`: how far it reaches from the
    /// axis at `z` in direction `angle` (0 looks along +z), hollows spanned as cloth does.
    fn reach(&self, y: f32, z: f32, angle: f32) -> f32 {
        const AROUND: usize = 48;
        let dir = |a: f32| {
            let (s, c) = det::sin_cos(a);
            Vec3::new(s, 0.0, c)
        };
        let near: Vec<Vec3> = self
            .spots
            .iter()
            .filter(|s| (s.at.y - y).abs() < 0.02 && !self.is_arm(s.joint()))
            .map(|s| s.at - Vec3::new(0.0, y, z))
            .collect();
        (0..AROUND)
            .filter_map(|k| {
                let e = dir(k as f32 * TAU / AROUND as f32);
                let share = e.dot(dir(angle));
                let far = near.iter().map(|p| p.dot(e)).fold(0.0, det::max);
                (share > 0.1).then_some(far / share)
            })
            .fold(f32::MAX, det::min)
    }

    /// What the point `at` of a skirt goes with, `down` from belt (0) to hem (1), and how far
    /// it may leave that place. The front goes with the thighs, the lower the more, in the
    /// middle with both: so it lies on them in a squat and a stride does not pierce it. The
    /// back stays with the hips and falls, down to the floor.
    fn skirt(&self, down: f32, at: Vec3) -> Result<(Binding, f32), String> {
        let smooth = |v: f32| {
            let v = v.clamp(0.0, 1.0);
            v * v * (3.0 - 2.0 * v)
        };
        let front = smooth((at.z - self.at("pelvis")?.z) / 0.16 + 1.0);
        // between the legs it only spans from one to the other
        let on_leg = smooth(at.x.abs() / 0.15);
        let mut legs = (0.2 + front * (0.3 + 0.42 * on_leg)) * smooth(down * 1.5);
        let thighs = [self.joint("thigh_l")?, self.joint("thigh_r")?];
        // over the hips it goes with the skin right below
        let below = smooth(down * 1.5);
        if below < 1.0 {
            let far = |s: &&Spot| (s.at - at).length_squared();
            let body = self.spots.iter().filter(|s| !self.is_arm(s.joint()));
            let skin = body.min_by(|a, b| far(a).total_cmp(&far(b)));
            let skin = skin.ok_or("the body has no points")?.binding;
            let on_thigh = (0..4).filter(|&i| thighs.contains(&skin.joints[i]));
            let own: f32 = on_thigh.map(|i| skin.weights[i]).sum();
            legs = own + (legs - own) * below;
        }
        let left = smooth(at.x / 0.5 + 0.5);
        let free = det::max(down - 0.05, 0.0) * (0.7 - 0.45 * front);
        let binding = Binding {
            joints: [self.joint("pelvis")?, thighs[0], thighs[1], 0],
            weights: [1.0 - legs, legs * left, legs * (1.0 - left), 0.0],
        };
        Ok((binding, free))
    }

    /// How a skirt of `vertices` from `low` to `high` hangs: cut wide, sagging between the
    /// legs, and with the arms on it.
    fn fall(
        &self,
        skirt: &mut Loose,
        vertices: &[Vertex],
        low: f32,
        high: f32,
    ) -> Result<(), String> {
        let (pelvis, thigh) = (self.at("pelvis")?, self.at("thigh_l")?.x);
        skirt.cut = wide(vertices, pelvis, low, high);
        let sag = |v: &Vertex| {
            let between = (1.0 - v.x.abs() / (1.5 * thigh)).clamp(0.0, 1.0);
            let down = (high - v.y) / (high - low);
            if v.z > pelvis.z {
                0.4 * between * down
            } else {
                0.0
            }
        };
        skirt.sag = vertices.iter().map(sag).collect();
        let joints = 0..self.names.len() as u16;
        skirt.outer = joints.filter(|&j| self.is_arm(j)).collect();
        Ok(())
    }

    fn is_arm(&self, joint: u16) -> bool {
        let n = self.names[usize::from(joint)];
        let hand = ["hand", "index", "middle", "ring", "pinky", "thumb"];
        n.starts_with("upperarm")
            || n.starts_with("lowerarm")
            || hand.iter().any(|h| n.starts_with(h))
    }

    /// The body's own triangles where `pick` says so, `off` away from the skin.
    fn shell(
        &self,
        off: f32,
        pick: impl Fn(&Spot) -> bool,
        freedom: impl Fn(&Spot) -> f32,
        fabric: Option<Fabric>,
        texture: Texture,
    ) -> ModelPart {
        let mut part = part(texture);
        let mut free = Vec::new();
        for t in self.corners.as_chunks::<3>().0 {
            let t = t.map(|i| &self.spots[i as usize]);
            if !t.iter().all(|s| pick(s)) {
                continue;
            }
            for s in t {
                let Vec3 { x, y, z } = s.at + s.normal * off;
                let (u, v) = (x * 4.0, -y * 4.0);
                part.vertices.push(Vertex { x, y, z, u, v });
                part.normals.push(s.normal);
                part.bindings.push(s.binding);
                free.push(freedom(s));
            }
        }
        part.loose = fabric.map(|f| Loose {
            // cut a little too large, so it lies in folds
            cut: (part.vertices.iter())
                .map(|v| Vec3::new(v.x, v.y, v.z) * 1.06)
                .collect(),
            ..loose(free, f)
        });
        part
    }

    /// A capsule measured along the axes of the figure, along those of its joint.
    fn turned(&self, c: Capsule) -> Capsule {
        let turn = self.turns[usize::from(c.joint)];
        Capsule {
            a: turn.inv_rotate(c.a),
            b: turn.inv_rotate(c.b),
            ..c
        }
    }

    /// The limbs and the trunk as capsules.
    fn capsules(&self) -> Result<Vec<Capsule>, String> {
        let mut out = Vec::new();
        for side in ["l", "r"] {
            for (from, to) in [
                ("thigh", "calf"),
                ("calf", "foot"),
                ("upperarm", "lowerarm"),
                ("lowerarm", "hand"),
            ] {
                let joint = self.joint(&format!("{from}_{side}"))?;
                let a = self.joints[usize::from(joint)];
                let b = self.at(&format!("{to}_{side}"))? - a;
                // the flesh is not centred on the bone: a slice near each end shows where it is
                let slice = |low: f32, high: f32| {
                    let here = |s: &&Spot| {
                        let t = (s.at - a).dot(b) / b.length_squared();
                        s.joint() == joint && (low..high).contains(&t)
                    };
                    let around: Vec<Vec3> = self.spots.iter().filter(here).map(|s| s.at).collect();
                    let min = around.iter().copied().reduce(Vec3::min).unwrap_or(a);
                    let max = around.iter().copied().reduce(Vec3::max).unwrap_or(a);
                    let (middle, size) = ((min + max) * 0.5, max - min);
                    (middle, (size.x + size.z) * 0.25)
                };
                let ((top, wide), (low, thin)) = (slice(0.25, 0.32), slice(0.75, 0.82));
                // from the slices on to the joints
                let along = low - top;
                let end = |t: f32| top + along * ((t - 0.285) * 2.0) - a;
                out.push(Capsule {
                    joint,
                    // a raised thigh must not press on the belt
                    a: end(if from == "thigh" { 0.2 } else { 0.0 }),
                    b: end(1.0),
                    radius: det::max(wide, thin),
                });
            }
        }
        // the trunk is wider than deep: one on each side
        for (name, low, high) in [
            ("pelvis", -0.08, 0.06),
            ("spine_02", -0.06, 0.1),
            ("spine_03", 0.05, 0.2),
        ] {
            let joint = self.joint(name)?;
            let at = self.joints[usize::from(joint)];
            let y = at.y + (low + high) * 0.5;
            let (front, back) = (self.reach(y, 0.0, 0.0), self.reach(y, 0.0, TAU / 2.0));
            let radius = (front + back) * 0.5;
            let x = det::max(self.reach(y, 0.0, TAU / 4.0) - radius, 0.0);
            for x in [-x, x] {
                let end = |up| Vec3::new(x, at.y + up, (front - back) * 0.5) - at;
                out.push(Capsule {
                    joint,
                    a: end(low),
                    b: end(high),
                    radius,
                });
            }
        }
        let (head, neck) = (self.at("head")?, self.at("neck_01")?);
        let ball = Vec3::new(0.0, 0.06, 0.0);
        out.push(Capsule {
            joint: self.joint("head")?,
            a: ball,
            b: ball,
            radius: self.reach(head.y + ball.y, head.z, TAU / 4.0),
        });
        out.push(Capsule {
            joint: self.joint("neck_01")?,
            a: Vec3::default(),
            b: head - neck,
            radius: self.reach((head.y + neck.y) * 0.5, neck.z, TAU / 4.0),
        });
        Ok(out.into_iter().map(|c| self.turned(c)).collect())
    }
}

fn loose(freedom: Vec<f32>, fabric: Fabric) -> Loose {
    Loose {
        freedom,
        fabric,
        cut: Vec::new(),
        sag: Vec::new(),
        outer: Vec::new(),
    }
}

fn part(texture: Texture) -> ModelPart {
    ModelPart {
        vertices: Vec::new(),
        normals: Vec::new(),
        bindings: Vec::new(),
        texture,
        strands: Vec::new(),
        hairs: None,
        wet: (Vec::new(), 0.0),
        long: false,
        relief: None,
        maps: knorke_assets::Maps::default(),
        surface: None,
        loose: None,
        forms: Vec::new(),
    }
}

/// Woven: one colour with a fine grain, a stripe every so many texels.
fn weave(color: [u8; 3], stripe: [u8; 3], every: usize) -> Texture {
    let texel = |i: usize| {
        let (x, y) = (i % 64, i / 64);
        let c = if x % every < 2 { stripe } else { color };
        let grain = 232 + 23 * ((x + y) % 2) as u32;
        let [r, g, b] = c.map(|v| (u32::from(v) * grain / 255) as u8);
        [r, g, b, 255]
    };
    let rgba: Vec<u8> = (0..64 * 64).flat_map(texel).collect();
    Texture::from_rgba(64, 64, &rgba).expect("64 by 64")
}

/// Cells of a grid of points in rows of `across`, clockwise seen from where `outside` points.
fn cells(at: &[Vec3], across: usize, closed: bool, outside: impl Fn(Vec3) -> Vec3) -> Vec<usize> {
    let mut out = Vec::new();
    for row in 0..at.len() / across - 1 {
        for i in 0..across - usize::from(!closed) {
            let (j, below) = ((i + 1) % across, across);
            let [a, b, c, d] = [i, j, j + below, i + below].map(|k| k + row * across);
            for [a, b, c] in [[a, b, c], [a, c, d]] {
                let n = (at[c] - at[a]).cross(at[b] - at[a]);
                let turned = n.dot(outside(at[a])) < 0.0;
                out.extend(if turned { [a, c, b] } else { [a, b, c] });
            }
        }
    }
    out
}

/// Grips, so that it stays on the thighs in a squat instead of sliding down to the belly.
fn skirt_fabric() -> Fabric {
    Fabric {
        friction: 1.0,
        carried: 0.5,
        apart: 0.02,
        ..Fabric::default()
    }
}

/// How far a point of a cloak `down` from the shoulders may get from where the back would carry
/// it: enough to hang straight when it bends over, not enough to fold over the head.
fn cloak_leash(down: f32) -> f32 {
    det::max(1.1 * down, 0.01)
}

fn cloak_fabric() -> Fabric {
    Fabric {
        soft: 0.6,
        damping: 2.0,
        air: 0.8,
        carried: 0.7,
        apart: 0.022,
        thickness: 0.02,
        ..Fabric::default()
    }
}

fn skirt(t: &Tailor) -> Result<ModelPart, String> {
    const AROUND: usize = 72;
    const ROWS: usize = 22;
    let pelvis = t.at("pelvis")?;
    let (top, z) = (pelvis.y + 0.045, pelvis.z);
    let mut at = Vec::new();
    for row in 0..=ROWS {
        let down = row as f32 / ROWS as f32;
        let y = top - 0.44 * down;
        for k in 0..AROUND {
            let a = k as f32 * TAU / AROUND as f32;
            // over the hips, then wider, with twelve pleats
            let hips = (0..=row.min(9))
                .map(|r| t.reach(top - 0.44 * r as f32 / ROWS as f32, z, a))
                .fold(0.0, det::max);
            let r = hips + 0.012 + 0.09 * down + 0.02 * down * det::sin(12.0 * a);
            let (s, c) = det::sin_cos(a);
            at.push(Vec3::new(s * r, y, z + c * r));
        }
    }
    let mut part = part(weave([150, 34, 48], [226, 190, 120], 32));
    let mut free = Vec::new();
    for i in cells(&at, AROUND, true, |p| Vec3::new(p.x, 0.0, p.z - z)) {
        let Vec3 { x, y, z } = at[i];
        let (u, v) = ((i % AROUND) as f32 / 6.0, (i / AROUND) as f32 / 6.0);
        part.vertices.push(Vertex { x, y, z, u, v });
        let down = (i / AROUND) as f32 / ROWS as f32;
        let (binding, far) = t.skirt(down, at[i])?;
        part.bindings.push(binding);
        free.push(if i / AROUND < 2 { 0.0 } else { far });
    }
    let mut loose = loose(free, skirt_fabric());
    t.fall(&mut loose, &part.vertices, top - 0.44, top)?;
    part.loose = Some(loose);
    Ok(part)
}

fn cloak(t: &Tailor) -> Result<ModelPart, String> {
    const ACROSS: usize = 33;
    const ROWS: usize = 42;
    let (chest, arm) = (t.at("spine_03")?, t.at("upperarm_l")?);
    let top = arm.y + 0.015;
    let mut at = Vec::new();
    for row in 0..=ROWS {
        let down = row as f32 / ROWS as f32;
        for k in 0..ACROSS {
            let side = k as f32 / (ACROSS - 1) as f32 * 2.0 - 1.0;
            // from shoulder to shoulder around the back, falling in pleats
            let x = side * (arm.x + 0.03 + 0.12 * down);
            let y = top - 1.05 * down + 0.04 * (1.0 - side * side) * (1.0 - down);
            let back = (0..=row.min(14))
                .map(|r| t.reach(top - 0.025 * r as f32 - 0.03, chest.z, TAU / 2.0))
                .fold(0.0, det::max);
            let bend = 0.07 * side * side * (1.0 - down);
            let pleat = 0.03 * det::min(down * 3.0, 1.0) * det::cos(side * 5.0 * TAU / 2.0);
            at.push(Vec3::new(x, y, chest.z - back - 0.035 + bend - pleat));
        }
    }
    let mut part = part(weave([38, 62, 104], [206, 170, 90], 64));
    let mut free = Vec::new();
    let joint = t.joint("spine_03")?;
    for i in cells(&at, ACROSS, false, |_| Vec3::new(0.0, 0.0, -1.0)) {
        let Vec3 { x, y, z } = at[i];
        let (u, v) = ((i % ACROSS) as f32 / 16.0, (i / ACROSS) as f32 / 16.0);
        part.vertices.push(Vertex { x, y, z, u, v });
        part.bindings.push(Binding::rigid(joint));
        free.push(if i < ACROSS {
            0.0
        } else {
            cloak_leash(top - at[i].y)
        });
    }
    let mut loose = loose(free, cloak_fabric());
    loose.sag = part.vertices.iter().map(|v| 0.9 * (top - v.y)).collect();
    part.loose = Some(loose);
    Ok(part)
}

/// Strands around the back of the head, each on a chain of joints of its own.
fn hair(t: &Tailor, model: &mut Model) -> Result<ModelPart, String> {
    const STRANDS: usize = 13;
    const JOINTS: usize = 6;
    const SEGMENT: f32 = 0.07;
    const SIDES: usize = 8;
    let head = t.joint("head")?;
    let middle = t.at("head")?;
    let mut part = part(weave([84, 50, 28], [122, 78, 44], 5));
    for strand in 0..STRANDS {
        let first = model.joints.len() as u16;
        // from one temple around the back to the other
        let a = TAU * (0.22 + 0.56 * strand as f32 / (STRANDS - 1) as f32);
        let (s, c) = det::sin_cos(a);
        let (out, along) = (Vec3::new(s, 0.0, c), Vec3::new(c, 0.0, -s));
        let y = middle.y + 0.1;
        let wide = (0..5)
            .map(|k| t.reach(y - 0.025 * k as f32, middle.z, a))
            .fold(0.0, det::max);
        let root = Vec3::new(0.0, y, middle.z) + out * (wide + 0.008);
        for k in 0..JOINTS {
            let turn = t.turns[usize::from(head)];
            let (parent, rest) = match k {
                0 => (
                    head,
                    Xform::new(turn.inv_rotate(root - middle), turn.conjugate()),
                ),
                _ => (first + k as u16 - 1, Xform::at(DOWN * SEGMENT)),
            };
            model.joints.push(Joint {
                parent: Some(parent),
                rest,
            });
        }
        model.chains.push(Chain {
            joints: (first..first + JOINTS as u16).collect(),
            link: strand.checked_sub(1).map(|s| s as u16),
            ..STRAND
        });
        // a flat tube, pointed at the end and closed over the crown
        const RINGS: usize = 2 * JOINTS + 1;
        let mut at = Vec::new();
        for ring in 0..=RINGS {
            let k = ring as f32 - 1.0;
            let down = k / 2.0 * SEGMENT;
            let thin = match ring {
                0 => 0.15,
                r if r + 3 > RINGS => (RINGS - r) as f32 * 0.3 + 0.05,
                _ => 1.0,
            };
            let centre = if ring == 0 {
                Vec3::new(0.0, middle.y + 0.155, middle.z) + out * (wide * 0.35)
            } else {
                root + DOWN * down
            };
            for side in 0..SIDES {
                let (s, c) = det::sin_cos(side as f32 * TAU / SIDES as f32);
                at.push(centre + along * (c * 0.034 * thin) + out * (s * 0.013 * thin));
            }
        }
        let centre = |p: Vec3| p - Vec3::new(root.x, p.y, root.z);
        for i in cells(&at, SIDES, true, centre) {
            let (ring, side) = (i / SIDES, i % SIDES);
            let Vec3 { x, y, z } = at[i];
            let (u, v) = (side as f32 / SIDES as f32, ring as f32 / 8.0);
            part.vertices.push(Vertex { x, y, z, u, v });
            let (s, c) = det::sin_cos(side as f32 * TAU / SIDES as f32);
            let up = Vec3::new(0.0, if ring == 0 { 1.0 } else { 0.0 }, 0.0);
            part.normals
                .push((out * s + along * (c * 0.4) + up).normalized());
            // half way between two joints a ring follows both
            let k = ring.saturating_sub(1);
            let (above, below) = (k.saturating_sub(1) / 2, (k / 2).min(JOINTS - 1));
            part.bindings.push(if ring == 0 {
                Binding::rigid(head)
            } else {
                Binding::between(first + above as u16, first + below as u16, 0.5)
            });
        }
    }
    Ok(part)
}

/// What a figure file cannot say about its clothes: `<name>.json` beside `<name>.glb`.
#[derive(Default, serde::Deserialize)]
pub struct Notes {
    /// Per part the points sewn to the body.
    pub pinned: BTreeMap<String, Vec<u32>>,
    /// Per part its rows of joints.
    pub chains: BTreeMap<String, Vec<Vec<String>>>,
    /// The body for cloth and hair; measured on what shows of it if there are none.
    #[serde(skip)]
    pub capsules: Vec<Capsule>,
    /// What it has on its feet, for [`Library::in_shoes`](crate::motions::Library::in_shoes).
    #[serde(skip)]
    pub shoes: Shoes,
    /// See [`Model::support`].
    #[serde(skip)]
    pub support: f32,
    /// Per part how it takes the light, where that is not matte.
    #[serde(skip)]
    pub finishes: BTreeMap<String, Finished>,
    /// See [`Model::glow`].
    #[serde(skip)]
    pub glow: Option<Srgba8>,
    /// Single hairs, for which part of the mesh, and their colour.
    #[serde(skip)]
    pub hairs: Option<(usize, Hairs, Srgba8)>,
    /// For which parts of the mesh, by point: [`ModelPart::wet`].
    #[serde(skip)]
    pub wet: Vec<(usize, Vec<Clung>, f32)>,
}

impl Notes {
    /// Reads them.
    pub fn read(json: &[u8]) -> Result<Self, Diagnostic> {
        serde_json::from_slice(json).map_err(|e| wrong(e.to_string()))
    }
}

/// The cut of a skirt around `axis` from `low` to `high`: at the hem half as wide again as
/// modelled, so it lies in folds and reaches over spread knees.
fn wide(vertices: &[Vertex], axis: Vec3, low: f32, high: f32) -> Vec<Vec3> {
    let cut = |v: &Vertex| {
        let wide = 1.0 + 0.5 * (high - v.y) / (high - low);
        Vec3::new(v.x * wide, v.y, axis.z + (v.z - axis.z) * wide)
    };
    vertices.iter().map(cut).collect()
}

/// The body of the figure in `mesh` as capsules.
pub fn measured(mesh: &Mesh) -> Result<Vec<Capsule>, Diagnostic> {
    let model = Model::from_mesh(mesh)?;
    let tailor = Tailor::new(&model, mesh);
    tailor.and_then(|t| t.capsules()).map_err(wrong)
}

/// Lets the parts `Rock`, `Umhang` and `Haare` of `model` move by themselves, as `notes` says:
/// the first two as cloth, the hair on its chains.
pub fn wear(model: &mut Model, mesh: &Mesh, notes: &Notes) -> Result<(), Diagnostic> {
    hang(model, mesh, notes).map_err(wrong)
}

fn hang(model: &mut Model, mesh: &Mesh, notes: &Notes) -> Result<(), String> {
    let t = Tailor::new(model, mesh)?;
    model.support = notes.support;
    model.glow = notes.glow;
    model.capsules = if notes.capsules.is_empty() {
        t.capsules()?
    } else {
        notes.capsules.clone()
    };
    if let Some((i, hairs, colour)) = &notes.hairs {
        let part = model.parts.get_mut(*i).ok_or("hairs without a part")?;
        part.hairs = Some((hairs.clone(), *colour));
    }
    for (i, clung, sheer) in &notes.wet {
        let part = model.parts.get_mut(*i).ok_or("wet cloth without a part")?;
        // the corners in the order of `Model::from_mesh`
        let corners = mesh.parts[*i].indices.as_chunks::<3>().0.iter();
        let corners = corners.flat_map(|&[a, b, c]| [a, c, b]);
        part.wet = (corners.map(|i| clung[i as usize]).collect(), *sheer);
    }
    for (part, from) in model.parts.iter_mut().zip(&mesh.parts) {
        if let Some(finish) = notes.finishes.get(&from.name) {
            part.surface = Some(*finish);
        }
        let is_skirt = from.name == "Rock";
        if !is_skirt && from.name != "Umhang" {
            continue;
        }
        let pinned = notes.pinned.get(&from.name).ok_or("nothing pinned")?;
        // the corners in the order of `Model::from_mesh`
        let corners = from.indices.as_chunks::<3>().0.iter();
        let corners = corners.flat_map(|&[a, b, c]| [a, c, b]);
        let held: Vec<bool> = corners.map(|i| pinned.contains(&i)).collect();
        let ys = part.vertices.iter().map(|v| v.y);
        let (low, high) = ys.fold((f32::MAX, f32::MIN), |(l, h), y| {
            (det::min(l, y), det::max(h, y))
        });
        let mut free = Vec::with_capacity(held.len());
        for ((v, binding), held) in part.vertices.iter().zip(&mut part.bindings).zip(held) {
            let down = (high - v.y) / (high - low);
            let mut far = cloak_leash(high - v.y);
            if is_skirt {
                (*binding, far) = t.skirt(down, Vec3::new(v.x, v.y, v.z))?;
            }
            free.push(if held { 0.0 } else { far });
        }
        let fabric = if is_skirt {
            skirt_fabric()
        } else {
            cloak_fabric()
        };
        let mut loose = loose(free, fabric);
        if is_skirt {
            t.fall(&mut loose, &part.vertices, low, high)?;
        } else {
            loose.sag = part.vertices.iter().map(|v| 0.9 * (high - v.y)).collect();
            // wider towards the hem than modelled, so that it falls in folds
            let wide = |v: &Vertex| {
                let down = (high - v.y) / (high - low);
                Vec3::new(v.x * (1.0 + 0.6 * down), v.y, v.z)
            };
            loose.cut = part.vertices.iter().map(wide).collect();
        }
        part.loose = Some(loose);
    }
    for (i, names) in notes.chains.get("Haare").into_iter().flatten().enumerate() {
        let joints = names.iter().map(|n| t.joint(n));
        model.chains.push(Chain {
            joints: joints.collect::<Result<_, _>>()?,
            link: i.checked_sub(1).map(|i| i as u16),
            ..STRAND
        });
    }
    Ok(())
}

/// Dresses `model`, which was read from `mesh`.
pub fn dress(model: &mut Model, mesh: &Mesh, outfit: Outfit) -> Result<(), Diagnostic> {
    sew(model, mesh, outfit).map_err(wrong)
}

fn sew(model: &mut Model, mesh: &Mesh, outfit: Outfit) -> Result<(), String> {
    let t = Tailor::new(model, mesh)?;
    model.capsules = t.capsules()?;

    let hips = t.at("pelvis")?.y;
    let neck = t.at("neck_01")?;
    let (arm, elbow) = (t.at("upperarm_l")?, t.at("lowerarm_l")?);
    // how far down the arm, on either side
    let sleeve = |s: &Spot| {
        let p = Vec3::new(s.at.x.abs(), s.at.y, s.at.z) - arm;
        p.dot(elbow - arm) / (elbow - arm).length_squared()
    };
    let shirt = |s: &Spot, low: f32, long: f32| {
        s.at.y > low
            && (s.at - neck).length() > 0.075
            && s.at.y < neck.y + 0.01
            && (!t.is_arm(s.joint()) || sleeve(s) < long)
    };
    let mut clothes = Vec::new();
    match outfit {
        Outfit::Skirt => {
            // tight shorts below, so that nothing shows
            clothes.push(t.shell(
                0.004,
                |s| s.at.y > hips - 0.2 && s.at.y < hips + 0.07 && !t.is_arm(s.joint()),
                |_| 0.0,
                None,
                weave([40, 40, 48], [40, 40, 48], 8),
            ));
            let fabric = Fabric {
                soft: 0.8,
                thickness: 0.01,
                ..Fabric::default()
            };
            clothes.push(t.shell(
                0.014,
                |s| shirt(s, hips + 0.02, 0.75),
                |s| {
                    let far = (s.at - neck).length();
                    let hem = (s.at.y - hips - 0.02) * 0.5;
                    let from_neck = det::max(far - 0.1, 0.0) * 0.3;
                    det::min(det::min(from_neck, det::max(hem, 0.004)), 0.035)
                },
                Some(fabric),
                weave([214, 208, 192], [96, 120, 150], 16),
            ));
            clothes.push(skirt(&t)?);
        }
        Outfit::Cloak => {
            clothes.push(t.shell(
                0.004,
                |s| s.at.y > 0.12 && s.at.y < hips + 0.05 && !t.is_arm(s.joint()),
                |_| 0.0,
                None,
                weave([44, 48, 58], [44, 48, 58], 8),
            ));
            clothes.push(t.shell(
                0.005,
                |s| shirt(s, hips + 0.03, 1.9),
                |_| 0.0,
                None,
                weave([70, 104, 92], [70, 104, 92], 8),
            ));
            clothes.push(cloak(&t)?);
        }
    }
    clothes.push(hair(&t, model)?);
    model.parts.extend(clothes);
    Ok(())
}
