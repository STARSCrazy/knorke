//! How restless clothes and hair are while the figure is played, without a window or a GPU.
//!
//! `cargo run --release -p knorke-range --features view --example unrest -- <outfit> <pictures a second, 0: uneven> <script>…`
//!
//! The assets are those of the `stroll` example. A script is a row of ticks and what to do, as
//! `30w20.1j`: `w` `a` `s` `d` go, `l` `r` go ahead while the camera turns, `W` run, `A` `S`
//! `D` go without turning, `c` duck, `j` jump, `x` blast, `f` shove, `v` wind, `.` nothing.
//!
//! Per piece and script it tells how many millimetres a point is off the steady way between the
//! picture before and the one after, as the hips (clothes) or the head (hair) see it: of the
//! worst point in the middle picture, in the worst tenth and hundredth, and at most.

#[allow(dead_code, reason = "some of it is for `shooting_range`")]
#[path = "shooting_range/load.rs"]
mod load;

use std::time::Instant;

use knorke_animation::{Block, Mood, Skeleton};
use knorke_exec::Rayon;
use knorke_figure::body::{Bra, Figure, Moment};
use knorke_figure::steer::{self, Steer};
use knorke_math::{Vec3, det};
use knorke_physics::Shape3;
use knorke_range::play::{Play, Wish};
use knorke_range::view::THREADS;
use knorke_replay::Simulation;
use knorke_scene3d::Scene3d;
use knorke_types::{Seed, Tick};
use load::shown;

#[derive(Default)]
struct Piece {
    name: &'static str,
    joint: usize,
    /// Its points in the last three pictures.
    seen: [Vec<Vec3>; 3],
    /// Per picture the worst point.
    worst: Vec<f32>,
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [outfit, rate, scripts @ ..] = &args[..] else {
        return Err("<outfit> <pictures a second> <script>…".into());
    };
    let (outfit, rate): (usize, f32) = match (outfit.parse(), rate.parse()) {
        (Ok(outfit), Ok(rate)) => (outfit, rate),
        _ => return Err("the first two are numbers".into()),
    };
    for script in scripts {
        watch(outfit, rate, script)?;
    }
    Ok(())
}

#[allow(clippy::disallowed_methods)] // a tool: it reports the time a picture takes
fn watch(outfit: usize, rate: f32, script: &str) -> Result<(), String> {
    // 0 is the guard
    let (model, mut steer) = match outfit.checked_sub(1) {
        Some(n) => load::dressed(&load::outfits().get(n).ok_or("no such outfit")?.1),
        None => load::stroller().map(|(model, steer, _)| (model, steer)),
    }
    .map_err(shown)?;
    let limbs = model.limbs.ok_or("no limbs")?;
    let skeleton = Skeleton::new(model.joints.clone()).map_err(shown)?;
    let rest = |j: u16| (usize::from(j), skeleton.rest(j).translation);
    let hair: Vec<_> = (model.chains.iter())
        .flat_map(|c| &c.joints[1..])
        .map(|&j| rest(j))
        .collect();
    let breast: Vec<_> = model.softs.iter().map(|s| rest(s.joint)).collect();
    // not the root: that is only where the figure stands
    let trunk = [limbs.pelvis, limbs.chest, limbs.neck, limbs.head];
    let ends = limbs.arms.iter().chain(&limbs.legs).flatten().copied();
    let bones: Vec<_> = trunk.into_iter().chain(ends).map(rest).collect();
    let loose = model.parts.iter().filter(|p| p.loose.is_some()).count();
    let clothes = ["skirt", "cloak"].into_iter().take(loose);
    let mut pieces: Vec<Piece> = (clothes.map(|name| (name, limbs.pelvis)))
        .chain([("hair", limbs.head), ("breasts", limbs.chest)])
        .map(|(name, joint)| Piece {
            name,
            joint: usize::from(joint),
            ..Piece::default()
        })
        .collect();
    let mut scene = Scene3d::new();
    let mut figure = Figure::new(model, &mut scene).map_err(shown)?;
    let mut actor = figure.actor(Seed::default(), &mut scene);
    let pool = Rayon::with_threads(THREADS).map_err(|e| e.to_string())?;
    let mut play = Play::new();
    let (mut before, mut tick, mut time) = (play.figure, 0, 0.0_f32);
    let steps = steps(script);
    let mut blocks: Vec<Block> = Vec::new();
    let mut times = [0.0_f32; 3];
    let mut spent = Vec::new();
    let mut sunk = (0, 0.0);
    for picture in 0_usize.. {
        // some 90 a second, now and then a slow one
        let seconds = match picture % 97 {
            _ if rate > 0.0 => 1.0 / rate,
            96 => 0.03,
            k => [0.010, 0.012, 0.0105, 0.0115, 0.0095][k % 5],
        };
        time += seconds * 60.0;
        while (tick as f32) < time.floor() && tick < steps.len() {
            before = play.figure;
            play.step(Tick(tick as u64), &[wish(steps[tick], &mut steer)]);
            tick += 1;
        }
        if tick == steps.len() {
            break;
        }
        let f = &play.figure;
        let led = steer.led([&before, f], time.fract(), seconds, None, &|_, _, most| {
            most
        });
        actor.animator.play(led.clip, led.fade);
        actor.animator.advance(seconds, led.rate);
        blocks.clear();
        blocks.extend((play.solids(f.pos, 2.5)).map(|(low, high, turn)| Block {
            turn,
            ..Block::new(low, high)
        }));
        let start = Instant::now();
        let moment = Moment {
            place: led.place,
            seconds,
            wind: play.air(f.pos + Vec3::new(0.0, 1.0, 0.0)) + steer::gust(f),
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
        figure.pose(&pool, &mut actor, &moment);
        spent.push(start.elapsed().as_secs_f32() * 1000.0);

        // any box, by the physics itself: how deep the bones are in it
        let bones = || {
            let palette = figure.palette();
            bones.iter().map(|&(j, at)| palette[j].apply(at))
        };
        for b in play.bodies(1.0) {
            if let (Shape3::Cuboid { half }, false) = (b.shape, b.held) {
                let half = [half.x, half.z, half.y];
                let depth = |p: Vec3| {
                    let p = b.turn.inv_rotate(p - b.at).to_array();
                    (p.iter().zip(half))
                        .map(|(p, h)| h - p.abs())
                        .fold(f32::MAX, det::min)
                };
                let deep = bones().map(depth).fold(0.0, det::max);
                if deep > 0.02 {
                    sunk = (sunk.0 + 1, det::max(sunk.1, deep));
                }
            }
        }

        times.rotate_left(1);
        times[2] = seconds;
        let palette = figure.palette();
        let mut worn = figure.worn(&actor);
        for piece in &mut pieces {
            piece.seen.rotate_left(1);
            let own = palette[piece.joint].inverse();
            let on = |list: &[(usize, Vec3)], out: &mut Vec<Vec3>| {
                out.extend((list.iter()).map(|&(j, at)| own.apply(palette[j].apply(at))));
            };
            let now = &mut piece.seen[2];
            now.clear();
            match (piece.name, worn.next()) {
                (_, Some(corners)) => now.extend(corners.map(|p| own.apply(p))),
                ("hair", _) => on(&hair, now),
                _ => on(&breast, now),
            }
            // the first moments it only falls into place
            if time > 60.0 {
                let [a, b, c] = &piece.seen;
                let t = times[1] / (times[1] + times[2]);
                let off = (a.iter().zip(b).zip(c)).map(|((a, b), c)| *b - (*a + (*c - *a) * t));
                let most = off.map(Vec3::length).fold(0.0, det::max);
                piece.worst.push(1000.0 * most);
            }
        }
    }
    let at = |list: &mut Vec<f32>, share: usize| {
        list.sort_by(f32::total_cmp);
        list[(list.len() - 1) * share / 100]
    };
    print!("{script}: {:.1} ms", at(&mut spent, 50));
    for p in &mut pieces {
        let [middle, tenth, hundredth, most] = [50, 90, 99, 100].map(|s| at(&mut p.worst, s));
        let name = p.name;
        print!(" | {name} {middle:.1} {tenth:.1} {hundredth:.1} {most:.0}");
    }
    println!(" | in crates: {} times, {:.0} mm", sunk.0, 1000.0 * sunk.1);
    Ok(())
}

fn steps(script: &str) -> Vec<char> {
    let (mut steps, mut count) = (Vec::new(), 0);
    for c in script.chars() {
        match c.to_digit(10) {
            Some(d) => count = 10 * count + d,
            None => steps.extend(std::iter::repeat_n(c, std::mem::take(&mut count) as usize)),
        }
    }
    steps
}

fn wish(step: char, steer: &mut Steer) -> Wish {
    let mut w = Wish::default();
    let (ahead, right) = match step {
        'w' | 'W' | 'l' | 'r' => (1.0, 0.0),
        's' | 'S' => (-1.0, 0.0),
        'a' | 'A' => (0.0, -1.0),
        'd' | 'D' => (0.0, 1.0),
        _ => (0.0, 0.0),
    };
    match step {
        'l' => steer.yaw -= 0.04,
        'r' => steer.yaw += 0.04,
        'W' => w.walk.run = true,
        'A' | 'S' | 'D' => w.walk.face = steer.way(1.0, 0.0),
        'c' => w.walk.duck = true,
        'j' => w.walk.jump = true,
        'x' => w.walk.blast = true,
        'f' => w.walk.shove = true,
        'v' => w.wind = true,
        _ => {}
    }
    w.walk.go = steer.way(ahead, right);
    w
}
