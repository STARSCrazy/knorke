//! Pose-driven pouring, splash and recapture in moving open cups.

use knorke_math::{At, GridFrame, Vec2, Vec3, det};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{CupWater, Drop, Liquid3, Material, Options};
use knorke_physics::{
    Body, BodyDesc, BodyHandle, BodyKind, CupShape, D3, QueryFilter, Settings, Shape3, World3,
};
use knorke_types::{EventQueue, Serial, Tick};

pub(super) const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);
const DT: f32 = 1.0 / 60.0;
const DENSITY: f32 = 740.0;
const CAPACITY: usize = 2048;
const THROW: u64 = 65;
pub(super) const CELL: f32 = 0.20;
pub(super) const SIZE: [usize; 3] = [50, 42, 2];
pub(super) const BALL_RADIUS: f32 = 0.19;

struct Cup {
    body: BodyHandle<D3>,
    water: CupWater,
    lower: bool,
}

#[derive(Clone, Copy)]
struct Parcel {
    drop: Drop,
    source: Option<BodyHandle<D3>>,
    first_step: bool,
    splash: bool,
}

pub(super) struct Scene {
    world: World3,
    cups: Vec<Cup>,
    airborne: Vec<Parcel>,
    scratch: Vec<Parcel>,
    pub(super) pool: Liquid3,
    ripples: Ripples,
    ball: Option<BodyHandle<D3>>,
    events: EventQueue<knorke_physics::Event<D3>>,
    wall: bool,
    tick: u64,
    initial_volume: f64,
    caught: f64,
    lower_caught: f64,
    splashed: f64,
    ball_contacts: usize,
}

fn floor_frame() -> GridFrame {
    GridFrame::square(Vec2::new(-4.2, -4.2), CELL)
}

struct Ripples {
    height: Vec<f32>,
    previous: Vec<f32>,
}

impl Ripples {
    fn new() -> Self {
        Self {
            height: vec![0.0; SIZE[0] * SIZE[1]],
            previous: vec![0.0; SIZE[0] * SIZE[1]],
        }
    }

    fn impact(&mut self, point: Vec3, impulse: f32) {
        let tile = floor_frame()
            .cell_of(At::new(Vec2::new(point.x, point.y)))
            .value;
        if tile.x < 1 || tile.y < 1 || tile.x >= SIZE[0] as i32 - 1 || tile.y >= SIZE[1] as i32 - 1
        {
            return;
        }
        let width = SIZE[0];
        let index = tile.y as usize * width + tile.x as usize;
        let lift = (impulse * 0.9).clamp(0.0, 0.018);
        self.height[index] += lift;
        for neighbour in [index - 1, index + 1, index - width, index + width] {
            self.height[neighbour] -= lift * 0.25;
        }
    }

    fn advance(&mut self) {
        let width = SIZE[0];
        for y in 1..SIZE[1] - 1 {
            for x in 1..width - 1 {
                let i = y * width + x;
                let height = self.height[i];
                let laplacian = self.height[i - 1]
                    + self.height[i + 1]
                    + self.height[i - width]
                    + self.height[i + width]
                    - 4.0 * height;
                self.previous[i] = height + 0.95 * (height - self.previous[i]) + 0.12 * laplacian;
            }
        }
        core::mem::swap(&mut self.height, &mut self.previous);
    }
}

impl Scene {
    pub(super) fn new(wall: bool) -> Self {
        let [nx, ny, nz] = SIZE;
        let mut walls = vec![false; nx * ny * nz];
        walls[..nx * ny].fill(true);
        let pool = Liquid3::new(
            floor_frame(),
            -CELL,
            SIZE,
            &walls,
            Material::WATER,
            Options::default(),
        )
        .unwrap();
        let mut settings = Settings::new(GRAVITY);
        settings.substeps = 8;
        let mut scene = Self {
            world: World3::new(settings),
            cups: Vec::new(),
            pool,
            ripples: Ripples::new(),
            ball: None,
            airborne: Vec::with_capacity(CAPACITY),
            scratch: Vec::with_capacity(CAPACITY),
            events: EventQueue::new(),
            wall,
            tick: 0,
            initial_volume: 0.0,
            caught: 0.0,
            lower_caught: 0.0,
            splashed: 0.0,
            ball_contacts: 0,
        };
        scene
            .world
            .insert(
                &BodyDesc::fixed(Shape3::cuboid(Vec3::new(7.0, 5.0, 0.1)))
                    .at(Vec3::new(0.0, 0.0, -0.1))
                    .material(1.0, 0.55, 0.12),
            )
            .unwrap();
        let shape = CupShape::new(0.235, 0.38, 0.028).unwrap();
        if wall {
            for row in 0..3 {
                let count = 5 - row;
                for i in 0..count {
                    let y = (i as f32 - (count - 1) as f32 * 0.5) * 0.478;
                    let z = -shape.bottom_z() + row as f32 * 0.38 + 0.001;
                    scene.add_cup(
                        shape,
                        Vec3::new(0.0, y, z),
                        if row == 0 { 0.32 } else { 0.72 },
                        false,
                        row == 0,
                    );
                }
            }
            // These lower cups stand downstream of the wall's feet.
            for i in -2..=2 {
                scene.add_cup(
                    shape,
                    Vec3::new(0.61, i as f32 * 0.478, -shape.bottom_z() + 0.001),
                    0.18,
                    false,
                    true,
                );
            }
        } else {
            scene.add_cup(shape, Vec3::new(-0.49, 0.0, 1.28), 0.76, true, false);
            let catcher = CupShape::new(0.37, 0.24, 0.035).unwrap();
            scene.add_cup(
                catcher,
                Vec3::new(0.13, 0.0, -catcher.bottom_z() + 0.001),
                0.05,
                false,
                true,
            );
        }
        scene
    }

    fn add_cup(&mut self, shape: CupShape, position: Vec3, fill: f32, held: bool, lower: bool) {
        let shape_body = Shape3::Cup(shape);
        let desc = if held {
            BodyDesc::kinematic(shape_body)
        } else {
            BodyDesc::dynamic(shape_body)
        };
        let handle = self
            .world
            .insert(
                &desc
                    .at(position)
                    .material(DENSITY, 0.45, 0.03)
                    .damping(0.08, 0.16),
            )
            .unwrap();
        let volume = shape.capacity() * fill;
        let water = CupWater::new(shape, volume).unwrap();
        self.initial_volume += f64::from(volume);
        self.cups.push(Cup {
            body: handle,
            water,
            lower,
        });
    }

    pub(super) fn cups(&self) -> impl Iterator<Item = (&Body<D3>, &CupWater)> {
        self.cups
            .iter()
            .map(|cup| (self.world.body(cup.body).unwrap(), &cup.water))
    }

    pub(super) fn ball(&self) -> Option<Vec3> {
        self.ball
            .and_then(|h| self.world.body(h))
            .map(Body::position)
    }

    pub(super) fn drops(&self) -> impl Iterator<Item = Drop> + '_ {
        self.airborne.iter().map(|p| p.drop)
    }

    pub(super) fn ripple(&self, x: usize, y: usize) -> f32 {
        self.ripples.height[y * SIZE[0] + x]
    }

    pub(super) fn advance(&mut self, ticks: u64) {
        for _ in 0..ticks {
            if self.wall && self.tick == THROW {
                self.ball = Some(
                    self.world
                        .insert(
                            &BodyDesc::dynamic(Shape3::sphere(BALL_RADIUS))
                                .at(Vec3::new(-2.70, 0.18, 1.03))
                                .moving(Vec3::new(7.5, 0.0, 0.65), Vec3::ZERO)
                                .material(4100.0, 0.40, 0.13),
                        )
                        .unwrap(),
                );
            }
            if !self.wall && matches!(self.tick, 36 | 112) {
                let speed = if self.tick == 36 { 1.55 } else { 0.0 };
                self.world
                    .set_velocity(self.cups[0].body, Vec3::ZERO, Vec3::new(0.0, speed, 0.0))
                    .unwrap();
            }
            for cup in &self.cups {
                if self.world.body(cup.body).unwrap().kind() == BodyKind::Dynamic {
                    self.world
                        .set_cup_load(cup.body, DENSITY, 1000.0, cup.water.volume())
                        .unwrap();
                }
            }
            self.world
                .step_with_liquid_volume(
                    &mut self.pool,
                    Tick(self.tick),
                    &Serial,
                    &mut NoProbe,
                    &mut self.events,
                )
                .unwrap();
            if let Some(ball) = self.ball {
                self.ball_contacts += self
                    .world
                    .contacts()
                    .filter(|(a, b, contact)| {
                        contact.min_separation() <= 0.0
                            && ((*a == ball && self.cups.iter().any(|cup| cup.body == *b))
                                || (*b == ball && self.cups.iter().any(|cup| cup.body == *a)))
                    })
                    .count();
            }
            self.events.keep_ticks(Tick(self.tick), 2);
            for cup in &mut self.cups {
                let body = self.world.body(cup.body).unwrap();
                if self.airborne.len() < CAPACITY
                    && let Some(drop) = cup.water.spill(body, GRAVITY, DT, 0.0018)
                {
                    self.airborne.push(Parcel {
                        drop,
                        source: Some(cup.body),
                        first_step: true,
                        splash: false,
                    });
                }
            }
            self.advance_water();
            self.ripples.advance();
            self.tick += 1;
        }
    }

    fn advance_water(&mut self) {
        core::mem::swap(&mut self.airborne, &mut self.scratch);
        self.airborne.clear();
        let pending = self.scratch.len();
        for i in 0..pending {
            let mut parcel = self.scratch[i];
            let drop = &mut parcel.drop;
            drop.velocity += GRAVITY * DT;
            let origin = drop.position;
            let delta = drop.velocity * DT;
            let target = origin + delta;
            let hit = self.world.raycast(
                origin,
                delta,
                1.0,
                &QueryFilter {
                    exclude: if parcel.first_step {
                        parcel.source
                    } else {
                        None
                    },
                    ..QueryFilter::all()
                },
            );
            let terrain_time = if target.z <= 0.0 && delta.z < 0.0 {
                (-origin.z / delta.z).clamp(0.0, 1.0)
            } else {
                1.0
            };
            let limit = hit.map_or(terrain_time, |hit| det::min(hit.t, terrain_time));
            let mouth = self
                .cups
                .iter()
                .enumerate()
                .filter_map(|(index, cup)| {
                    let body = self.world.body(cup.body).unwrap();
                    CupWater::entry_time(body, origin, target)
                        .filter(|&t| t < limit)
                        .map(|t| (index, t))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            parcel.first_step = false;
            if let Some((index, crossing)) = mouth {
                let cup = &mut self.cups[index];
                let body = self.world.body(cup.body).unwrap();
                let caught = cup.water.catch(body, origin, target, drop.volume);
                if caught > 0.0 {
                    drop.volume = det::max(drop.volume - caught, 0.0);
                    self.caught += f64::from(caught);
                    if cup.lower && parcel.source != Some(cup.body) {
                        self.lower_caught += f64::from(caught);
                    }
                    let momentum = (drop.velocity - body.linear_velocity()) * (1000.0 * caught);
                    self.world
                        .apply_impulse(cup.body, momentum, Some(origin))
                        .unwrap();
                }
                if drop.volume <= 1e-8 {
                    continue;
                }
                // A full receiver turns the rest into overflow above its rim.
                let body = self.world.body(cup.body).unwrap();
                let up = body.rotation().rotate(Vec3::new(0.0, 0.0, 1.0));
                let contact = origin + delta * crossing;
                let side = contact - body.position();
                let tangent = side - up * up.dot(side);
                let outward = tangent * det::min(5.0, 1.0 / det::max(tangent.length(), 1e-4));
                drop.position = contact + up * 0.01;
                drop.velocity =
                    body.linear_velocity() + up * 0.6 + outward + Vec3::new(0.24, 0.0, 0.0);
                self.airborne.push(parcel);
                continue;
            }
            if target.z <= 0.0
                && hit.is_none_or(|hit| {
                    self.world
                        .body(hit.body)
                        .is_some_and(|body| body.kind() == BodyKind::Static)
                        || hit.t >= terrain_time
                })
            {
                let contact = origin + delta * terrain_time;
                let floor = Vec3::new(
                    contact.x.clamp(-4.19, 5.79),
                    contact.y.clamp(-4.19, 4.19),
                    0.001,
                );
                let mut landed = drop.volume;
                if !parcel.splash
                    && drop.velocity.z < -1.65
                    && self.airborne.len() + pending - i + 2 < CAPACITY
                {
                    let spray = drop.volume * 0.09;
                    let offset = if (self.tick + i as u64).is_multiple_of(2) {
                        -1.0
                    } else {
                        1.0
                    };
                    for side in [-1.0, 1.0] {
                        self.airborne.push(Parcel {
                            drop: Drop {
                                position: floor + Vec3::new(0.0, 0.0, 0.018),
                                velocity: Vec3::new(
                                    offset * 0.90 + drop.velocity.x * 0.19,
                                    side * 0.85,
                                    -drop.velocity.z * 0.29,
                                ),
                                volume: spray,
                            },
                            source: parcel.source,
                            first_step: false,
                            splash: true,
                        });
                    }
                    landed -= 2.0 * spray;
                    self.splashed += f64::from(2.0 * spray);
                }
                let accepted = self.pool.pour_at(floor, landed).unwrap();
                self.ripples.impact(floor, accepted * (-drop.velocity.z));
                drop.volume = det::max(landed - accepted, 0.0);
                if drop.volume <= 1e-8 {
                    continue;
                }
                drop.position = floor + Vec3::new(0.0, 0.0, 0.015);
                drop.velocity = Vec3::new(0.7, drop.velocity.y * 0.27, 0.35);
                parcel.splash = true;
            } else if let Some(hit) = hit {
                if self.world.body(hit.body).unwrap().kind() == BodyKind::Static {
                    drop.position = origin + delta * hit.t + Vec3::new(0.0, 0.0, 0.004);
                    drop.velocity.z = -0.22;
                } else {
                    drop.position = origin + delta * hit.t + hit.normal * 0.005;
                    let body = self.world.body(hit.body).unwrap();
                    let motion = body.linear_velocity()
                        + body
                            .angular_velocity()
                            .cross(drop.position - body.position());
                    let normal_speed = (drop.velocity - motion).dot(hit.normal);
                    let change = hit.normal * (-1.25 * det::min(normal_speed, 0.0));
                    drop.velocity += change;
                    self.world
                        .apply_impulse(
                            hit.body,
                            change * (-1000.0 * drop.volume),
                            Some(drop.position),
                        )
                        .unwrap();
                }
            } else {
                drop.position = target;
            }
            self.airborne.push(parcel);
        }
        self.scratch.clear();
    }

    pub(super) fn summary(&self) -> (f64, f64, f64, f64, usize) {
        (
            self.caught,
            self.lower_caught,
            self.pool.volume(),
            self.splashed,
            self.ball_contacts,
        )
    }

    #[cfg(test)]
    fn total(&self) -> f64 {
        self.cups
            .iter()
            .map(|cup| f64::from(cup.water.volume()))
            .sum::<f64>()
            + self
                .airborne
                .iter()
                .map(|parcel| f64::from(parcel.drop.volume))
                .sum::<f64>()
            + self.pool.volume()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilting_cup_pours_into_the_lower_receiver() {
        let mut scene = Scene::new(false);
        scene.advance(32);
        assert_eq!(scene.summary().0, 0.0);
        scene.advance(240);
        assert!(scene.lower_caught > 0.001, "{:?}", scene.summary());
        assert!((scene.total() - scene.initial_volume).abs() < 0.00005);
    }

    #[test]
    fn ball_disturbs_the_stack_and_water_reaches_both_receivers() {
        let mut scene = Scene::new(true);
        let stacked: Vec<_> = scene.cups().map(|(body, _)| body.position()).collect();
        scene.advance(64);
        assert_eq!(scene.ball_contacts, 0);
        let before: Vec<_> = scene.cups().map(|(body, _)| body.position()).collect();
        assert!(
            before
                .iter()
                .zip(stacked)
                .all(|(&settled, initial)| (settled - initial).length() < 0.075)
        );
        assert!(scene.pool.volume() < 0.0001, "{:?}", scene.summary());
        scene.advance(260);
        let moved = scene
            .cups()
            .zip(before)
            .filter(|((body, _), origin)| (body.position() - *origin).length() > 0.12)
            .count();
        assert!(
            scene.ball_contacts > 0 && moved >= 4,
            "{moved} {:?}",
            scene.summary()
        );
        assert!(
            scene.lower_caught > 0.001 && scene.pool.volume() > 0.001,
            "{:?}",
            scene.summary()
        );
        assert!(scene.splashed > 0.001, "{:?}", scene.summary());
        assert!(
            (scene.total() - scene.initial_volume).abs() < 0.0001,
            "{} {}",
            scene.total(),
            scene.initial_volume
        );
    }
}
