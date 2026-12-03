//! Three independent 3D ramp lanes driven by the same repeatable push sequence.

use knorke_math::{GridFrame, Quat, Vec2, Vec3, det};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{Drop, Liquid3, Material, Options, Reservoir};
use knorke_physics::{BodyDesc, BodyHandle, D3, Settings, Shape3, World3};
use knorke_types::{EventQueue, Serial, Tick};

pub(super) const NAMES: [[&str; 3]; 2] = [
    ["Wasser", "Erdöl", "Pflanzenöl"],
    ["Wasser", "Pech", "Gleitgel"],
];
pub(super) const CELL: f32 = 0.16;
pub(super) const SIZE: [usize; 3] = [25, 6, 14];
pub(super) const CUBE: f32 = 0.14;
pub(super) const OUTLET: Vec3 = Vec3::new(1.17, 0.0, 1.56);
pub(super) const START: f32 = 0.98;
const INITIAL: f32 = 0.11;
const DROP: f32 = 0.00055;
const DT: f32 = 1.0 / 60.0;
const DRY_TICKS: u64 = 75;
const PASS_TICKS: u64 = 150;
const GRAVITY: Vec3 = Vec3::new(3.2, 0.0, -9.27);

fn materials(group: usize) -> [Material; 3] {
    let make = |density, viscosity, friction_ratio| Material {
        density,
        viscosity,
        friction_ratio,
        adhesion: 0.004,
        ..Material::WATER
    };
    if group == 0 {
        [
            make(1000.0, 0.001, 0.76),
            make(860.0, 0.12, 0.56),
            make(920.0, 0.065, 0.15),
        ]
    } else {
        [
            make(1000.0, 0.001, 0.76),
            make(1100.0, 45.0, 0.88),
            make(1020.0, 0.65, 0.035),
        ]
    }
}

pub(super) struct Lane {
    pub(super) liquid: Liquid3,
    reservoir: Reservoir,
    world: World3,
    cube: BodyHandle<D3>,
    events: EventQueue<knorke_physics::Event<D3>>,
    pending: f32,
    dry_travel: f32,
    wet_travel: f32,
}

fn fresh_cube(world: &mut World3) -> BodyHandle<D3> {
    world
        .insert(
            &BodyDesc::dynamic(Shape3::cuboid(Vec3::new(CUBE, CUBE, CUBE)))
                .at(Vec3::new(START, 0.0, CUBE))
                .material(1400.0, 0.84, 0.0)
                .fixed_rotation(),
        )
        .unwrap()
}

impl Lane {
    fn new(material: Material) -> Self {
        let [nx, ny, nz] = SIZE;
        let mut walls = vec![false; nx * ny * nz];
        walls[..nx * ny].fill(true);
        let liquid = Liquid3::new(
            GridFrame::square(Vec2::new(0.0, -CELL * ny as f32 * 0.5), CELL),
            -CELL,
            SIZE,
            &walls,
            material,
            Options::default(),
        )
        .unwrap()
        .with_drop_capacity((INITIAL / DROP) as usize + 2);
        let mut world = World3::new(Settings::new(GRAVITY));
        let half = Vec3::new(nx as f32 * CELL * 0.5, ny as f32 * CELL * 0.5, 0.07);
        world
            .insert(
                &BodyDesc::fixed(Shape3::cuboid(half))
                    .at(Vec3::new(half.x, 0.0, -half.z))
                    .material(1.0, 0.84, 0.0),
            )
            .unwrap();
        let cube = fresh_cube(&mut world);
        Self {
            liquid,
            world,
            cube,
            reservoir: Reservoir::new(INITIAL, INITIAL).unwrap(),
            events: EventQueue::new(),
            pending: 0.0,
            dry_travel: 0.0,
            wet_travel: 0.0,
        }
    }

    fn advance(&mut self, tick: u64) {
        let cube = self.world.body(self.cube).unwrap();
        if (tick != 0 && tick.is_multiple_of(PASS_TICKS)) || cube.position().x >= 3.78 {
            self.world.remove(self.cube);
            self.cube = fresh_cube(&mut self.world);
        }
        if tick.is_multiple_of(9) {
            let mass = self.world.body(self.cube).unwrap().mass();
            self.world
                .apply_impulse(self.cube, Vec3::new(0.025 * mass, 0.0, 0.0), None)
                .unwrap();
        }
        if tick >= DRY_TICKS && self.reservoir.volume() > 0.0 {
            // Same hole and starting head. This discharge curve is illustrative:
            // sqrt(head) for the gravity term, with a smooth viscous restriction.
            let fullness = self.level();
            let damping = 1.0 + (self.liquid.material().viscosity / 0.045).sqrt();
            self.pending += DT * 0.032 * fullness.sqrt() / damping;
            if self.pending >= DROP {
                let emitted = self
                    .reservoir
                    .release_drop_into_volume(
                        &mut self.liquid,
                        Drop {
                            position: OUTLET,
                            velocity: Vec3::new(0.13, 0.0, -0.15),
                            volume: DROP,
                        },
                    )
                    .unwrap();
                self.pending -= emitted;
            }
        }
        self.world
            .step_with_liquid_volume(
                &mut self.liquid,
                Tick(tick),
                &Serial,
                &mut NoProbe,
                &mut self.events,
            )
            .unwrap();
        self.events.keep_ticks(Tick(tick), 2);
        let travel = self.cube_position().x - START;
        if tick < DRY_TICKS {
            self.dry_travel = det::max(self.dry_travel, travel);
        } else {
            self.wet_travel = det::max(self.wet_travel, travel);
        }
    }

    pub(super) fn level(&self) -> f32 {
        self.reservoir.volume() / INITIAL
    }

    pub(super) fn cube_position(&self) -> Vec3 {
        self.world.body(self.cube).unwrap().position()
    }
}

pub(super) struct Scene {
    pub(super) lanes: [Lane; 3],
    tick: u64,
}

impl Scene {
    pub(super) fn new(group: usize) -> Self {
        Self {
            lanes: materials(group).map(Lane::new),
            tick: 0,
        }
    }

    pub(super) fn advance(&mut self, ticks: u64) {
        for _ in 0..ticks {
            for lane in &mut self.lanes {
                lane.advance(self.tick);
            }
            self.tick += 1;
        }
    }

    /// Simulating in the ramp's frame keeps its contact plane aligned with the
    /// liquid voxels. Rotate the scene so the solver's gravity points down.
    pub(super) fn rotation() -> Quat {
        Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), det::atan2(GRAVITY.x, -GRAVITY.z))
    }

    pub(super) fn summary(&self) -> [(f32, f32, f32); 3] {
        self.lanes.each_ref().map(|lane| {
            (
                INITIAL - lane.reservoir.volume(),
                lane.dry_travel,
                lane.wet_travel,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_pushes_only_send_the_well_lubricated_cubes_down_the_ramp() {
        for group in 0..2 {
            let mut scene = Scene::new(group);
            scene.advance(620);
            let [water, intermediate, slippery] = scene.summary();
            for (_, dry, _) in [water, intermediate, slippery] {
                assert!(dry < 0.002, "dry motion: {dry}");
            }
            for lane in &scene.lanes {
                let volume = lane.liquid.volume() + f64::from(lane.reservoir.volume());
                assert!(
                    (volume - f64::from(INITIAL)).abs() < 1e-5,
                    "retained volume: {volume}"
                );
            }
            assert!(
                water.0 > intermediate.0 && water.0 > slippery.0,
                "{:?}",
                scene.summary()
            );
            assert!(
                water.2 < 0.25 && intermediate.2 < 0.25,
                "{:?}",
                scene.summary()
            );
            assert!(slippery.2 > 1.0, "{:?}", scene.summary());
        }
    }
}
