//! Behaviour, failure modes and replay for granular media.
use knorke_math::{Vec2, Vec3};
use knorke_observe::NoProbe;
use knorke_physics::{BodyDesc, D2, D3, Settings, Shape2, Shape3, World, grains::*};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_types::{EventQueue, Reader, Seed, Serial, SnapshotBuf, SnapshotError, Tick, restore};

const G: Vec3 = Vec3::new(0., 0., -9.81);
fn domain() -> Grains {
    Grains::new(
        0.05,
        Capacity {
            grains: 32,
            bonds: 64,
            bridges: 64,
        },
    )
    .unwrap()
}
fn advance(g: &mut Grains, t: u64) {
    g.step(Tick(t), 1. / 60., 4, G, &mut [], &mut NoProbe)
        .unwrap()
}

#[test]
fn floor_size_does_not_brake_balls() {
    fn roll(size: f32, reverse: bool) -> (f32, f32) {
        let mut a = World::<D3>::new(Settings::new(G));
        let mut b = World::<D2>::new(Settings::new(Vec2::new(0., -9.81)));
        let floor = BodyDesc::fixed(Shape3::cuboid(Vec3::new(size, size, 0.5)))
            .at(Vec3::new(0., 0., -0.5))
            .rolling_resistance(0.01);
        let ball = BodyDesc::dynamic(Shape3::sphere(0.5))
            .at(Vec3::new(0., 0., 0.5))
            .moving(Vec3::new(2., 0., 0.), Vec3::new(0., 4., 0.))
            .damping(0., 0.);
        if !reverse {
            a.insert(&floor).unwrap();
        }
        let i = a.insert(&ball).unwrap();
        if reverse {
            a.insert(&floor).unwrap();
        }
        b.insert(
            &BodyDesc::fixed(Shape2::cuboid(Vec2::new(size, 0.5)))
                .at(Vec2::new(0., -0.5))
                .rolling_resistance(0.01),
        )
        .unwrap();
        let j = b
            .insert(
                &BodyDesc::dynamic(Shape2::circle(0.5))
                    .at(Vec2::new(0., 0.5))
                    .moving(Vec2::new(2., 0.), -4.)
                    .damping(0., 0.),
            )
            .unwrap();
        let mut qa = EventQueue::default();
        let mut qb = EventQueue::default();
        for t in 0..60 {
            a.step(Tick(t), &Serial, &mut NoProbe, &mut qa);
            b.step(Tick(t), &Serial, &mut NoProbe, &mut qb);
        }
        (
            a.body(i).unwrap().linear_velocity().x,
            b.body(j).unwrap().linear_velocity().x,
        )
    }
    let small = roll(4., false);
    for v in [small, roll(40., true), roll(40., false)] {
        assert!(
            (v.0 - 1.93).abs() < 0.005 && (v.1 - 1.93).abs() < 0.005,
            "{v:?}"
        );
    }
}

#[test]
fn bridges_require_touch_and_release_when_stretched() {
    let mut g = domain();
    for x in [-0.052, 0.052] {
        g.add(Grain::new(Vec3::new(x, 0., 1.), Material::WET))
            .unwrap();
    }
    advance(&mut g, 0);
    assert_eq!(g.bridge_count(), 0);
    g.kick(0, Vec3::new(0.3, 0., 0.)).unwrap();
    advance(&mut g, 1);
    assert_eq!(g.bridge_count(), 1);
    g.kick(0, Vec3::new(-0.2, 0., 0.)).unwrap();
    advance(&mut g, 2);
    assert_eq!(g.bridge_count(), 1);
    g.kick(0, Vec3::new(-6., 0., 0.)).unwrap();
    advance(&mut g, 3);
    assert_eq!(g.bridge_count(), 0);
}
#[test]
fn separation_and_momentum_across_negative_cell_boundary() {
    let mut g = domain();
    for x in [-0.195, -0.105] {
        g.add(Grain::new(Vec3::new(x, 0., 1.), Material::SAND))
            .unwrap();
    }
    g.step(Tick(0), 0.01, 1, Vec3::ZERO, &mut [], &mut NoProbe)
        .unwrap();
    let p = g.particles();
    assert_eq!(g.stats().contacts, 1);
    assert!((p[0].position.distance(p[1].position) - 0.1).abs() < 1e-6);
    assert!((p[0].velocity + p[1].velocity).length() < 1e-5);
}
#[test]
fn collider_returns_equal_and_opposite_impulse() {
    let mut g = domain();
    g.add(Grain::new(Vec3::new(0., 0., 1.), Material::SAND))
        .unwrap();
    let mut tool = Tool::new(Shape3::sphere(0.1), Vec3::new(-0.16, 0., 1.));
    tool.to.x = -0.12;
    g.step(
        Tick(0),
        0.01,
        4,
        Vec3::ZERO,
        core::slice::from_mut(&mut tool),
        &mut NoProbe,
    )
    .unwrap();
    assert!(tool.impulse.x < 0.);
    assert!((tool.impulse + g.particles()[0].velocity).length() < 0.001);
}

#[test]
fn bad_input_and_overflow_are_visible() {
    let mut g = Grains::new(
        0.05,
        Capacity {
            grains: 3,
            bonds: 1,
            bridges: 0,
        },
    )
    .unwrap();
    assert!(
        g.add(Grain::new(Vec3::splat(f32::NAN), Material::SAND))
            .is_err()
    );
    for x in [0., 0.09, 0.19] {
        g.add(Grain::new(Vec3::new(x, 0., 1.), Material::WET))
            .unwrap();
    }
    assert!(g.add(g.particles()[0]).is_err());
    assert!(g.lattice(0, [3, 1, 1], Elastic::CLOTH).is_err());
    assert!(g.bonds().is_empty());
    assert!(g.link(1, 1, Elastic::GLASS).is_err());
    advance(&mut g, 0);
    assert!(g.stats().overflow > 0);
    let mut buf = SnapshotBuf::new();
    buf.save(&g);
    assert!(restore(&mut Reader::new(buf.bytes()), &mut domain()).is_err());
}

struct Run(Grains);
impl Run {
    fn scene() -> Self {
        let mut g = domain();
        for x in [0., 0.11, 0.22, 0.33] {
            g.add(Grain::new(Vec3::new(x, 0., 1.), Material::SAND))
                .unwrap();
        }
        g.lattice(0, [4, 1, 1], Elastic::GLASS).unwrap();
        for x in [0., 0.099] {
            g.add(Grain::new(Vec3::new(x, 1., 1.), Material::WET))
                .unwrap();
        }
        Self(g)
    }
}
impl Simulation for Run {
    type Command = Vec3;
    fn save(&self, b: &mut SnapshotBuf) {
        b.save(&self.0);
    }
    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.0)?;
        r.finish("grains")
    }
    fn step(&mut self, t: Tick, cmd: &[Vec3]) {
        for v in cmd {
            self.0.kick(3, *v).unwrap();
        }
        advance(&mut self.0, t.0);
    }
}
#[test]
fn replay_wet_pairs_and_permanent_breaks() {
    let mut sim = Run::scene();
    let mut rec = Recorder::start(
        &sim,
        Tick(0),
        ReplayHeader {
            app: "granular".into(),
            seed: Seed(9),
        },
        RecordOptions {
            checksum_every: 1,
            keyframe_every: 4,
            window: None,
        },
    );
    let mut events = 0;
    for i in 0..32 {
        let kick = [Vec3::new(4., 0., 0.)];
        rec.step(&mut sim, Tick(i), if i == 6 { &kick } else { &[] });
        events += sim.0.fractures().len();
        if i == 4 {
            assert_eq!(sim.0.bridge_count(), 1);
        }
    }
    assert_eq!(events, 1);
    assert_eq!(sim.0.components(&mut [0; 6]).unwrap(), 4);
    let log = rec.into_log();
    assert_eq!(verify(&mut Run::scene(), &log).unwrap().ticks, 32);
    let mut restored = Run::scene();
    seek(&mut restored, &log, Tick(7)).unwrap();
    assert_eq!(restored.0.fractures().len(), 1);
    for i in 7..32 {
        restored.step(Tick(i), &[]);
    }
    let mut a = SnapshotBuf::new();
    let mut b = SnapshotBuf::new();
    sim.save(&mut a);
    restored.save(&mut b);
    assert_eq!(a.bytes(), b.bytes());
}
