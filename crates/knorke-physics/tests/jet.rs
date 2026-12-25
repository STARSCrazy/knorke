//! Jets of water: how far they fly, how hard they push, what they leave; replay and snapshot.

use knorke_math::{Vec3, det};
use knorke_observe::NoProbe;
use knorke_physics::{
    BodyDesc, BodyHandle, D3, Fluid, Jet, Jets, QueryFilter, Settings, Shape3, Splash, World,
};
use knorke_replay::{RecordOptions, Recorder, ReplayHeader, Simulation, seek, verify};
use knorke_types::{EventQueue, Reader, Seed, Serial, SnapshotBuf, SnapshotError, Tick, restore};

const DT: f32 = 1.0 / 60.0;

struct Yard {
    world: World<D3>,
    jets: Jets,
    crate_: BodyHandle<D3>,
    splashes: Vec<Splash>,
    events: EventQueue<knorke_physics::Event<D3>>,
}

impl Yard {
    /// Ground, and a crate of 20 kg 6 m ahead.
    fn new(fluid: Fluid) -> Self {
        let mut world = World::<D3>::new(Settings::new(Vec3::new(0.0, 0.0, -9.81)));
        let ground = Shape3::cuboid(Vec3::new(200.0, 200.0, 0.5));
        let ground = BodyDesc::fixed(ground).at(Vec3::new(0.0, 0.0, -0.5));
        world.insert(&ground).unwrap();
        let shape = Shape3::cuboid(Vec3::new(0.3, 0.3, 0.3));
        let desc = BodyDesc::dynamic(shape)
            .at(Vec3::new(6.0, 0.0, 0.3))
            .material(20.0 / 0.216, 0.5, 0.0);
        let crate_ = world.insert(&desc).unwrap();
        Self {
            world,
            jets: Jets::new(fluid),
            crate_,
            splashes: Vec::new(),
            events: EventQueue::default(),
        }
    }
}

/// How steeply it is shot, sideways, and with what; `None` = the tap is shut.
type Shot = Option<(Vec3, Jet)>;

fn shot(jet: Jet, x: f32, y: f32, z: f32) -> Shot {
    let v = Vec3::new(x, y, z);
    Some((v * (1.0 / v.length()), jet))
}

impl Yard {
    fn tick(&mut self, tick: Tick, shot: Shot) {
        if let Some((along, jet)) = shot {
            let from = Vec3::new(0.0, 0.0, 1.2);
            (self.jets).shoot(&jet, from, along, Vec3::ZERO, DT, tick);
        }
        let all = QueryFilter::all();
        (self.jets).step(&mut self.world, &all, DT, &mut self.splashes);
        self.world
            .step(tick, &Serial, &mut NoProbe, &mut self.events);
        self.events.clear();
    }

    fn crate_at(&self) -> Vec3 {
        self.world.body(self.crate_).unwrap().position()
    }
}

#[test]
fn each_jet_flies_as_far_as_the_real_one() {
    let far = |jet: Jet| {
        let mut best = 0.0_f32;
        for up in [0.4, 0.6, 0.8, 1.0] {
            let mut y = Yard::new(Fluid::WATER);
            for t in 0..400 {
                // past the crate
                y.tick(Tick(t), (t < 30).then(|| shot(jet, 0.5, 1.0, up).unwrap()));
                for s in &y.splashes {
                    best = det::max(best, (s.at.x * s.at.x + s.at.y * s.at.y).sqrt());
                }
            }
        }
        println!("{best} m, {} mm", jet.width() * 1000.0);
        best
    };
    assert!((2.0..5.0).contains(&far(Jet::PISTOL)));
    assert!((14.0..18.0).contains(&far(Jet::SOAKER)));
    assert!((6.0..10.0).contains(&far(Jet::GARDEN)));
    assert!((35.0..50.0).contains(&far(Jet::FIRE)));
    assert!((58.0..72.0).contains(&far(Jet::CANNON)));
}

#[test]
fn strong_jets_push_the_crate_and_weak_ones_do_not() {
    let pushed = |jet: Jet| {
        let mut y = Yard::new(Fluid::WATER);
        for t in 0..120 {
            let to = y.crate_at() - Vec3::new(0.0, 0.0, 1.2);
            y.tick(Tick(t), shot(jet, to.x, to.y, to.z));
        }
        println!("{}", y.crate_at().x - 6.0);
        y.crate_at().x - 6.0
    };
    assert!(pushed(Jet::PISTOL).abs() < 0.01 && pushed(Jet::GARDEN).abs() < 0.02);
    let (fire, cannon) = (pushed(Jet::FIRE), pushed(Jet::CANNON));
    assert!(fire > 0.5 && cannon > 2.0 * fire, "{fire} {cannon}");
}

#[test]
fn the_recoil_is_that_of_the_fire_hose() {
    let mut jets = Jets::new(Fluid::WATER);
    let ahead = Vec3::new(1.0, 0.0, 0.0);
    let back = jets.shoot(&Jet::FIRE, Vec3::ZERO, ahead, Vec3::ZERO, DT, Tick(0));
    assert!((-back.x / DT - 303.0).abs() < 3.0, "{back:?}");
}

#[test]
fn puddles_keep_the_water_spread_and_dry() {
    let after = |fluid: Fluid, ticks: u64| {
        let mut y = Yard::new(fluid);
        for t in 0..ticks {
            y.tick(
                Tick(t),
                shot(Jet::GARDEN, 0.0, 1.0, -0.5).filter(|_| t < 300),
            );
        }
        let all = y.jets.puddles();
        let water: f32 = all.iter().map(|p| p.volume).sum();
        (water, all.iter().map(|p| p.radius).fold(0.0, det::max))
    };
    let (water, wide) = after(Fluid::WATER, 330);
    println!("{water} {wide}");
    // 1.5 litres came out
    assert!((1.3e-3..1.5e-3).contains(&water) && (0.3..0.42).contains(&wide));
    let (slime, narrow) = after(Fluid::SLIME, 330);
    println!("{slime} {narrow}");
    assert!(slime > 1.3e-3 && narrow < 0.8 * wide, "{narrow} {wide}");
    assert_eq!(after(Fluid::WATER, 60 * 200).0, 0.0);
}

#[test]
fn slime_flies_in_one_piece_and_creeps_down_a_wall_to_the_ground() {
    let mut y = Yard::new(Fluid::SLIME);
    let wall = Shape3::cuboid(Vec3::new(0.2, 3.0, 2.0));
    let wall = BodyDesc::fixed(wall).at(Vec3::new(3.2, 0.0, 2.0));
    y.world.insert(&wall).unwrap();
    let mut low = Vec::new();
    for t in 0..60 * 60 {
        y.tick(
            Tick(t),
            shot(Jet::GARDEN, 1.0, 0.0, 0.1).filter(|_| t < 180),
        );
        assert!(y.jets.slugs().iter().all(|s| s.broken() < 0.05));
        if t % 600 == 179 {
            let sticks = (y.jets.puddles().iter()).filter(|p| p.normal.z < 0.5);
            low.push(sticks.map(|p| p.at.z + p.run.z).fold(9.0, det::min));
        }
    }
    println!("{low:?} {:?}", y.jets.puddles());
    assert!(low[0] > 0.6, "it sticks at first");
    assert!(low[1] < low[0] - 0.1 && low[3] < low[1], "it creeps");
    let all = y.jets.puddles();
    let lies: f32 = (all.iter())
        .filter(|p| p.normal.z > 0.9)
        .map(|p| p.volume)
        .sum();
    let sum: f32 = all.iter().map(|p| p.volume).sum();
    // of 0.9 litres; so thin and wide, 0.3 have dried in a minute
    assert!(
        (6.0e-4..7.0e-4).contains(&sum) && lies > 3.0e-5,
        "{sum} {lies}"
    );
}

#[test]
fn a_puddle_runs_over_the_edge_of_what_it_lies_on() {
    let mut y = Yard::new(Fluid::SLIME);
    let table = Shape3::cuboid(Vec3::new(0.2, 0.2, 0.25));
    let table = BodyDesc::fixed(table).at(Vec3::new(0.0, 5.0, 0.25));
    y.world.insert(&table).unwrap();
    let up = Vec3::new(0.0, 0.0, 1.0);
    y.jets.pour(Vec3::new(0.0, 5.0, 0.5), up, 4.0e-3);
    (0..900).for_each(|t| y.tick(Tick(t), None));
    let all = y.jets.puddles();
    println!("{all:?}");
    assert!(all.iter().all(|p| p.at.z < 0.1 || p.radius < 0.3));
    let sum: f32 = all.iter().map(|p| p.volume).sum();
    let low = all.iter().filter(|p| p.at.z < 0.1).map(|p| p.volume);
    assert!(sum > 3.6e-3 && low.sum::<f32>() > 1.5e-3, "{sum}");
}

#[test]
fn a_crate_slides_far_on_slime_and_water_washes_it_away() {
    let slides = |fluid: Option<Fluid>, washed: bool| {
        let mut y = Yard::new(fluid.unwrap_or(Fluid::WATER));
        let up = Vec3::new(0.0, 0.0, 1.0);
        if fluid.is_some() {
            for k in 0..12 {
                let at = Vec3::new(6.0 + 0.5 * k as f32, 0.0, 0.0);
                y.jets.pour(at, up, 8.0e-3);
            }
        }
        let mut jets = [y.jets.clone()];
        for t in 0..400 {
            if t == 200 {
                if washed {
                    (0..12)
                        .for_each(|k| jets[0].wash(Vec3::new(6.0 + 0.5 * k as f32, 0.0, 0.0), 0.1));
                }
                let push = Vec3::new(20.0 * 2.0, 0.0, 0.0);
                y.world.apply_impulse(y.crate_, push, None).unwrap();
            }
            let all = QueryFilter::all();
            jets[0].step(&mut y.world, &all, DT, &mut y.splashes);
            (y.world)
                .step_with_puddles(
                    &mut [],
                    &jets,
                    Tick(t),
                    &Serial,
                    &mut NoProbe,
                    &mut y.events,
                )
                .unwrap();
            y.events.clear();
        }
        y.crate_at().x - 6.0
    };
    let dry = slides(None, false);
    let [water, slime] = [Fluid::WATER, Fluid::SLIME].map(|f| slides(Some(f), false));
    let washed = slides(Some(Fluid::SLIME), true);
    println!("dry {dry}, water {water}, slime {slime}, washed {washed}");
    assert!(slime > 4.0 * dry && water > 1.1 * dry && (washed - dry).abs() < 0.02);
}

impl Simulation for Yard {
    type Command = u8;

    fn step(&mut self, tick: Tick, commands: &[u8]) {
        let shot = match commands {
            [1] => shot(Jet::FIRE, 1.0, 0.0, -0.1),
            [2] => shot(Jet::GARDEN, 1.0, 0.4, 0.2),
            _ => None,
        };
        self.tick(tick, shot);
    }

    fn save(&self, out: &mut SnapshotBuf) {
        out.save(&self.world);
        out.save(&self.jets);
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), SnapshotError> {
        let mut r = Reader::new(bytes);
        restore(&mut r, &mut self.world)?;
        restore(&mut r, &mut self.jets)?;
        r.finish("test.jets")
    }
}

#[test]
fn a_replay_repeats_every_drop() {
    let mut sim = Yard::new(Fluid::WATER);
    let header = ReplayHeader {
        app: "jets".into(),
        seed: Seed(0),
    };
    let options = RecordOptions {
        checksum_every: 1,
        keyframe_every: 37,
        window: None,
    };
    let mut recorder = Recorder::start(&sim, Tick(0), header, options);
    for t in 0..240 {
        let wish = [1u8, 0, 2, 0][t as usize / 45 % 4];
        recorder.step(&mut sim, Tick(t), &[wish]);
    }
    let log = recorder.into_log();
    assert!(!sim.jets.puddles().is_empty());
    let report = verify(&mut Yard::new(Fluid::WATER), &log).unwrap();
    assert_eq!(report.ticks, 240);
    let mut back = Yard::new(Fluid::WATER);
    seek(&mut back, &log, Tick(240)).unwrap();
    assert_eq!(back.jets.slugs(), sim.jets.slugs());
    assert_eq!(back.jets.puddles(), sim.jets.puddles());
}

/// How long a step takes with the cannon at full reach among many bodies; run by hand with
/// `--release -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
#[allow(clippy::disallowed_methods, reason = "it reads the clock")]
fn how_long_a_step_takes() {
    let mut y = Yard::new(Fluid::WATER);
    for i in 0..200 {
        let at = Vec3::new(3.0 + (i % 20) as f32, 60.0 + (i / 20) as f32, 0.2);
        let desc = BodyDesc::dynamic(Shape3::cuboid(Vec3::new(0.2, 0.2, 0.2))).at(at);
        y.world.insert(&desc).unwrap();
    }
    let along = shot(Jet::CANNON, 0.5, 1.0, 0.8).unwrap().0;
    let all = QueryFilter::all();
    let mut times = Vec::new();
    for t in 0..600 {
        let from = Vec3::new(0.0, 0.0, 1.2);
        (y.jets).shoot(&Jet::CANNON, from, along, Vec3::ZERO, DT, Tick(t));
        let start = std::time::Instant::now();
        y.jets.step(&mut y.world, &all, DT, &mut y.splashes);
        times.push(start.elapsed().as_micros());
    }
    times[300..].sort_unstable();
    println!("{} slugs, median {} us", y.jets.slugs().len(), times[450]);
}
