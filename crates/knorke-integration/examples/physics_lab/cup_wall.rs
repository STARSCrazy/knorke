//! Pose-driven pouring, splash and recapture in moving open cups.

use knorke_math::{At, GridFrame3, Vec3, det};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{BodyFilm, Liquid, Material, Options, Parcel};
use knorke_physics::{
    Body, BodyDesc, BodyHandle, BodyKind, CupShape, CupWater, D3, QueryFilter, Settings, Shape3,
    World,
};
use knorke_types::{EventQueue, Serial, Tick};

pub(super) const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);
const DT: f32 = 1.0 / 60.0;
const DENSITY: f32 = 740.0;
const CAPACITY: usize = 2048;
const THROW: u64 = 65;
pub(super) const CELL: f32 = 0.20;
pub(super) const SIZE: [usize; 3] = [50, 42, 8];
pub(super) const BALL_RADIUS: f32 = 0.19;

struct Cup {
    body: BodyHandle<D3>,
    water: CupWater,
    film: BodyFilm,
    lower: bool,
}

#[derive(Clone, Copy)]
struct Airborne {
    drop: Parcel,
    source: Option<BodyHandle<D3>>,
    first_step: bool,
}

pub(super) struct Scene {
    world: World,
    cups: Vec<Cup>,
    airborne: Vec<Airborne>,
    scratch: Vec<Airborne>,
    pub(super) pool: Liquid,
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

fn pool_frame() -> GridFrame3 {
    GridFrame3::cube(Vec3::new(-4.2, -4.2, -CELL), CELL)
}

impl Scene {
    pub(super) fn new(wall: bool) -> Self {
        Self::with_fill(wall, 1.0)
    }

    fn with_fill(wall: bool, fill_scale: f32) -> Self {
        let [nx, ny, nz] = SIZE;
        let mut walls = vec![false; nx * ny * nz];
        walls[..nx * ny].fill(true);
        let pool = Liquid::new(
            pool_frame(),
            SIZE,
            &walls,
            Material::WATER,
            Options::default(),
        )
        .unwrap()
        .with_inertial_flow()
        .with_parcel_capacity(384);
        let mut settings = Settings::new(GRAVITY);
        settings.substeps = 8;
        let mut scene = Self {
            world: World::<D3>::new(settings),
            cups: Vec::new(),
            pool,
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
                        (if row == 0 { 0.32 } else { 0.72 }) * fill_scale,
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
                    0.18 * fill_scale,
                    false,
                    true,
                );
            }
        } else {
            scene.add_cup(
                shape,
                Vec3::new(-0.49, 0.0, 1.28),
                0.76 * fill_scale,
                true,
                false,
            );
            let catcher = CupShape::new(0.37, 0.24, 0.035).unwrap();
            scene.add_cup(
                catcher,
                Vec3::new(0.13, 0.0, -catcher.bottom_z() + 0.001),
                0.05 * fill_scale,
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
            film: BodyFilm::new(0.6).unwrap(),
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

    pub(super) fn parcels(&self) -> impl Iterator<Item = Parcel> + '_ {
        self.airborne
            .iter()
            .map(|p| p.drop)
            .chain(self.pool.parcels().iter().copied())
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
                .step_with_liquid(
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
                if let Shape3::Cup(shape) = *body.shape() {
                    let foot = body.position()
                        + body
                            .rotation()
                            .rotate(Vec3::new(0.0, 0.0, shape.bottom_z() + 0.015));
                    cup.film.wet_on(&mut self.pool, At::new(foot)).unwrap();
                    if body.linear_velocity().z > 0.35 {
                        let _ = cup.film.drip(
                            &mut self.pool,
                            At::new(foot),
                            body.linear_velocity(),
                            0.00006,
                        );
                    }
                }
                if self.airborne.len() < CAPACITY
                    && let Some(drop) = cup.water.spill(body, GRAVITY, DT, 0.0018)
                {
                    self.airborne.push(Airborne {
                        drop,
                        source: Some(cup.body),
                        first_step: true,
                    });
                }
            }
            self.advance_water();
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
            let origin = drop.position;
            let delta = drop.drift(GRAVITY, DT);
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
                let accepted = self.pool.pour_at(At::new(floor), drop.volume).unwrap();
                let surface = Vec3::new(
                    floor.x,
                    floor.y,
                    self.pool.fill_at(At::new(floor)) * CELL + 0.03 * CELL,
                );
                if drop.velocity.z < -1.65 {
                    self.splashed += f64::from(self.pool.splash(
                        At::new(surface),
                        drop.velocity,
                        accepted * 0.24,
                    ));
                }
                drop.volume = det::max(drop.volume - accepted, 0.0);
                if drop.volume <= 1e-8 {
                    continue;
                }
                drop.position = floor + Vec3::new(0.0, 0.0, 0.015);
                drop.velocity = Vec3::new(0.7, drop.velocity.y * 0.27, 0.35);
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
            .map(|cup| f64::from(cup.water.volume()) + f64::from(cup.film.volume()))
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
        let mut empty = Scene::with_fill(true, 0.0);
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
        empty.advance(64);
        let empty_before: Vec<_> = empty.cups().map(|(body, _)| body.position()).collect();
        let mut peak_motion_delta = 0.0;
        for _ in 0..26 {
            scene.advance(10);
            empty.advance(10);
            let mean_delta = scene
                .cups()
                .zip(empty.cups())
                .zip(before.iter().zip(&empty_before))
                .map(|(((wet, _), (dry, _)), (&wet_start, &dry_start))| {
                    ((wet.position() - wet_start) - (dry.position() - dry_start)).length()
                })
                .sum::<f32>()
                / before.len() as f32;
            peak_motion_delta = det::max(peak_motion_delta, mean_delta);
        }
        let held = scene
            .cups()
            .map(|(_, water)| f64::from(water.volume()))
            .sum::<f64>();
        let floor = scene.pool.volume();
        let initial = scene.initial_volume;
        let balance_error = (scene.total() - initial).abs();
        println!(
            "cup wall: initial={initial:.6}, held={held:.6}, floor={floor:.6}, other={:.6}, lower recapture={:.6}, balance error={balance_error:.8}, peak mean displacement delta={peak_motion_delta:.4}",
            scene.total() - held - floor,
            scene.lower_caught
        );
        assert!(held > 0.05 * initial && floor > 0.05 * initial);
        assert!(peak_motion_delta > 0.05, "{peak_motion_delta}");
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
        assert!(balance_error < 0.0001, "{balance_error}");
    }
}
