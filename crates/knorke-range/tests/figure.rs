//! The body of the figure in the playground, without a window: its hands and feet are where they
//! should be.

use knorke_animation::{Block, Goal, Limbs, Mood, Skeleton};
use knorke_figure::body::{Actor, Bra, Figure, Moment};
use knorke_figure::model::Model;
use knorke_figure::motions::{Library, mannequin, standard};
use knorke_figure::spots::{Moves, Spot};
use knorke_figure::steer::{Led, Steer};
use knorke_math::{Vec2, Vec3, Vec3Ext, det};
use knorke_range::play::{Play, TRAIL, Wish};
use knorke_range::stroll::{Act, Hit, heading};
use knorke_replay::Simulation;
use knorke_scene3d::Scene3d;
use knorke_types::{Seed, Serial, Tick};

struct Seen {
    play: Play,
    steer: Steer,
    figure: Figure,
    actor: Actor,
    skeleton: Skeleton,
    limbs: Limbs,
    tick: u64,
    /// Whether it looks at the ground below its feet.
    treads: bool,
}

impl Seen {
    /// At `at`, looking north.
    fn at(at: Vec3) -> Self {
        let mesh = mannequin().unwrap();
        let mut model = Model::from_mesh(&mesh).unwrap();
        let rig = standard().unwrap();
        let library = [Library::new(&rig, &mesh).unwrap()];
        let steer = Steer::new(&mut model, &library, &[]).unwrap();
        let skeleton = Skeleton::new(model.joints.clone()).unwrap();
        let limbs = model.limbs.unwrap();
        let mut scene = Scene3d::new();
        let figure = Figure::new(model, &mut scene).unwrap();
        let actor = figure.actor(Seed::default(), &mut scene);
        let mut play = Play::new();
        (play.figure.pos, play.figure.yaw) = (at, core::f32::consts::PI);
        Self {
            play,
            steer,
            figure,
            actor,
            skeleton,
            limbs,
            tick: 0,
            treads: true,
        }
    }

    /// One tick and its picture.
    fn step(&mut self, wish: Wish) -> Led {
        const SECONDS: f32 = 1.0 / 60.0;
        let before = self.play.figure;
        self.play.step(Tick(self.tick), &[wish]);
        self.tick += 1;
        let (play, steer) = (&self.play, &mut self.steer);
        let f = &play.figure;
        steer.holds = play.holds();
        steer.grips = play.grips().map(|both| both.map(|g| g.map(Goal::from)));
        steer.slips = play.slips();
        steer.load = play.load();
        steer.lies = self.actor.lies(f);
        if self.treads {
            steer.tread(f, self.figure.soles(), &|at| play.ground(at));
        }
        let head = self.figure.head();
        let led = steer.led([&before, f], 1.0, SECONDS, head, &|_, _, most| most);
        self.actor.animator.play(led.clip, led.fade);
        self.actor.animator.advance(SECONDS, led.rate);
        let blocks: Vec<Block> = (play.solids(f.pos, 2.5))
            .map(|(low, high, turn)| Block {
                turn,
                ..Block::new(low, high)
            })
            .collect();
        let moment = Moment {
            place: led.place,
            seconds: SECONDS,
            wind: Vec3::default(),
            floor: 0.0,
            water: None,
            blocks: &blocks,
            balls: &[],
            poke: None,
            far: false,
            stiff: true,
            bra: Bra::default(),
            mood: Mood::Neutral,
            stance: led.stance,
            footing: led.footing,
            reach: led.reach,
            limp: led.limp,
            leans: led.leans,
            blow: led.blow,
            interests: &[],
        };
        self.figure.pose(&Serial, &mut self.actor, &moment);
        led
    }
}

/// Walks from `at` to the north: how deep a sole is in the ground in the mean of the worst tenth
/// of the pictures, how high the lower foot is above it there, and the fastest the head goes up or
/// down.
fn walked(at: Vec3, ticks: u32, treads: bool) -> [f32; 3] {
    let mut s = Seen::at(at);
    s.treads = treads;
    let mut wish = Wish::default();
    wish.walk.go = Vec2::new(0.0, -1.0);
    let (mut deep, mut high, mut jolts) = (Vec::new(), Vec::new(), 0.0);
    let mut head: Option<f32> = None;
    for t in 0..ticks {
        s.step(wish);
        if t < 20 {
            continue;
        }
        assert_eq!(s.play.figure.act(), Act::Stand);
        let ground = |p: Vec3| {
            let at = Vec3::new(p.x, s.play.figure.pos.y, p.z);
            s.play.ground(at).map_or(0.0, |g| g.0)
        };
        let soles = s.figure.soles().unwrap();
        let above = soles.map(|foot| foot.map(|p| p.y - ground(p)));
        let lowest = above.map(|[a, b]| det::min(a, b));
        deep.push(det::max(-det::min(lowest[0], lowest[1]), 0.0));
        high.push(det::max(det::min(lowest[0], lowest[1]), 0.0));
        let now = s.figure.head().unwrap().y;
        jolts = det::max(jolts, head.map_or(0.0, |was| (now - was).abs() * 60.0));
        head = Some(now);
    }
    let worst = |mut all: Vec<f32>| {
        all.sort_unstable_by(f32::total_cmp);
        let from = all.len() * 9 / 10;
        all[from..].iter().sum::<f32>() / (all.len() - from) as f32
    };
    [worst(deep), worst(high), jolts]
}

#[test]
fn its_feet_stand_on_stones_and_slopes() {
    let lanes = [
        ("floor", Vec3::new(16.0, 0.0, 24.0), 240),
        ("stones", TRAIL + Vec3::new(0.0, 0.0, 0.6), 170),
        ("hump", TRAIL - Vec3::new(0.0, 0.0, 3.6), 250),
        ("side slope", TRAIL + Vec3::new(-2.5, 0.0, 0.8), 150),
    ];
    for (name, at, ticks) in lanes {
        let [flat, now] = [false, true].map(|treads| walked(at, ticks, treads));
        println!("{name}: deep, high, head: without {flat:.3?}, with {now:.3?}");
        if name == "floor" {
            assert!(flat.iter().zip(now).all(|(a, b)| (a - b).abs() < 1e-5));
            continue;
        }
        let [deep, high, jolts] = now;
        assert!(deep < 0.025 && deep < 0.7 * flat[0], "{name}");
        assert!(high < 0.05 && high < flat[1], "{name}");
        assert!(jolts < 1.2, "{name}");
    }
}

#[test]
fn its_hands_get_to_every_spot_of_the_body() {
    let mut s = Seen::at(Vec3::new(0.0, 0.0, 16.0));
    let run = |s: &mut Seen, touches| {
        s.steer.touches = touches;
        for _ in 0..50 {
            s.step(Wish::default());
        }
    };
    run(&mut s, [None; 2]);
    let (feet, head) = (s.figure.soles().unwrap(), s.figure.head().unwrap().y);
    // on the back it is the fingers, see below
    let tips = [Spot::Blades, Spot::Spine];
    for spot in Spot::ALL.into_iter().filter(|s| !tips.contains(s)) {
        let hand = spot.hand();
        let mut touches = [None; 2];
        touches[hand] = Some(spot);
        run(&mut s, touches);
        let at = |joint: u16, p: Vec3| {
            let rest = s.skeleton.rest(joint);
            s.figure.palette()[usize::from(joint)].apply(rest.apply(p))
        };
        let Some(Goal::Body {
            joint, at: place, ..
        }) = s.steer.spot(spot, hand)
        else {
            panic!("{spot:?} is nowhere");
        };
        let [wrist, fingers] =
            [s.limbs.arms[hand][2], s.limbs.fingers[hand]].map(|joint| at(joint, Vec3::default()));
        let place = at(joint, place);
        let off = if spot == Spot::Nose {
            let hand = s.limbs.arms[hand][2];
            let ends =
                (hand + 1..hand + 25).filter(|&j| usize::from(j) < s.skeleton.joints().len());
            let far = ends.map(|j| (at(j, Vec3::default()) - place).length());
            far.fold(1.0, det::min)
        } else {
            (wrist + (fingers - wrist) * 0.6 - place).length()
        };
        let low = head - s.figure.head().unwrap().y;
        println!("{spot:?}: {off:.3} off, head {low:.2} lower");
        assert!(off < 0.05, "{spot:?}: the palm is {off} off");
        for (now, was) in s.figure.soles().unwrap().iter().zip(feet) {
            assert!((now[0] - was[0]).length() < 0.03, "{spot:?}: a foot moved");
        }
        run(&mut s, [None; 2]);
        assert!((head - s.figure.head().unwrap().y).abs() < 0.02);
    }
}

/// How far the palms are from where they shall hold the thing, at most.
fn off_the_grip(s: &Seen) -> f32 {
    let grips = s.play.grips().expect("in its hands");
    let far = grips.iter().enumerate().filter_map(|(i, grip)| {
        let [wrist, fingers] = [s.limbs.arms[i][2], s.limbs.fingers[i]].map(|joint| {
            let rest = s.skeleton.rest(joint).translation;
            s.figure.palette()[usize::from(joint)].apply(rest)
        });
        let palm = wrist + (fingers - wrist) * 0.6;
        Some((palm - (*grip)?.at).length())
    });
    far.fold(0.0, det::max)
}

#[test]
fn it_picks_up_a_pole_and_carries_it_over_stones_and_a_hump() {
    let mut s = Seen::at(TRAIL + Vec3::new(-1.25, 0.0, 0.7));
    s.step(Wish::default());
    s.step(Wish {
        hold: true,
        ..Wish::default()
    });
    let pole = |s: &Seen| {
        let mut all = s.play.bodies(1.0);
        let pole = all.find(|b| b.held).expect("held");
        (pole.at, pole.turn.rotate(Vec3::new(0.0, 0.0, 1.0)))
    };
    let mut low = f32::MAX;
    for t in 0..240 {
        s.step(Wish::default());
        low = det::min(low, s.figure.head().unwrap().y);
        if t % 20 == 0 {
            let (at, along) = pole(&s);
            let off = s.play.grips().map(|_| off_the_grip(&s));
            println!("{t}: pole {at:.2?} along {along:.2?} off {off:.3?}");
        }
    }
    let (at, along) = pole(&s);
    assert!(low < 1.1, "it bends down to it, {low}");
    assert!(at.y > 0.9 && along.x.abs() > 0.95, "{at:?} {along:?}");
    assert!(off_the_grip(&s) < 0.04);
    let mut wish = Wish::default();
    for (go, ticks) in [((1.0, 0.0), 50), ((0.0, -1.0), 500)] {
        wish.walk.go = Vec2::new(go.0, go.1);
        let mut worst = 0.0;
        for _ in 0..ticks {
            s.step(wish);
            worst = det::max(worst, off_the_grip(&s));
        }
        let (at, along) = pole(&s);
        println!(
            "at {:.2?}: pole {at:.2?} along {along:.2?}, worst {worst:.3}",
            s.play.figure.pos
        );
        assert!(worst < 0.08, "a hand was {worst} off");
    }
    assert!(s.play.figure.pos.z < TRAIL.z - 10.0);
}

/// Lets the figure be knocked down in many ways. Per fall how far hips, head, hands and feet go
/// from when it gathers itself until it has the first support, and the fastest of them.
fn gets_up(kind: usize) -> Option<[f32; 2]> {
    let mut s = Seen::at(Vec3::new(0.0, 0.0, 20.0));
    s.play.figure.yaw += 0.7 * kind as f32;
    let mut wish = Wish::default();
    if kind % 3 == 1 {
        let h = heading(s.play.figure.yaw);
        wish.walk.go = h * if kind.is_multiple_of(2) { 1.0 } else { -1.0 };
        wish.walk.run = true;
    }
    for _ in 0..30 {
        s.step(wish);
    }
    wish.walk.blast = true;
    s.step(wish);
    wish = Wish::default();
    let (mut far, mut fast) = (0.0, 0.0);
    let mut was: Option<Vec<Vec3>> = None;
    for _ in 0..400 {
        s.step(wish);
        let limbs = &s.limbs;
        let ends = [limbs.pelvis, limbs.head, limbs.arms[0][2], limbs.arms[1][2]];
        let ends = ends.into_iter().chain(limbs.legs.map(|l| l[2]));
        let now: Vec<Vec3> = (ends)
            .map(|j| s.figure.palette()[usize::from(j)].apply(s.skeleton.rest(j).translation))
            .collect();
        let Some((part, _)) = s.play.figure.gets_up() else {
            continue;
        };
        if part > 0.18 {
            return Some([far, fast]);
        }
        if let Some(was) = &was {
            for (a, b) in now.iter().zip(was) {
                far += (*a - *b).length();
                fast = det::max(fast, (*a - *b).length() * 60.0);
            }
        }
        was = Some(now);
    }
    None
}

#[test]
fn it_gets_up_from_the_way_it_lies() {
    let mut fell = 0;
    for kind in 0..9 {
        let Some([far, fast]) = gets_up(kind) else {
            continue;
        };
        println!("{kind}: {far:.2} m, {fast:.2} m/s");
        fell += 1;
        // from one lying pose for all it was up to 5.8 m and 17 m/s
        assert!(far < 3.6 && fast < 4.5, "{kind}: {far} {fast}");
    }
    assert!(fell > 5);
}

/// Walks north from `at` for `ticks`. Per tick where the figure is, its head and its hands, all
/// in the world.
fn on_the_way(at: Vec3, ticks: u32) -> Vec<[Vec3; 4]> {
    let mut s = Seen::at(at);
    let mut wish = Wish::default();
    wish.walk.go = Vec2::new(0.0, -1.0);
    (0..ticks)
        .map(|_| {
            s.step(wish);
            let limbs = &s.limbs;
            let [head, left, right] = [limbs.head, limbs.arms[0][2], limbs.arms[1][2]]
                .map(|j| s.figure.palette()[usize::from(j)].apply(s.skeleton.rest(j).translation));
            [s.play.figure.pos, head, left, right]
        })
        .collect()
}

#[test]
fn it_ducks_below_a_bar_and_balances_on_a_beam_and_on_ice() {
    let lane = TRAIL - Vec3::new(2.5, 0.0, 0.0);
    let way = on_the_way(lane - Vec3::new(0.0, 0.0, 2.6), 520);
    let wide = |way: &[[Vec3; 4]], from: f32, to: f32| {
        let there = way.iter().filter(|[at, ..]| {
            let gone = lane.z - at.z;
            gone > from && gone < to
        });
        let (sum, count) = there.fold((0.0, 0.0), |(sum, count), [_, _, left, right]| {
            let apart = *left - *right;
            (sum + Vec2::new(apart.x, apart.z).length(), count + 1.0)
        });
        sum / det::max(count, 1.0)
    };
    let under = way
        .iter()
        .filter(|[at, ..]| (lane.z - at.z - 5.4).abs() < 0.15);
    let heads: Vec<f32> = under.map(|[_, head, ..]| head.y).collect();
    let highest = heads.iter().copied().fold(0.0, det::max);
    let end = way[way.len() - 1];
    let beam = on_the_way(lane + Vec3::new(1.25, 0.0, -1.5), 180);
    let arms = [
        wide(&way, 3.6, 4.4),
        wide(&beam, 2.5, 4.0),
        wide(&way, 7.4, 9.0),
    ];
    println!("head {highest}, arms on the floor, a beam and ice {arms:.2?}");
    assert!(!heads.is_empty() && highest < 1.35);
    assert!(lane.z - end[0].z > 9.4);
    // back up behind it
    assert!(end[1].y > 1.45);
    assert!(arms[0] < 0.75 && arms[1] > 0.85 && arms[2] > 0.95);
}

#[test]
fn it_lays_its_hands_on_a_case_it_pushes() {
    let mut s = Seen::at(Vec3::new(-4.0, 0.0, 18.5));
    let mut wish = Wish::default();
    wish.walk.go = Vec2::new(0.0, -1.0);
    for _ in 0..240 {
        s.step(wish);
    }
    let grips = s.play.grips().expect("something in its way");
    for (grip, arm) in grips.iter().zip(s.limbs.arms) {
        let wrist =
            s.figure.palette()[usize::from(arm[2])].apply(s.skeleton.rest(arm[2]).translation);
        let off = (wrist - grip.expect("both hands").at).length();
        println!("wrist {off} from the wall");
        assert!(off < 0.14);
    }
    s.step(Wish::default());
    assert!(s.play.grips().is_none());
}

#[test]
fn a_nudge_makes_it_throw_out_its_arms() {
    let mut s = Seen::at(Vec3::new(0.0, 0.0, 20.0));
    let mut widest = [0.0; 2];
    for tick in 0..120 {
        if tick == 60 {
            s.play.figure.hit(Hit {
                push: Vec3::new(0.2, 0.0, 0.0),
                at: Vec3::new(-0.2, 0.75, 0.0),
            });
        }
        s.step(Wish::default());
        assert_eq!(s.play.figure.act(), Act::Stand);
        let [left, right] = s.limbs.arms.map(|arm| {
            s.figure.palette()[usize::from(arm[2])].apply(s.skeleton.rest(arm[2]).translation)
        });
        if tick < 30 {
            continue;
        }
        let apart = &mut widest[usize::from(tick >= 60)];
        *apart = det::max(*apart, (left - right).length());
    }
    println!("hands apart, before and after: {widest:.2?}");
    assert!(widest[1] > widest[0] + 0.2);
}

/// Takes the case before it: the ticks until that is up, and how far the trunk leans back then, in
/// radians.
fn lifts(at: Vec3) -> (u32, f32) {
    let mut s = Seen::at(at);
    let lean = |s: &Seen| {
        let [low, high] = [s.limbs.pelvis, s.limbs.neck].map(|j| {
            let rest = s.skeleton.rest(j).translation;
            s.figure.palette()[usize::from(j)].apply(rest)
        });
        det::atan2(high.z - low.z, high.y - low.y)
    };
    for _ in 0..60 {
        s.step(Wish::default());
    }
    let upright = lean(&s);
    s.step(Wish {
        hold: true,
        ..Wish::default()
    });
    let mut ticks = 0;
    while s.play.holds().is_none_or(|(at, _)| at.y < 1.1) {
        s.step(Wish::default());
        ticks += 1;
        assert!(ticks < 400, "it does not get up");
    }
    for _ in 0..90 {
        s.step(Wish::default());
    }
    let off = off_the_grip(&s);
    assert!(off < 0.03, "the palms are {off} off");
    let [left, right] = s.play.grips().unwrap().map(Option::unwrap);
    let (middle, _) = s.play.holds().unwrap();
    // from below, and near the body
    assert!(left.out.y < -0.5 && right.out.y < -0.5);
    assert!(left.at.y < middle.y - 0.15);
    assert!((middle - s.play.figure.pos).z.abs() < 0.5);
    (ticks, lean(&s) - upright)
}

#[test]
fn it_lifts_a_heavy_case_slowly_and_leans_back_with_it() {
    let light = lifts(Vec3::new(-2.0, 0.0, 16.0));
    let heavy = lifts(Vec3::new(-3.1, 0.0, 15.2));
    println!("light {light:?}, heavy {heavy:?}");
    assert!(heavy.0 > light.0 + 30);
    // upright with the light one
    assert!(light.1.abs() < 0.03 && heavy.1 > 0.15);
}

#[test]
fn what_is_too_heavy_stays_down_and_it_gets_up_again() {
    let mut s = Seen::at(Vec3::new(-4.0, 0.0, 17.2));
    s.step(Wish::default());
    let head = s.figure.head().unwrap().y;
    s.step(Wish {
        hold: true,
        ..Wish::default()
    });
    let mut low = head;
    for _ in 0..300 {
        s.step(Wish::default());
        low = det::min(low, s.figure.head().unwrap().y);
        assert!(s.play.holds().is_none_or(|(at, _)| at.y < 0.5));
    }
    let end = s.figure.head().unwrap().y;
    println!("head {head}, {low} while it tries, {end} after that");
    assert!(low < head - 0.4 && end > head - 0.25);
}

#[test]
fn an_arm_across_the_body_goes_before_it_and_the_shoulder_comes_along() {
    let mut s = Seen::at(Vec3::new(0.0, 0.0, 16.0));
    let at = |s: &Seen, joint: u16| {
        let rest = s.skeleton.rest(joint).translation;
        s.figure.palette()[usize::from(joint)].apply(rest)
    };
    for hand in [0, 1] {
        for spot in [Spot::Flank(1 - hand), Spot::Shoulder(1 - hand)] {
            s.steer.touches = [None; 2];
            for _ in 0..50 {
                s.step(Wish::default());
            }
            let arm = s.limbs.arms[hand];
            let was = at(&s, arm[0]);
            s.steer.touches[hand] = Some(spot);
            for _ in 0..50 {
                s.step(Wish::default());
            }
            let [shoulder, elbow] = [arm[0], arm[1]].map(|j| at(&s, j));
            // it looks along -z
            let ahead = shoulder.z - elbow.z;
            let moved = (shoulder - was).length();
            println!("{spot:?}: elbow {ahead:.2} ahead, shoulder moved {moved:.3}");
            assert!(ahead > 0.03 && moved > 0.01);
        }
    }
}

#[test]
fn a_hand_slides_from_the_shoulder_to_the_foot_without_a_jump() {
    for hand in [0, 1] {
        let mut s = Seen::at(Vec3::new(0.0, 0.0, 16.0));
        let first = Moves::down(hand)[0];
        s.steer.moves[hand] = Moves::Sweeps;
        s.steer.touches[hand] = Some(first);
        let palm = |s: &Seen| {
            let [wrist, fingers] = [s.limbs.arms[hand][2], s.limbs.fingers[hand]].map(|joint| {
                let rest = s.skeleton.rest(joint).translation;
                s.figure.palette()[usize::from(joint)].apply(rest)
            });
            wrist + (fingers - wrist) * 0.6
        };
        for _ in 0..45 {
            s.step(Wish::default());
        }
        let (feet, mut was) = (s.figure.soles().unwrap(), palm(&s));
        let knees = |s: &Seen| {
            s.limbs.legs.map(|leg| {
                let rest = s.skeleton.rest(leg[1]).translation;
                s.figure.palette()[usize::from(leg[1])].apply(rest)
            })
        };
        let (top, mut fast, mut off) = (was.y, 0.0, 0.0);
        let (mut stood, mut shakes) = (knees(&s), 0.0);
        for _ in 0..560 {
            s.step(Wish::default());
            let now = palm(&s);
            for (now, was) in knees(&s).iter().zip(stood) {
                shakes = det::max(shakes, (now.x - was.x).abs());
            }
            stood = knees(&s);
            (fast, was) = (det::max(fast, (now - was).length()), now);
            let Some(Goal::Between { from, to, part }) = s.steer.spot(first, hand) else {
                panic!("it does not slide");
            };
            let [a, b] = [from, to].map(|(joint, at, _)| {
                s.figure.palette()[usize::from(joint)].apply(s.skeleton.rest(joint).apply(at))
            });
            off = det::max(off, (now - a - (b - a) * part).length());
        }
        println!(
            "hand {hand}: from {top:.2} to {:.2}, {off:.3} off, {fast:.3} a tick, knees {shakes:.3}",
            was.y
        );
        let [head, hips] = [s.limbs.neck, s.limbs.pelvis].map(|joint| {
            let rest = s.skeleton.rest(joint).translation;
            s.figure.palette()[usize::from(joint)].apply(rest).y
        });
        println!("neck at {head:.2}, hips at {hips:.2}");
        assert!(head > hips + 0.1, "it hangs over its feet");
        assert!(top > 1.3 && was.y < 0.2);
        assert!(off < 0.05 && fast < 0.025 && shakes < 0.008);
        for (now, was) in s.figure.soles().unwrap().iter().zip(feet) {
            assert!((now[0] - was[0]).length() < 0.03, "a foot moved");
        }
    }
}

#[test]
fn a_finger_tip_strokes_the_skin_and_the_palm_stays_off() {
    for spot in [
        Spot::Cheek(0),
        Spot::Ear(0),
        Spot::Ear(1),
        Spot::Shoulder(0),
        Spot::Belly,
        Spot::Knee(0),
        Spot::Knee(1),
    ] {
        let hand = spot.hand();
        let mut s = Seen::at(Vec3::new(0.0, 0.0, 16.0));
        s.steer.moves[hand] = Moves::Traces;
        s.steer.touches[hand] = Some(spot);
        // what the other does does not disturb it
        let other = 1 - hand;
        s.steer.touches[other] = Some(Spot::Waist(other));
        for _ in 0..45 {
            s.step(Wish::default());
        }
        let wrist = s.limbs.arms[hand][2];
        let (mut near, mut far, mut palm) = (f32::MAX, 0.0, f32::MAX);
        let (mut way, mut fast, mut was, mut hip) = (0.0, 0.0, None, 0.0);
        for _ in 0..200 {
            s.step(Wish::default());
            let at = |joint: u16, p: Vec3| {
                let rest = s.skeleton.rest(joint);
                s.figure.palette()[usize::from(joint)].apply(rest.apply(p))
            };
            let Some(Goal::Body {
                joint, at: place, ..
            }) = s.steer.spot(spot, hand)
            else {
                panic!("{spot:?} is nowhere");
            };
            let place = at(joint, place);
            let ends =
                (wrist + 1..wrist + 25).filter(|&j| usize::from(j) < s.skeleton.joints().len());
            let end = ends
                .map(|j| at(j, Vec3::default()))
                .min_by(|a, b| (*a - place).length().total_cmp(&(*b - place).length()))
                .unwrap();
            let off = (end - place).length();
            (near, far) = (det::min(near, off), det::max(far, off));
            let [a, b] = [wrist, s.limbs.fingers[hand]].map(|j| at(j, Vec3::default()));
            palm = det::min(palm, (a + (b - a) * 0.6 - place).length());
            let step = was.map_or(0.0, |was: Vec3| (end - was).length());
            (way, fast, was) = (way + step, det::max(fast, step), Some(end));
            let Some(Goal::Body {
                joint, at: place, ..
            }) = s.steer.spot(Spot::Waist(other), other)
            else {
                panic!("no hip");
            };
            let [a, b] =
                [s.limbs.arms[other][2], s.limbs.fingers[other]].map(|j| at(j, Vec3::default()));
            hip = det::max(hip, (a + (b - a) * 0.6 - at(joint, place)).length());
        }
        println!(
            "{spot:?}: last joint {near:.3} to {far:.3} off, palm {palm:.3}, {way:.2} in all, \
             {fast:.4} a tick, the other hand {hip:.3} off"
        );
        assert!(far < 0.04 && far - near < 0.015, "{spot:?}");
        assert!(hip < 0.05, "{spot:?}: the other hand left the hip");
        assert!(palm > 0.06, "{spot:?}: the palm lies on");
        assert!(way > 0.08 && fast < 0.01, "{spot:?}");
    }
}

#[test]
fn the_hands_hook_into_each_other_on_the_back() {
    for over in [0, 1] {
        let under = 1 - over;
        let mut s = Seen::at(Vec3::new(0.0, 0.0, 16.0));
        s.steer.touches[over] = Some(Spot::Blades);
        s.steer.touches[under] = Some(Spot::Spine);
        for _ in 0..120 {
            s.step(Wish::default());
        }
        let at = |joint: u16, along: Vec3| {
            let rest = s.skeleton.rest(joint).translation;
            s.figure.palette()[usize::from(joint)].apply(rest + along)
        };
        let bone = |joint: u16| at(joint, Vec3::default());
        // from the knuckle of the middle finger to its tip
        let middle = [over, under].map(|hand| {
            let below = |&j: &u16| {
                let next = (s.skeleton.joints().iter()).position(|k| k.parent == Some(j));
                next.map(|k| k as u16)
            };
            let chain = std::iter::successors(Some(s.limbs.fingers[hand]), below);
            let chain: Vec<u16> = chain.collect();
            let [.., before, last] = chain[..] else {
                panic!("a finger of one joint")
            };
            let on = s.skeleton.rest(last).translation - s.skeleton.rest(before).translation;
            let mut points: Vec<Vec3> = chain.iter().map(|&j| bone(j)).collect();
            points.push(at(last, on * 0.8));
            points
        });
        let along = |finger: &[Vec3]| -> Vec<Vec3> {
            let part = |w: &[Vec3], k: i32| w[0] + (w[1] - w[0]) * (k as f32 / 10.0);
            let ways = finger.windows(2);
            ways.flat_map(|w| (0..=10).map(move |k| part(w, k)))
                .collect()
        };
        let [a, b] = [along(&middle[0]), along(&middle[1])];
        let apart = a
            .iter()
            .flat_map(|p| b.iter().map(move |q| (*p - *q).length()));
        let apart = apart.fold(f32::INFINITY, det::min);
        let tips = middle.each_ref().map(|m| m[m.len() - 1]);
        let arms = s.limbs.arms.map(|arm| arm.map(bone));
        let bends = [over, under].map(|i| {
            let [_, elbow, wrist] = arms[i];
            let hand = (bone(s.limbs.fingers[i]) - wrist).normalized();
            let on = wrist - elbow;
            det::atan2(on.cross(hand).length(), on.dot(hand)).to_degrees()
        });
        println!("over {over}: fingers {apart:.3} apart, tips {tips:.3?}, wrists bent {bends:.0?}");
        println!("arms {arms:.3?}");
        assert!((0.008..0.03).contains(&apart), "{over}: {apart}");
        // the tips are past each other, and each is on the other side of the other finger
        let way = (middle[1][0] - middle[0][0]).normalized();
        assert!((tips[0] - tips[1]).dot(way) > 0.01, "{over}: {tips:?}");
        assert!(bends.iter().all(|&b| b < 50.0), "{over}: {bends:?}");
        // the one elbow up, the other down
        assert!(arms[over][1].y > arms[over][0].y + 0.2, "{over}");
        assert!(arms[under][1].y < arms[under][0].y - 0.2, "{over}");
    }
}
