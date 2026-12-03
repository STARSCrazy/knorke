//! Replay, snapshot and determinism (ADR 0010, 0011): a pile of mixed bodies is dropped,
//! thrown, grabbed, hung on a rope and blown up by commands, a sensor watches the middle;
//! record → verify → seek reproduces it byte for byte, a
//! snapshot taken mid-stack continues identically (warm-start cache included), the thread
//! count changes nothing, and the invariants stay silent.

use knorke_exec::Rayon;
use knorke_math::{Quat, Rot2, Vec2, Vec3};
use knorke_observe::{CallbackSink, Invariants, NoProbe};
use knorke_physics::invariants::{
    DEEP_PENETRATION, NOT_FINITE, TOO_FAST, check_finite, check_penetration, check_speed,
};
use knorke_physics::{
    Axis3, BodyDesc, BodyHandle, Command, D2, D3, Dim, Event, Explosion, JointDesc, JointHandle,
    PressureWave, Settings, Shape2, Shape3, Wind, World, World2, World3,
};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_types::Handle;
use knorke_types::{
    Diagnostic, EventQueue, Parallel, Reader, Seed, Serial, Snapshot, SnapshotBuf, SnapshotError,
    SnapshotValue, Tick, Writer, restore, splitmix64, unit_f32,
};

/// Commands per tick from a seed: drops early, throws and explosions later.
trait Scenario: Dim {
    fn ground(w: &mut World<Self>);
    fn commands(t: u64, out: &mut Vec<Command<Self>>);
}

/// The handle of slot `index` in its first generation (bodies and joints created in a fixed
/// order by the scenario).
fn first<T: ?Sized>(index: u32) -> Handle<T> {
    Handle::from_bits((1 << 32) | u64::from(index)).unwrap()
}

/// Grab, carry and drop body `held`, hang body `hung` on a rope at `pivot`.
fn joint_commands<D: Dim>(
    t: u64,
    held: BodyHandle<D>,
    hung: BodyHandle<D>,
    point: impl Fn(f32, f32) -> D::Vector,
    out: &mut Vec<Command<D>>,
) {
    let grab: JointHandle<D> = first(0);
    match t {
        150 => out.push(Command::InsertJoint(JointDesc::grab(
            held,
            point(-3.0, 7.0),
            point(-3.0, 7.0),
            200.0,
        ))),
        151..=200 => out.push(Command::SetGrabTarget {
            joint: grab,
            target: point(-3.0 + 0.08 * (t - 150) as f32, 7.0),
        }),
        210 => out.push(Command::RemoveJoint(grab)),
        _ => {}
    }
    if t == 160 {
        out.push(Command::InsertJoint(JointDesc::rope(
            hung,
            None,
            point(2.0, 6.0),
            point(2.0, 9.0),
            3.0,
        )));
    }
}

fn rnd(t: u64, k: u64) -> f32 {
    unit_f32(splitmix64(Seed(7).derive(t).0 ^ k))
}

impl Scenario for D2 {
    fn ground(w: &mut World2) {
        w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(20.0, 0.5))).at(Vec2::new(0.0, -0.5)))
            .unwrap();
        for x in [-8.0, 8.0] {
            w.insert(&BodyDesc::fixed(Shape2::cuboid(Vec2::new(0.5, 6.0))).at(Vec2::new(x, 6.0)))
                .unwrap();
        }
        w.insert(
            &BodyDesc::fixed(Shape2::cuboid(Vec2::new(3.0, 0.5)))
                .at(Vec2::new(0.0, 3.0))
                .sensor(),
        )
        .unwrap();
    }
    fn commands(t: u64, out: &mut Vec<Command<D2>>) {
        // Slots 0..=3 are static; the first dropped bodies are 4 and 5.
        joint_commands(t, first(4), first(5), Vec2::new, out);
        if t < 120 && t.is_multiple_of(4) {
            let shape = match t / 4 % 3 {
                0 => Shape2::cuboid(Vec2::new(0.25 + 0.2 * rnd(t, 1), 0.25 + 0.2 * rnd(t, 2))),
                1 => Shape2::circle(0.2 + 0.25 * rnd(t, 3)),
                _ => Shape2::capsule(0.3, 0.2),
            };
            out.push(Command::Insert(
                BodyDesc::dynamic(shape)
                    // Ten columns: the previous body of a column has fallen > 2 m since.
                    .at(Vec2::new(
                        -6.3 + 1.4 * (t / 4 % 10) as f32 + 0.1 * rnd(t, 4),
                        9.0,
                    ))
                    .rotated(Rot2::from_angle(6.0 * rnd(t, 6)))
                    .material(1.0, 0.6, 0.2 * rnd(t, 7))
                    .rolling_resistance(0.05),
            ));
        }
        if t == 200 {
            out.push(Command::Insert(
                BodyDesc::dynamic(Shape2::circle(0.15))
                    .at(Vec2::new(-7.0, 3.0))
                    .moving(Vec2::new(25.0, 6.0), 0.0)
                    .material(3.0, 0.4, 0.3),
            ));
        }
        if t == 260 {
            out.push(Command::Explode(Explosion::new(
                Vec2::new(0.0, 0.5),
                5.0,
                3.0,
            )));
        }
    }
}

impl Scenario for D3 {
    fn ground(w: &mut World3) {
        w.insert(
            &BodyDesc::fixed(Shape3::cuboid(Vec3::new(20.0, 20.0, 0.5)))
                .at(Vec3::new(0.0, 0.0, -0.5)),
        )
        .unwrap();
        for (x, y, hx, hy) in [
            (-10.0, 0.0, 0.5, 10.0),
            (10.0, 0.0, 0.5, 10.0),
            (0.0, -10.0, 10.0, 0.5),
            (0.0, 10.0, 10.0, 0.5),
        ] {
            w.insert(
                &BodyDesc::fixed(Shape3::cuboid(Vec3::new(hx, hy, 2.0))).at(Vec3::new(x, y, 2.0)),
            )
            .unwrap();
        }
        w.insert(
            &BodyDesc::fixed(Shape3::cuboid(Vec3::new(2.0, 2.0, 0.5)))
                .at(Vec3::new(0.0, 0.0, 2.0))
                .sensor(),
        )
        .unwrap();
    }
    fn commands(t: u64, out: &mut Vec<Command<D3>>) {
        // Slots 0..=5 are static; the first dropped bodies are 6 and 7.
        joint_commands(t, first(6), first(7), |x, z| Vec3::new(x, 0.0, z), out);
        if t < 120 && t.is_multiple_of(4) {
            let shape = match t / 4 % 3 {
                0 => Shape3::cuboid(Vec3::new(
                    0.2 + 0.15 * rnd(t, 1),
                    0.2 + 0.15 * rnd(t, 2),
                    0.25,
                )),
                1 => Shape3::sphere(0.2 + 0.2 * rnd(t, 3)),
                _ => Shape3::capsule(Axis3::Y, 0.3, 0.2),
            };
            let axis = Vec3::new(rnd(t, 8) - 0.5, rnd(t, 9) - 0.5, 0.5).normalize_or_zero();
            out.push(Command::Insert(
                BodyDesc::dynamic(shape)
                    // A 4 × 3 grid of columns, 1.5 apart.
                    .at(Vec3::new(
                        -2.25 + 1.5 * (t / 4 % 4) as f32 + 0.1 * rnd(t, 4),
                        -1.5 + 1.5 * (t / 16 % 3) as f32 + 0.1 * rnd(t, 5),
                        6.0,
                    ))
                    .rotated(Quat::from_axis_angle(axis, 3.0 * rnd(t, 7)))
                    .rolling_resistance(0.05),
            ));
        }
        if t == 200 {
            out.push(Command::Insert(
                BodyDesc::dynamic(Shape3::sphere(0.15))
                    .at(Vec3::new(-8.0, 0.0, 1.0))
                    .moving(Vec3::new(20.0, 0.0, 3.0), Vec3::ZERO)
                    .material(3.0, 0.4, 0.3),
            ));
        }
        if t == 260 {
            out.push(Command::Explode(
                // ≈ 10 m/s for a 0.1 kg capsule next to the blast. Much harder blasts make
                // light bodies pass each other within one tick (ADR 0033, consequences).
                Explosion::new(Vec3::new(0.0, 0.0, 0.2), 4.0, 1.0),
            ));
        }
        if (335..350).contains(&t) {
            out.push(Command::ApplyWind {
                wind: Wind::uniform(Vec3::new(2.0, 0.0, 0.0)),
                seconds: Settings::<D3>::new(Vec3::ZERO).dt,
            });
        }
        if t == 355 {
            out.push(Command::ExplodePressure(
                Explosion::new(Vec3::new(0.0, 0.0, 0.2), 4.0, 0.5).occluded(),
            ));
        }
    }
}

/// The world plus the event queue it writes into (both are simulation state).
struct Sim<D: Scenario, P: Parallel> {
    world: World<D>,
    events: EventQueue<Event<D>>,
    par: P,
}

impl<D: Scenario, P: Parallel> Sim<D, P> {
    fn new(par: P) -> Self {
        let mut world = World::new(Settings::new(gravity::<D>()));
        D::ground(&mut world);
        Self {
            world,
            events: EventQueue::default(),
            par,
        }
    }
}

fn gravity<D: Dim>() -> D::Vector {
    // Down is -y in 2D, -z in 3D: build it from the snapshot form, which both share.
    let mut bytes = Vec::new();
    let mut w = Writer::new(&mut bytes);
    if D::SECTION.ends_with("2d") {
        w.put(&Vec2::new(0.0, -10.0));
    } else {
        w.put(&Vec3::new(0.0, 0.0, -10.0));
    }
    Reader::new(&bytes).get().unwrap()
}

struct Events<'a, D: Dim>(&'a mut EventQueue<Event<D>>);
const EVENTS: &str = "test.physics.events";

impl<D: Scenario, P: Parallel> Simulation for Sim<D, P> {
    type Command = Command<D>;

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.world);
        out.write_section(EVENTS, 1, |w| w.put(&self.events));
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.world)?;
        let (_, mut s) = r.section(EVENTS)?;
        Events(&mut self.events).0.get_into(&mut s)?;
        s.finish(EVENTS)?;
        r.finish("test.physics")
    }

    fn step(&mut self, tick: Tick, commands: &[Command<D>]) {
        let mut sink = CallbackSink(|d: Diagnostic| panic!("command failed: {d:?}"));
        self.world.apply_all(commands, &mut sink);
        self.world
            .step(tick, &self.par, &mut NoProbe, &mut self.events);
        self.events.keep_ticks(tick, 30);
    }
}

fn bytes<D: Scenario, P: Parallel>(s: &Sim<D, P>) -> Vec<u8> {
    let mut b = SnapshotBuf::new();
    s.save(&mut b);
    b.bytes().to_vec()
}

#[test]
fn pressure_wave_replay_verifies_and_seeks() {
    let mut sim = Sim::<D3, Serial>::new(Serial);
    let mut recorder = Recorder::start(
        &sim,
        Tick(0),
        ReplayHeader {
            app: "pressure wave".into(),
            seed: Seed(7),
        },
        RecordOptions {
            checksum_every: 1,
            keyframe_every: 2,
            window: None,
        },
    );
    recorder.step(
        &mut sim,
        Tick(0),
        &[Command::Insert(
            BodyDesc::dynamic(Shape3::sphere(0.5)).at(Vec3::new(2.0, 0.0, 3.0)),
        )],
    );
    let command = Command::ApplyPressureWave {
        wave: PressureWave {
            pulse: Explosion::new(Vec3::new(0.0, 0.0, 3.0), 4.0, 1.0).occluded(),
            speed: 120.0,
        },
        previous_age: 0.0,
        age: Settings::<D3>::new(Vec3::ZERO).dt,
    };
    recorder.step(&mut sim, Tick(1), &[command]);
    let log = recorder.into_log();
    assert_eq!(
        verify(&mut Sim::<D3, Serial>::new(Serial), &log)
            .unwrap()
            .ticks,
        2
    );
    let mut restored = Sim::<D3, Serial>::new(Serial);
    seek(&mut restored, &log, Tick(2)).unwrap();
    assert_eq!(bytes(&sim), bytes(&restored));
}

const TICKS: u64 = 360;

fn record<D: Scenario>() -> (Sim<D, Serial>, knorke_replay::ReplayLog<Command<D>>) {
    let mut sim = Sim::<D, Serial>::new(Serial);
    let mut rec = Recorder::start(
        &sim,
        Tick(0),
        ReplayHeader {
            app: "knorke-physics replay".into(),
            seed: Seed(7),
        },
        RecordOptions {
            checksum_every: 1,
            keyframe_every: 37,
            window: None,
        },
    );
    let mut cmds = Vec::new();
    for t in 0..TICKS {
        cmds.clear();
        D::commands(t, &mut cmds);
        rec.step(&mut sim, Tick(t), &cmds);
    }
    (sim, rec.into_log())
}

fn direct<D: Scenario, P: Parallel>(par: P, ticks: u64) -> Sim<D, P> {
    let mut sim = Sim::<D, P>::new(par);
    let mut cmds = Vec::new();
    for t in 0..ticks {
        cmds.clear();
        D::commands(t, &mut cmds);
        sim.step(Tick(t), &cmds);
    }
    sim
}

fn replay_verifies_and_seeks<D: Scenario>() {
    let (end, log) = record::<D>();
    assert!(end.world.len() > 30, "the scene should have filled up");
    assert_eq!(
        end.world.joints().count(),
        1,
        "the rope stays, the grab was let go"
    );
    let report = verify(&mut Sim::<D, Serial>::new(Serial), &log).unwrap();
    assert_eq!(report.ticks as u64, TICKS);
    for target in [0u64, 1, 37, 100, 201, 261, 359, TICKS] {
        let mut sought = Sim::<D, Serial>::new(Serial);
        seek(&mut sought, &log, Tick(target)).unwrap();
        assert_eq!(
            bytes(&sought),
            bytes(&direct::<D, _>(Serial, target)),
            "tick {target}"
        );
    }
}

#[test]
fn replay_2d() {
    replay_verifies_and_seeks::<D2>();
}

#[test]
fn replay_3d() {
    replay_verifies_and_seeks::<D3>();
}

fn thread_count_changes_nothing<D: Scenario>() {
    let serial = bytes(&direct::<D, _>(Serial, TICKS));
    let pool = Rayon::with_threads(3).unwrap();
    let threaded = pool.install(|| bytes(&direct::<D, _>(&pool, TICKS)));
    assert_eq!(serial, threaded);
}

#[test]
fn threads_2d() {
    thread_count_changes_nothing::<D2>();
}

#[test]
fn threads_3d() {
    thread_count_changes_nothing::<D3>();
}

fn invariants_hold<D: Scenario>() {
    let mut inv: Invariants<World<D>> = Invariants::new();
    inv.add(NOT_FINITE, 1, |w, _, v| check_finite(w, v))
        .add(DEEP_PENETRATION, 1, |w, _, v| check_penetration(w, 0.1, v))
        .add(TOO_FAST, 1, |w, _, v| check_speed(w, v));
    let mut sim = Sim::<D, Serial>::new(Serial);
    let mut found: Vec<Diagnostic> = Vec::new();
    let mut cmds = Vec::new();
    for t in 0..TICKS {
        cmds.clear();
        D::commands(t, &mut cmds);
        sim.step(Tick(t), &cmds);
        inv.run(&sim.world, Tick(t), &mut found);
    }
    assert!(found.is_empty(), "{found:?}");
    // At the end the pile has settled again.
    let mut sim2 = sim;
    for t in TICKS..TICKS + 600 {
        sim2.step(Tick(t), &[]);
    }
    assert!(
        sim2.world.awake_count() <= 2,
        "{} bodies still awake",
        sim2.world.awake_count()
    );
}

#[test]
fn invariants_2d() {
    invariants_hold::<D2>();
}

#[test]
fn invariants_3d() {
    invariants_hold::<D3>();
}

#[test]
fn restore_rejects_broken_contacts() {
    let sim = direct::<D2, _>(Serial, 150);
    let mut buf = SnapshotBuf::new();
    buf.save(&sim.world);
    // Flip the first contact's body indices so a >= b.
    let info = &buf.sections()[0];
    let bytes = buf.bytes()[info.payload.clone()].to_vec();
    let mut r = Reader::new(&bytes);
    let _settings: Settings<D2> = r.get().unwrap();
    let mut slots_reader = r.clone();
    let _bodies: knorke_types::Slots<knorke_physics::Body<D2>> = slots_reader.get().unwrap();
    let _joints: knorke_types::Slots<knorke_physics::Joint<D2>> = slots_reader.get().unwrap();
    let contacts_at = bytes.len() - slots_reader.remaining();
    let mut broken = bytes.clone();
    // Contact list: u32 len, then a: u32, b: u32.
    let a_at = contacts_at + 4;
    let (a, b) = (
        broken[a_at..a_at + 4].to_vec(),
        broken[a_at + 4..a_at + 8].to_vec(),
    );
    broken[a_at..a_at + 4].copy_from_slice(&b);
    broken[a_at + 4..a_at + 8].copy_from_slice(&a);
    let mut w = World2::new(Settings::new(Vec2::ZERO));
    let err = w.restore(1, &mut Reader::new(&broken)).unwrap_err();
    assert!(matches!(err, SnapshotError::Invalid(m) if m.starts_with("knorke.physics")));
    // The intact copy restores.
    let mut w = World2::new(Settings::new(Vec2::ZERO));
    w.restore(1, &mut Reader::new(&bytes)).unwrap();
    assert_eq!(w.len(), sim.world.len());
}
