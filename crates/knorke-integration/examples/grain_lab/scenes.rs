//! All motions originate in the CPU solver. Nothing in this module depends on detail level.
use knorke_math::{At, GridFrame3, IVec3, Quat, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::{Shape3, grains::*};
use knorke_types::{Seed, Tick, unit_f32};

pub(super) const R: f32 = 0.045;
pub(super) const TICKS: u32 = 240;
pub(super) const SIDE: u32 = 25;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scene {
    Pour,
    Roll,
    Wall,
    Wet,
    Cloth,
    Jelly,
    Mud,
    Vessel,
    Tear,
}
pub(super) const ALL: [Scene; 9] = [
    Scene::Pour,
    Scene::Roll,
    Scene::Wall,
    Scene::Wet,
    Scene::Cloth,
    Scene::Jelly,
    Scene::Mud,
    Scene::Vessel,
    Scene::Tear,
];

impl Scene {
    pub(super) fn info(self) -> (&'static str, &'static str, u32) {
        match self {
            Self::Pour => (
                "Schüttkegel",
                "Trockene Körner rollen in einen Haufen. Vergleiche die Reichweite mit dem zweiten Versuch.",
                76,
            ),
            Self::Roll => (
                "Freies Rollen",
                "Gleiche Quelle, gleiche Reibung, Rollwiderstand null. Die unteren Körner rollen nach außen weg.",
                76,
            ),
            Self::Wall => (
                "Bruchwand",
                "Die Seiten und die unterste Steinreihe sind fest eingespannt. Beim Einschlag brechen die spröden Fugen.",
                20,
            ),
            Self::Wet => (
                "Feuchter Sand",
                "Eine Kugel drückt eine Mulde ins Bett. Nur Körner, die sich berührt haben, haften aneinander.",
                85,
            ),
            Self::Cloth => (
                "Fangtuch",
                "Vier Ecken tragen das Tuch. Beim Aufprall geben die Fäden nach und drücken die Körner zurück.",
                49,
            ),
            Self::Jelly => (
                "Weichkörper",
                "Ein elastisches Gitter fällt auf eine Kugel. Es staucht sich und federt zurück.",
                21,
            ),
            Self::Mud => (
                "Schlamm",
                "Eine Säule sackt zusammen. Scherung verschiebt die haftenden Kontakte dauerhaft.",
                38,
            ),
            Self::Vessel => (
                "Glasbruch",
                "Ein dünnwandiger Behälter fällt auf die Kante. Die Schale zerbricht und der lose Sand läuft heraus.",
                24,
            ),
            Self::Tear => (
                "Reißprobe",
                "Die Aufhängungen ziehen am Gelee. Der Riss wächst entlang einer unregelmäßigen Schwachstelle.",
                42,
            ),
        }
    }
    pub(super) fn obstacle(self, t: u32) -> Option<(Vec3, f32)> {
        let time = t as f32 / 60.;
        match self {
            Self::Wet => {
                let u = ((time - 0.45) * 1.25).clamp(0., 1.) - ((time - 1.6) * 1.25).clamp(0., 1.);
                let ease = u * u * (3. - 2. * u);
                let retract = ((time - 2.4) * 2.).clamp(0., 1.);
                Some((Vec3::new(1.65 * retract, 0., 1.32 - 0.79 * ease), 0.45))
            }
            Self::Wall => Some((Vec3::new(0., -2.8 + time * 5.6, 1.04), 0.36)),
            Self::Jelly => Some((Vec3::new(0.13, 0., 0.34), 0.39)),
            _ => None,
        }
    }
}
pub(super) struct Lab {
    pub(super) scene: Scene,
    pub(super) g: Grains,
    pub(super) linked: usize,
    pub(super) cracks: usize,
    pub(super) orientation: Vec<Quat>,
    glass: Option<GlassPose>,
    asleep: bool,
}
impl Lab {
    pub(super) fn new(scene: Scene) -> Self {
        let wet = matches!(scene, Scene::Wet | Scene::Mud);
        let mut g = Grains::new(
            R,
            Capacity {
                grains: 3200,
                bonds: 22000,
                bridges: if wet { 36000 } else { 0 },
            },
        )
        .unwrap();
        let (size, bottom, material, links) = match scene {
            Scene::Wall => (
                [27, 3, 20],
                R,
                Material::SAND,
                Some(Elastic {
                    compliance: 0.,
                    damping: 0.,
                    tear: 0.029,
                }),
            ),
            Scene::Tear => ([20, 5, 6], 1.15, Material::SAND, None),
            Scene::Cloth => ([SIDE, SIDE, 1], 1.28, Material::SAND, Some(Elastic::CLOTH)),
            Scene::Jelly => (
                [10, 10, 10],
                2.08,
                Material::SAND,
                Some(Elastic {
                    tear: 0.,
                    compliance: 0.0014,
                    ..Elastic::JELLY
                }),
            ),
            Scene::Wet => ([25, 25, 4], R, Material::WET, None),
            Scene::Mud => ([10, 10, 17], R, Material::MUD, None),
            _ => ([0, 0, 0], 0., Material::SAND, None),
        };
        let [nx, ny, nz] = size;
        let spacing = if wet { R * 2. } else { R * 2.06 };
        let frame = GridFrame3::cube(
            Vec3::new(
                -(nx as f32) * spacing * 0.5,
                -(ny as f32) * spacing * 0.5,
                bottom - spacing * 0.5,
            ),
            spacing,
        );
        for z in 0..nz {
            for y in 0..ny {
                for x in 0..nx {
                    let mut at = frame
                        .center(At::new(IVec3::new(x as i32, y as i32, z as i32)))
                        .value;
                    if scene == Scene::Wet {
                        let s = Seed(72).derive(g.particles().len() as u64);
                        at.x += 0.003 * (unit_f32(s.0) - 0.5);
                        at.y += 0.003 * (unit_f32(s.derive(1).0) - 0.5);
                    } else if scene == Scene::Mud {
                        // Fill a round mould with staggered discs. Round off
                        // the top shoulder instead of dropping a square brick.
                        let i = y * nx + x;
                        let rings = [0, 3, 12, 26, 45, 70, 100];
                        let k = rings.partition_point(|&start| start <= i) - 1;
                        let radius = 0.055 + 0.091 * k as f32;
                        let angle = core::f32::consts::TAU * (i - rings[k]) as f32
                            / (rings[k + 1] - rings[k]) as f32;
                        let (sin, cos) =
                            knorke_math::det::sin_cos(angle + z as f32 * 0.012 + k as f32 * 1.19);
                        at.x = radius * cos + z as f32 * 0.008;
                        at.y = radius * sin;
                        let r = k as f32 / 5.;
                        at.z += 0.09 * (1. - r * r * r) * (z as f32 / (nz - 1) as f32);
                    }
                    let mut p = Grain::new(at, material);
                    if (scene == Scene::Wall && (z == 0 || x == 0 || x == nx - 1))
                        || (scene == Scene::Tear && (x == 0 || x == nx - 1))
                        || (scene == Scene::Cloth
                            && (x == 0 || x == nx - 1)
                            && (y == 0 || y == ny - 1))
                    {
                        p.inverse_mass = 0.;
                    }
                    if scene == Scene::Mud {
                        p.velocity.x = z as f32 * 0.065;
                    }
                    g.add(p).unwrap();
                }
            }
        }
        let mut linked = if wet { g.particles().len() } else { 0 };
        if scene == Scene::Vessel {
            linked = vessel(&mut g);
        }
        if scene == Scene::Tear {
            linked = g.particles().len();
            // A slanted, wavy weak region. Crossing bonds yield progressively
            // from the lower lip up instead of releasing an entire plane at once.
            let left = |id: u32| {
                let y = id / 20 % 5;
                let z = id / 100;
                id % 20 < [8, 9, 11, 10, 11, 12][z as usize] + u32::from(y >= 3)
            };
            let law = Elastic {
                tear: 0.,
                compliance: 0.00015,
                ..Elastic::JELLY
            };
            g.lattice(0, size, law).unwrap();
            for i in 0..g.bonds().len() {
                let edge = g.bonds()[i];
                if left(edge.a) != left(edge.b) {
                    let noise = unit_f32(Seed(240).derive(i as u64).0);
                    let tear = 0.16 + 0.065 * (edge.a / 100) as f32 + 0.06 * noise;
                    g.set_elastic(i, Elastic { tear, ..law }).unwrap();
                }
            }
        }
        if let Some(law) = links {
            g.lattice(0, size, law).unwrap();
            linked = g.particles().len();
        }
        Self {
            scene,
            glass: (scene == Scene::Vessel).then(|| GlassPose::new(&g, linked)),
            g,
            linked,
            cracks: 0,
            orientation: Vec::with_capacity(3200),
            asleep: scene == Scene::Wall,
        }
    }
    // View data shared by the recorder and WebAssembly. A broken edge is
    // identified by its two ordered shell indices, even after recontact.
    pub(super) fn broken_glass(&self) -> impl Iterator<Item = u32> + '_ {
        self.g
            .bonds()
            .iter()
            .filter(|e| e.broken)
            .map(|e| e.a.min(e.b) * self.linked as u32 + e.a.max(e.b))
    }

    pub(super) fn step(&mut self, t: u32, probe: Option<&mut Tool>) {
        // Resting, fully supported slab. Wake the entire island on approach
        // or external input, before the first possible contact.
        if self.asleep {
            let (next, radius) = self.scene.obstacle(t + 1).unwrap();
            if next.y + radius < -3.1 * R
                && probe.is_none()
                && self.g.particles().len() == self.linked
            {
                return;
            }
            self.asleep = false;
        }
        if self.scene == Scene::Tear && (25..=140).contains(&t) {
            let speed = 0.64
                * ((t - 25) as f32 / 15.).clamp(0., 1.)
                * ((140 - t) as f32 / 15.).clamp(0., 1.);
            for i in (0..600).step_by(20) {
                self.g.drive(i, Vec3::new(-speed, 0., 0.)).unwrap();
                self.g.drive(i + 19, Vec3::new(speed, 0., 0.)).unwrap();
            }
        }
        let fabric = self.scene == Scene::Cloth;
        if fabric && t < 112 {
            // Stagger the releases within the tick and vary the rate. Keep
            // the total mass of the original 448-grain cloth test.
            let count = [4, 3, 5, 4, 5, 3, 4][(t % 7) as usize];
            let released = t / 7 * 28 + [0, 4, 7, 12, 16, 21, 24][(t % 7) as usize];
            for k in 0..count {
                let i = t * 7 + k;
                let seed = Seed(314).derive(i as u64);
                let rand = |j| unit_f32(seed.derive(j).0);
                let site = ((released + k) * 7) % 16;
                let (radius, turn) = match site {
                    0 => (0., 0.),
                    1..=5 => (0.111, site as f32 / 5.),
                    _ => (0.224, (site - 6) as f32 / 10.),
                };
                let angle = turn * core::f32::consts::TAU + 0.03 * (rand(0) - 0.5);
                let (sin, cos) = knorke_math::det::sin_cos(angle);
                let r = radius + 0.006 * (rand(1) - 0.5);
                let v = 2.6 + rand(2);
                let age = (k as f32 + rand(3)) / (60. * count as f32);
                let mut p = Grain::new(Vec3::new(r * cos, r * sin, 2.54 - v * age), Material::SAND);
                p.inverse_mass = 4.;
                p.velocity = Vec3::new(0.56 * (rand(4) - 0.5), 0.56 * (rand(5) - 0.5), -v);
                p.spin = Vec3::new(rand(6) - 0.5, rand(7) - 0.5, rand(8) - 0.5) * 12.;
                self.g.add(p).unwrap();
            }
        } else if matches!(self.scene, Scene::Pour | Scene::Roll) && t < 168 {
            let mut mat = Material::SAND;
            if self.scene == Scene::Roll {
                mat.rolling = 0.;
            }
            // Eight new grains per tick, twenty-four staggered source sites.
            // Separate successive releases from the same site by three ticks.
            let frame = GridFrame3::cube(Vec3::new(-0.26, -0.26, 2.5), 0.104);
            for k in 0..8 {
                let s = Seed(21).derive((t * 8 + k) as u64);
                let u = |j| unit_f32(s.derive(j).0) - 0.5;
                let site = ((t % 3 * 8 + k) * 7) % 24;
                let site = site + u32::from(site >= 12);
                let centre = frame
                    .center(At::new(IVec3::new((site % 5) as i32, (site / 5) as i32, 0)))
                    .value;
                let mut p = Grain::new(
                    centre + Vec3::new(0.012 * u(0), 0.012 * u(1), 0.037 * u(2)),
                    mat,
                );
                p.velocity = Vec3::new(
                    0.54 * u(3) - centre.x * 0.65,
                    0.54 * u(4) - centre.y * 0.65,
                    -3.1 + 1.55 * u(5),
                );
                p.spin = Vec3::new(u(6), u(7), u(8)) * 22.;
                self.g.add(p).unwrap();
            }
        }
        let tool = self.scene.obstacle(t).map(|(at, r)| {
            let mut tool = Tool::new(Shape3::sphere(r), at);
            tool.to = self.scene.obstacle(t + 1).unwrap().0;
            tool
        });
        let mut tools = [tool.unwrap_or_else(|| Tool::new(Shape3::sphere(R), Vec3::ZERO)); 2];
        let mut count = usize::from(tool.is_some());
        if let Some(extra) = probe.as_deref() {
            tools[count] = *extra;
            count += 1;
        }
        self.g
            .step(
                Tick(t.into()),
                1. / 60.,
                6,
                Vec3::new(0., 0., -9.81),
                &mut tools[..count],
                &mut NoProbe,
            )
            .unwrap();
        if let Some(extra) = probe {
            *extra = tools[count - 1];
        }
        if matches!(
            self.scene,
            Scene::Roll | Scene::Pour | Scene::Cloth | Scene::Vessel
        ) {
            self.orientation
                .resize(self.g.particles().len(), Quat::IDENTITY);
            let first = if let Some(glass) = &mut self.glass {
                glass.update(&self.g, &mut self.orientation[..self.linked]);
                self.linked
            } else {
                0
            };
            for (q, g) in self.orientation[first..]
                .iter_mut()
                .zip(&self.g.particles()[first..])
            {
                *q = q.integrate(g.spin, 1. / 60.);
            }
        }
        self.cracks += self.g.fractures().len();
        assert_eq!(self.g.stats().overflow, 0);
    }
}

// The spin at a spherical contact is not the orientation of a bonded panel.
// Fit each glass patch to its surviving edges. Only unsupported shards tumble,
// losing angular motion as they come to rest. A new impact wakes them again.
struct GlassPose {
    rest: Vec<Vec3>,
    fit: Vec<(Vec3, u32)>,
}

impl GlassPose {
    fn new(g: &Grains, n: usize) -> Self {
        Self {
            rest: g.particles()[..n].iter().map(|p| p.position).collect(),
            fit: vec![(Vec3::ZERO, 0); n],
        }
    }

    fn update(&mut self, g: &Grains, pose: &mut [Quat]) {
        let points = g.particles();
        self.fit.fill((Vec3::ZERO, 0));
        for edge in g.bonds().iter().filter(|e| !e.broken) {
            let (a, b) = (edge.a as usize, edge.b as usize);
            let initial = (self.rest[b] - self.rest[a]) / edge.rest;
            let now = (points[b].position - points[a].position).normalize_or_zero();
            for i in [a, b] {
                self.fit[i].0 += pose[i].rotate(initial).cross(now);
                self.fit[i].1 += 1;
            }
        }
        for (i, q) in pose.iter_mut().enumerate() {
            let p = points[i];
            let (error, links) = self.fit[i];
            let speed = p.velocity.length();
            if speed < 0.08 {
                continue;
            }
            let turn = if links > 0 {
                let delta = error / links as f32;
                delta * 0.85
            } else {
                let rate = knorke_math::det::min(16., speed / R);
                p.spin * (rate / knorke_math::det::max(rate, p.spin.length()) / 60.)
            };
            *q = q.integrate(turn, 1.);
        }
    }
}

// Keep the shell and loose contents in separate index ranges for drawing.
fn vessel(g: &mut Grains) -> usize {
    const N: usize = 12;
    let mut ids = [None; N * N * N];
    let frame = GridFrame3::cube(Vec3::splat(-0.57), 0.095);
    let rotation = knorke_math::Quat::from_axis_angle(Vec3::new(0., 1., 0.), 0.25);
    let point = |i: usize| {
        let p = IVec3::new((i % N) as i32, (i / N % N) as i32, (i / (N * N)) as i32);
        rotation.rotate(frame.center(At::new(p)).value) + Vec3::new(0., 0., 1.98)
    };
    for (i, id) in ids.iter_mut().enumerate() {
        if i < N * N || matches!(i % N, 0 | 11) || matches!(i / N % N, 0 | 11) {
            let glass = Material {
                rolling: 0.78,
                friction: 0.54,
                ..Material::SAND
            };
            *id = Some(g.add(Grain::new(point(i), glass)).unwrap());
        }
    }
    let linked = g.particles().len();
    // Let cracks run between irregular regions of tougher glass. The
    // impact decides which seams actually open and can also chip a region.
    let mut region = [0; N * N * N];
    for (i, p) in g.particles().iter().enumerate() {
        let mut nearest = f32::INFINITY;
        for site in 0..96 {
            let j = (Seed(733).derive(site).0 % linked as u64) as usize;
            let d = (g.particles()[j].position - p.position).length_squared();
            if d < nearest {
                nearest = d;
                region[i] = j;
            }
        }
    }
    for (i, &id) in ids.iter().enumerate() {
        if let Some(a) = id {
            for &b in ids[i.saturating_sub(2 * N * N + N + 1)..i].iter().flatten() {
                let d = g.particles()[a as usize]
                    .position
                    .distance(g.particles()[b as usize].position);
                // Brace the interior of a shard against folding at a row
                // of hinges. Longer braces must not cross a weak seam.
                let same = region[a as usize] == region[b as usize];
                if d < 0.17 || (same && d < 0.22) {
                    let glass = Elastic {
                        compliance: 0.,
                        tear: if same { 0.115 } else { 0.014 },
                        ..Elastic::GLASS
                    };
                    g.link(a, b, glass).unwrap();
                }
            }
        } else if i < 9 * N * N {
            g.add(Grain::new(point(i), Material::SAND)).unwrap();
        }
    }
    linked
}
