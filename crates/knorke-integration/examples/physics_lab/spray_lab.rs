//! Identical fluid parcels driven by pressure or rigid-body impact.

use knorke_math::{At, GridFrame3, IVec3, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::liquid::{JetPulse, Liquid, Material, Nozzle, Options};
use knorke_physics::{Body, BodyDesc, BodyHandle, D3, Settings, Shape3, World};
use knorke_types::{EventQueue, Serial, Tick};

pub(super) const CELL: f32 = 0.18;
pub(super) const SIZE: [usize; 3] = [25, 6, 16];
pub(super) const NOZZLE: Vec3 = Vec3::new(0.42, 0.0, 0.83);
pub(super) const BALL_RADIUS: f32 = 0.22;
const DT: f32 = 1.0 / 60.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Pressure,
    Impact,
    Timed,
}

impl Mode {
    pub(super) fn has_outlet(self) -> bool {
        self != Self::Impact
    }
    pub(super) fn viscous(self, index: usize) -> bool {
        index == if self == Self::Impact { 1 } else { 2 }
    }
}

pub(super) struct Lane {
    pub(super) liquid: Liquid,
    world: World,
    events: EventQueue<knorke_physics::Event<D3>>,
    nozzle: Option<Nozzle>,
    ball: Option<BodyHandle<D3>>,
}

impl Lane {
    fn new(mode: Mode, index: usize) -> Self {
        let [w, h, d] = SIZE;
        let mut walls = vec![false; w * h * d];
        walls[..w * h].fill(true);
        if mode == Mode::Pressure {
            for z in 1..8 {
                for y in 0..h {
                    walls[(z * h + y) * w + w - 2] = true;
                }
            }
        }
        let gravity = if mode == Mode::Impact && index == 2 {
            1.62
        } else {
            9.81
        };
        let viscous = mode.viscous(index);
        let material = if viscous {
            Material {
                viscosity: 2.4,
                ..Material::WATER
            }
        } else {
            Material::WATER
        };
        let mut liquid = Liquid::new(
            GridFrame3::cube(Vec3::new(0.0, -CELL * h as f32 * 0.5, -CELL), CELL),
            SIZE,
            &walls,
            material,
            Options {
                parcel_substeps: 10,
                ..Options::default()
            },
        )
        .unwrap()
        .with_inertial_flow()
        .with_parcel_capacity(256);
        if mode == Mode::Impact {
            for x in 0..w {
                for y in 0..h {
                    liquid
                        .pour(
                            At::new(IVec3::new(x as i32, y as i32, 1)),
                            0.55 * CELL * CELL * CELL,
                        )
                        .unwrap();
                }
            }
        }
        let mut world = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, -gravity)));
        world
            .insert(
                &BodyDesc::fixed(Shape3::cuboid(Vec3::new(2.25, 0.54, 0.07)))
                    .at(Vec3::new(2.25, 0.0, -0.07))
                    .material(1.0, 0.55, 0.08),
            )
            .unwrap();
        let nozzle = (mode == Mode::Pressure).then_some(if index == 0 {
            Nozzle {
                diameter: 0.038,
                length: 0.065,
                pressure: 13_000.0,
                spread: 0.10,
            }
        } else {
            Nozzle {
                diameter: 0.092,
                length: 0.24,
                pressure: 52_000.0,
                spread: 0.15,
            }
        });
        Self {
            liquid,
            world,
            events: EventQueue::new(),
            nozzle,
            ball: None,
        }
    }

    fn advance(&mut self, tick: u64, mode: Mode, index: usize) {
        if let Some(nozzle) = self.nozzle {
            if (24..176).contains(&tick) {
                self.liquid
                    .spray(
                        nozzle,
                        At::new(NOZZLE),
                        Vec3::new(1.0, 0.0, 0.10),
                        DT,
                        0.01,
                        Tick(tick),
                    )
                    .unwrap();
            }
        } else if mode == Mode::Impact && tick == 30 {
            self.ball = Some(
                self.world
                    .insert(
                        &BodyDesc::dynamic(Shape3::sphere(BALL_RADIUS))
                            .at(Vec3::new(2.15, 0.0, 1.30))
                            .moving(Vec3::new(0.0, 0.0, -1.7), Vec3::ZERO)
                            .material(1650.0, 0.4, 0.08),
                    )
                    .unwrap(),
            );
        } else if mode == Mode::Timed && (24..134).contains(&tick) {
            let pulse = match index {
                0 if (tick - 24).is_multiple_of(22) => Some(JetPulse {
                    volume: 0.003,
                    speed: 4.9,
                    spread: 0.19,
                    parcels: 6,
                }),
                0 => None,
                1 => Some(JetPulse {
                    volume: 0.0011 * DT,
                    speed: 2.4,
                    spread: 0.04,
                    parcels: 1,
                }),
                _ => Some(JetPulse {
                    volume: 0.0032 * DT,
                    speed: 1.55,
                    spread: 0.015,
                    parcels: 1,
                }),
            };
            if let Some(pulse) = pulse {
                self.liquid
                    .emit_jet(
                        pulse,
                        At::new(NOZZLE),
                        Vec3::new(1.0, 0.0, -0.035),
                        Tick(tick),
                    )
                    .unwrap();
            }
        }
        self.world
            .step_with_liquid(
                &mut self.liquid,
                Tick(tick),
                &Serial,
                &mut NoProbe,
                &mut self.events,
            )
            .unwrap();
        self.events.keep_ticks(Tick(tick), 2);
    }

    pub(super) fn ball(&self) -> Option<Vec3> {
        self.ball
            .and_then(|id| self.world.body(id))
            .map(Body::position)
    }
}

pub(super) struct Scene {
    pub(super) lanes: [Lane; 3],
    pub(super) mode: Mode,
    tick: u64,
}

impl Scene {
    pub(super) fn new(mode: Mode) -> Self {
        Self {
            lanes: core::array::from_fn(|i| Lane::new(mode, i)),
            mode,
            tick: 0,
        }
    }

    pub(super) fn advance(&mut self, ticks: u64) {
        for _ in 0..ticks {
            for (index, lane) in self.lanes.iter_mut().enumerate() {
                lane.advance(self.tick, self.mode, index);
            }
            self.tick += 1;
        }
    }
}
