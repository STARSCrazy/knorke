//! Pushed a little it steps, pushed hard it falls, and in between it has a chance.

use knorke_figure::stroll::{Act, Ground, Hit, Stroller, Wish};
use knorke_math::{Vec2, Vec3, det};
use knorke_types::{Reader, Snapshot, Writer};

/// A floor without end, slippery or not.
struct Floor(f32);

impl Ground for Floor {
    fn grip(&self, _: Vec3) -> f32 {
        self.0
    }
    fn height(&self, _: Vec3) -> f32 {
        0.0
    }
    fn slide(&self, pos: Vec3, step: Vec2) -> Vec2 {
        Vec2::new(pos.x + step.x, pos.z + step.y)
    }
    fn climb(&self, _: Vec3, _: f32) -> Option<(Vec3, Vec3)> {
        None
    }
}

/// Pushed at the chest that way: what it does until it stands again, and how far it got.
fn pushed(push: Vec2, grip: f32) -> (Vec<Act>, f32) {
    let mut f = Stroller::at(Vec3::default(), 0.0);
    f.hit(Hit {
        push: Vec3::new(push.x, 0.0, push.y),
        at: Vec3::new(0.0, 1.3, 0.0),
    });
    let mut acts = vec![f.act()];
    for _ in 0..900 {
        f.apply(&Wish::default(), &Floor(grip));
        assert!(f.pos.length() < 6.0 || grip < 1.0, "{push:?}: {f:?}");
        if acts.last() != Some(&f.act()) {
            acts.push(f.act());
        }
    }
    assert_eq!(acts.last(), Some(&Act::Stand), "{push:?}: {acts:?}");
    (acts, f.pos.length())
}

/// How many of a hundred pushes about that hard it catches.
fn catches(fast: f32, grip: f32) -> usize {
    let stays = |k: &usize| {
        let (s, c) = det::sin_cos(*k as f32 * 0.7);
        let fast = fast * (1.0 + 0.0005 * *k as f32);
        let (acts, _) = pushed(Vec2::new(s, c) * fast, grip);
        !acts.contains(&Act::Blast) && !acts.contains(&Act::Kneel)
    };
    (0..100).filter(stays).count()
}

#[test]
fn the_harder_the_push_the_smaller_the_chance() {
    let chances = [0.5, 0.8, 1.1, 1.3, 1.5, 1.7, 1.9, 2.1, 2.5].map(|fast| catches(fast, 1.0));
    println!("{chances:?}");
    assert!(chances[..2].iter().all(|&c| c == 100), "{chances:?}");
    assert!(chances.windows(2).all(|c| c[1] <= c[0] + 5), "{chances:?}");
    assert!((20..=80).contains(&chances[6]), "{chances:?}");
    assert!(chances[8] == 0, "{chances:?}");
    // with less hold it slips
    let ice = catches(1.1, 0.2);
    assert!(ice < chances[2], "{ice} on ice, {chances:?}");
}

#[test]
fn a_stagger_goes_the_way_of_the_push_and_comes_out_the_same_again() {
    let (acts, far) = pushed(Vec2::new(0.0, 0.9), 1.0);
    assert_eq!(acts, [Act::Stagger, Act::Stand]);
    assert!((0.1..1.5).contains(&far), "{far}");

    let mut f = Stroller::at(Vec3::default(), 0.4);
    f.hit(Hit {
        push: Vec3::new(1.2, 0.0, -0.8),
        at: Vec3::new(0.0, 1.3, 0.0),
    });
    let walk = |f: &mut Stroller, n: usize| {
        (0..n).for_each(|_| f.apply(&Wish::default(), &Floor(1.0)));
    };
    walk(&mut f, 17);
    let mut bytes = Vec::new();
    f.save(&mut Writer::new(&mut bytes));
    let mut again = Stroller::default();
    again
        .restore(Stroller::VERSION, &mut Reader::new(&bytes))
        .unwrap();
    walk(&mut f, 200);
    walk(&mut again, 200);
    assert_eq!(f, again);
}
