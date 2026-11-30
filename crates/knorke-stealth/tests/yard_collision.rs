//! ADR 0026 step 4: the stealth yard asks one collision query. While intruder and guards walk,
//! no body ever sits in a wall, and a ray from a guard stops at the wall or the intruder.

use knorke_collision::{Body, Filter, IN_WALL, Query, Target, check_in_wall};
use knorke_math::{Ray2, Vec2};
use knorke_observe::Invariants;
use knorke_replay::Simulation;
use knorke_scene::Scene;
use knorke_stealth::{ACTORS, Command, Dir, build};
use knorke_types::{Diagnostic, Tick};

const YARD: &str = include_str!("../scenes/guard_yard.json");

#[test]
fn walking_yard_keeps_bodies_out_of_walls() {
    let mut sim = build(&Scene::from_text(YARD).unwrap()).unwrap();
    let mut inv = Invariants::new();
    inv.add(IN_WALL, 1, |w, _, v| check_in_wall(w, ACTORS, v));
    let mut found: Vec<Diagnostic> = Vec::new();
    let steps = [Dir::West, Dir::North, Dir::East, Dir::South];
    let mut rays = 0;
    for t in 0..200u64 {
        let cmd = [Command::Step(steps[(t / 12) as usize % 4])];
        sim.step(Tick(t), &cmd);
        inv.run(sim.world.collision(), Tick(t), &mut found);

        // A ray from guard 0 to the intruder: whatever it meets first is a wall or the
        // intruder, never the guard itself.
        let a = &sim.world.actors;
        let centre = |x: i32, y: i32| Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
        let from = centre(
            a.guards.iter().next().unwrap().1.cell.x,
            a.guards.iter().next().unwrap().1.cell.y,
        );
        let to = centre(a.intruder.x, a.intruder.y);
        let ray = Ray2::new(from, to - from);
        let filter = Filter::all_but(Body(0));
        if let Some(hit) = sim.world.collision().raycast(&ray, 1.0, &filter) {
            assert!(
                matches!(hit.target, Target::Wall(_) | Target::Body(Body(u32::MAX))),
                "{hit:?}"
            );
            rays += 1;
        }
    }
    assert!(found.is_empty(), "{found:?}");
    assert!(rays > 0);
}
