//! Clothes: a curtain that hangs, a cloth over a ball, a sleeve that fits.

use knorke_animation::{
    Around, Ball, Binding, Block, Capsule, Chain, Cloth, Fabric, Flood, Garment, Joint, Skeleton,
    Swing, Tight, Xform, skin,
};
use knorke_math::{Quat, Vec3, det};
use knorke_types::Serial;

const STILL: Vec3 = Vec3::new(0.0, 0.0, 0.0);
const FRAME: f32 = 1.0 / 60.0;

/// No floor: these hang below it.
fn air(wind: Vec3) -> Around<'static> {
    Around {
        wind,
        floor: -9.0,
        ..Around::default()
    }
}

fn skeleton() -> Skeleton {
    let joint = |parent, y| Joint {
        parent,
        rest: Xform::at(Vec3::new(0.0, y, 0.0)),
    };
    Skeleton::new(vec![joint(None, 0.0), joint(Some(0), 0.5)]).unwrap()
}

/// Corners of a grid of `nu` by `nv` cells; `at` places a point from its cell.
fn grid(nu: usize, nv: usize, at: impl Fn(usize, usize) -> Vec3) -> Vec<Vec3> {
    let mut out = Vec::new();
    for v in 0..nv {
        for u in 0..nu {
            let [a, b, c, d] =
                [(u, v), (u + 1, v), (u + 1, v + 1), (u, v + 1)].map(|(u, v)| at(u, v));
            out.extend([a, b, c, a, c, d]);
        }
    }
    out
}

fn dress(corners: &[Vec3], freedom: impl Fn(Vec3) -> f32, capsules: Vec<Capsule>) -> Garment {
    sew(corners, freedom, capsules, Fabric::default())
}

fn sew(
    corners: &[Vec3],
    freedom: impl Fn(Vec3) -> f32,
    capsules: Vec<Capsule>,
    fabric: Fabric,
) -> Garment {
    let free: Vec<f32> = corners.iter().map(|&p| freedom(p)).collect();
    let bindings = vec![Binding::rigid(0); corners.len()];
    Garment::new(&skeleton(), corners, &bindings, &free, capsules, fabric).unwrap()
}

fn run(cloth: &mut Cloth, g: &Garment, place: impl Fn(usize) -> Xform, frames: usize, wind: Vec3) {
    for k in 0..frames {
        cloth.step(g, &skeleton(), &[place(k); 2], FRAME, &air(wind));
    }
}

fn places(cloth: &Cloth, g: &Garment) -> Vec<Vec3> {
    cloth.corners(g).map(|(p, _)| p).collect()
}

/// A curtain of 60 by 100 cm, held along its upper edge.
fn curtain() -> (Vec<Vec3>, Garment) {
    let corners = grid(24, 40, |u, v| {
        Vec3::new(0.025 * u as f32, 1.0 - 0.025 * v as f32, 0.0)
    });
    let g = dress(
        &corners,
        |p| if p.y > 0.999 { 0.0 } else { f32::INFINITY },
        vec![],
    );
    (corners, g)
}

#[test]
fn a_curtain_hangs_without_stretching_and_waves_in_the_wind() {
    let (corners, g) = curtain();
    assert_eq!(
        g.point_count(),
        25 * 41,
        "corners at one place are one point"
    );
    let mut cloth = Cloth::default();
    run(&mut cloth, &g, |_| Xform::IDENTITY, 240, STILL);
    let at = places(&cloth, &g);
    let low = at.iter().map(|p| p.y).fold(f32::MAX, det::min);
    // 3 % is not seen; sorting the threads for speed costs about one of them
    assert!((-0.03..0.005).contains(&low), "{low}");
    // carried off and stopped it swings, and no thread grows by more than a few percent
    let walk = |k: usize| Xform::at(Vec3::new(0.0, 0.0, 0.02 * k.min(60) as f32));
    let (mut longest, mut behind) = (0.0_f32, 0.0_f32);
    for k in 0..120 {
        run(&mut cloth, &g, |_| walk(k), 1, STILL);
        let at = places(&cloth, &g);
        for (t, r) in at.as_chunks::<3>().0.iter().zip(corners.as_chunks::<3>().0) {
            longest = det::max(longest, (t[1] - t[0]).length() / (r[1] - r[0]).length());
        }
        behind = det::max(behind, walk(k).translation.z - at.last().unwrap().z);
    }
    assert!(longest < 1.05 && behind > 0.05, "{longest} {behind}");

    run(&mut cloth, &g, |_| walk(120), 120, Vec3::new(0.0, 0.0, 6.0));
    assert!(places(&cloth, &g).last().unwrap().z > 1.3);
}

#[test]
fn a_cloth_falls_over_a_ball_and_not_through_it() {
    let ball = Capsule {
        joint: 0,
        a: Vec3::new(0.0, 0.5, 0.0),
        b: Vec3::new(0.0, 0.5, 0.0),
        radius: 0.2,
    };
    let corners = grid(32, 32, |u, v| {
        Vec3::new(0.025 * u as f32 - 0.4, 0.75, 0.025 * v as f32 - 0.4)
    });
    let middle = |p: Vec3| p.x.abs() < 0.001 && p.z.abs() < 0.001;
    let g = dress(
        &corners,
        |p| if middle(p) { 0.0 } else { f32::INFINITY },
        vec![ball],
    );
    let mut cloth = Cloth::default();
    for k in 0..240 {
        // the ball moves about below it
        let x = 0.3 * det::sin(k as f32 * 0.1);
        run(
            &mut cloth,
            &g,
            |_| Xform::at(Vec3::new(x, 0.0, 0.0)),
            1,
            STILL,
        );
        for (p, n) in cloth.corners(&g) {
            let off = (p - Vec3::new(x, 0.5, 0.0)).length();
            assert!(off > 0.205, "{k}: {off}");
            assert!((n.length() - 1.0).abs() < 1e-3);
        }
    }
    // it hangs down around the ball
    let low = places(&cloth, &g)
        .iter()
        .map(|p| p.y)
        .fold(f32::MAX, det::min);
    assert!(low < 0.55, "{low}");
}

/// A sleeve around two joints, 6 cm wide, bent by a right angle at the elbow.
#[test]
fn freedom_is_how_far_a_sleeve_leaves_the_arm() {
    let corners = grid(16, 30, |u, v| {
        let (s, c) = det::sin_cos((u % 16) as f32 / 16.0 * core::f32::consts::TAU);
        Vec3::new(0.06 * c, 1.0 - v as f32 / 30.0, 0.06 * s)
    });
    let bindings: Vec<_> = corners
        .iter()
        .map(|p| Binding::between(0, 1, ((p.y - 0.4) / 0.2).clamp(0.0, 1.0)))
        .collect();
    let skeleton = skeleton();
    let bend = Quat::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), 1.5);
    let mut palette = vec![Xform::IDENTITY, Xform::new(Vec3::new(0.0, 0.5, 0.0), bend)];
    skeleton.palette(&mut palette);
    let mut body = Vec::new();
    skin(&corners, &bindings, &palette, &mut body);
    for free in [0.0, 0.01, 0.04] {
        let freedom: Vec<_> = corners
            .iter()
            .map(|p| if p.y > 0.999 { 0.0 } else { free })
            .collect();
        let fabric = Fabric::default();
        let g = Garment::new(&skeleton, &corners, &bindings, &freedom, vec![], fabric).unwrap();
        let mut cloth = Cloth::default();
        for _ in 0..60 {
            cloth.step(&g, &skeleton, &palette, FRAME, &air(STILL));
        }
        let away = places(&cloth, &g)
            .iter()
            .zip(&body)
            .map(|(a, b)| (*a - *b).length())
            .fold(0.0, det::max);
        assert!(away <= free + 1e-4, "{free}: {away}");
        assert!(away >= free * 0.3, "{free}: {away} is no life");
    }
}

/// How far a sheet of 50 cm slides on a slope of 30 degrees, held at one corner only.
fn slid_down(friction: f32) -> f32 {
    let (sin, cos) = det::sin_cos(core::f32::consts::FRAC_PI_6);
    let corners = grid(10, 10, |u, v| {
        let up = 0.05 * v as f32;
        Vec3::new(0.05 * u as f32, up * sin, up * cos)
    });
    let free: Vec<f32> = corners
        .iter()
        .map(|p| if p.x + p.y > 0.001 { 0.4 } else { 0.0 })
        .collect();
    let bindings = vec![Binding::rigid(0); corners.len()];
    let fabric = Fabric {
        friction,
        ..Fabric::default()
    };
    let g = Garment::new(&skeleton(), &corners, &bindings, &free, vec![], fabric).unwrap();
    let mut cloth = Cloth::default();
    run(&mut cloth, &g, |_| Xform::IDENTITY, 120, STILL);
    let far = |(p, q): (&Vec3, &Vec3)| (*p - *q).length();
    let at = places(&cloth, &g);
    at.iter().zip(&corners).map(far).fold(0.0, det::max)
}

#[test]
fn grip_keeps_a_cloth_on_a_raised_thigh() {
    let (slick, rough) = (slid_down(0.0), slid_down(1.0));
    assert!(slick > 0.3 && rough < 0.03, "{slick} {rough}");
}

#[test]
fn an_arm_presses_a_skirt_down_and_a_leg_lifts_it() {
    // a flat sheet, held along x = 0, and a limb across that sticks half through it
    let corners = grid(12, 8, |u, v| {
        Vec3::new(0.05 * u as f32, 0.0, 0.05 * v as f32)
    });
    let limb = Capsule {
        joint: 1,
        // modelled well off the sheet
        a: Vec3::new(0.35, -0.9, -0.1),
        b: Vec3::new(0.35, -0.9, 0.5),
        radius: 0.05,
    };
    let free = |p: Vec3| if p.x < 0.001 { 0.0 } else { 0.4 };
    let calm = Around {
        gravity: STILL,
        floor: -9.0,
        ..Around::default()
    };
    let below = |outer: &[u16]| {
        let g = dress(&corners, free, vec![limb]).with_outer(outer);
        // it comes down from above the sheet, or up from below
        let side = if outer.is_empty() { -1.0 } else { 1.0 };
        let mut cloth = Cloth::default();
        for k in 0..60 {
            let off = side * (0.02 + 0.3 * (1.0 - det::min(k as f32 / 30.0, 1.0)));
            let limb = Xform::at(Vec3::new(0.0, 0.4 + off, 0.0));
            cloth.step(&g, &skeleton(), &[Xform::IDENTITY, limb], FRAME, &calm);
        }
        let at = places(&cloth, &g);
        let near = at.iter().filter(|p| (p.x - 0.35).abs() < 0.02);
        let (sum, count) = near.fold((0.0, 0.0), |(s, n), p| (s + p.y, n + 1.0));
        sum / count
    };
    let (arm, leg) = (below(&[1]), below(&[]));
    assert!(arm < -0.02 && leg > 0.02, "{arm} {leg}");
}

#[test]
fn under_water_cloth_goes_along_with_the_flow_and_hardly_weighs() {
    let (_, g) = curtain();
    let hangs = |level: f32| {
        let around = Around {
            water: Some(Flood {
                level,
                flow: Vec3::new(0.0, 0.0, 0.8),
            }),
            ..air(STILL)
        };
        let mut cloth = Cloth::default();
        for _ in 0..240 {
            cloth.step(&g, &skeleton(), &[Xform::IDENTITY; 2], FRAME, &around);
        }
        let at = places(&cloth, &g);
        at.iter().map(|p| p.z).fold(f32::MIN, det::max)
    };
    let (dry, wet) = (hangs(-8.0), hangs(9.0));
    assert!(wet > dry + 0.05, "{dry} dry, {wet} in the water");
}

#[test]
fn a_piece_cut_longer_hangs_longer() {
    let (corners, g) = curtain();
    let cut: Vec<Vec3> = corners
        .iter()
        .map(|p| Vec3::new(p.x, p.y * 1.2, p.z))
        .collect();
    let g = g.with_cut(&cut);
    let mut cloth = Cloth::default();
    run(&mut cloth, &g, |_| Xform::IDENTITY, 240, STILL);
    let at = places(&cloth, &g);
    let low = at.iter().map(|p| p.y).fold(f32::MAX, det::min);
    assert!((-0.24..-0.17).contains(&low), "{low}");
}

#[test]
fn a_figure_put_elsewhere_and_a_pause_do_no_harm() {
    let (corners, g) = curtain();
    let mut cloth = Cloth::default();
    run(&mut cloth, &g, |_| Xform::IDENTITY, 10, STILL);
    let far = Xform::at(Vec3::new(40.0, 0.0, 0.0));
    cloth.step(&g, &skeleton(), &[far; 2], 0.0, &air(STILL));
    let at = places(&cloth, &g);
    let same = |(a, b): (&Vec3, &Vec3)| (*a - *b - far.translation).length() < 1e-4;
    assert!(at.iter().zip(&corners).all(same), "hangs as modelled");
    cloth.step(&g, &skeleton(), &[far; 2], 5.0, &air(STILL));
    assert!(
        places(&cloth, &g)
            .iter()
            .all(|p| (p.x - 40.3).abs() < 0.5 && p.y > -0.1)
    );
}

/// The curtain out of `fabric`.
fn curtain_of(fabric: Fabric) -> Garment {
    let held = |p: Vec3| if p.y > 0.999 { 0.0 } else { f32::INFINITY };
    sew(&curtain().0, held, vec![], fabric)
}

#[test]
fn what_is_carried_along_lags_and_twists_less() {
    // it runs ahead and turns: how far the hem gets at most from where it would hang
    let place = |k: usize| {
        let t = k as f32 * FRAME;
        let turn = Quat::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), 3.0 * t);
        Xform::new(Vec3::new(0.0, 0.0, 4.0 * t), turn)
    };
    let lag = |carried: f32| {
        let g = curtain_of(Fabric {
            carried,
            ..Fabric::default()
        });
        let mut cloth = Cloth::default();
        let hem = Vec3::new(0.6, 0.0, 0.0);
        let off = |k: usize| {
            run(&mut cloth, &g, |_| place(k), 1, STILL);
            (*places(&cloth, &g).last().unwrap() - place(k).apply(hem)).length()
        };
        (0..60).map(off).fold(0.0, det::max)
    };
    let [free, most, all] = [0.0, 0.7, 1.0].map(lag);
    assert!(
        free > 0.4 && most < 0.8 * free && all < most,
        "{free} {most} {all}"
    );
}

#[test]
fn a_heap_of_cloth_does_not_pass_through_itself() {
    // two thirds of it come down on the floor
    let around = Around {
        floor: 0.65,
        ..air(STILL)
    };
    let sunk = |apart: f32| {
        let g = curtain_of(Fabric {
            apart,
            ..Fabric::default()
        });
        let mut cloth = Cloth::default();
        for _ in 0..180 {
            cloth.step(&g, &skeleton(), &[Xform::IDENTITY; 2], FRAME, &around);
        }
        let (at, rest) = (places(&cloth, &g), curtain().0);
        // one corner of each cell
        let mut deep = 0;
        for i in (0..at.len()).step_by(6) {
            for j in (0..i).step_by(6) {
                let near = (at[i] - at[j]).length() < 0.012;
                deep += usize::from(near && (rest[i] - rest[j]).length() > 0.05);
            }
        }
        deep
    };
    let [through, over] = [0.0, 0.02].map(sunk);
    assert!(through > 40 && over * 5 < through, "{through} {over}");
}

#[test]
fn wind_from_below_and_a_headstand_turn_a_short_leash_over() {
    // 40 cm that may leave their place by 15 cm, but for the way over where they are held
    let corners = grid(16, 16, |u, v| {
        Vec3::new(0.025 * u as f32 - 0.2, 0.4 - 0.025 * v as f32, 0.0)
    });
    let g = dress(&corners, |p| if p.y > 0.399 { 0.0 } else { 0.15 }, vec![]);
    let end = |cloth: &Cloth| places(cloth, &g).last().unwrap().y;
    let mut cloth = Cloth::default();
    run(&mut cloth, &g, |_| Xform::IDENTITY, 120, STILL);
    assert!(end(&cloth) < 0.03, "{}", end(&cloth));
    let below = Vec3::new(0.0, 9.0, 0.0);
    run(&mut cloth, &g, |_| Xform::IDENTITY, 120, below);
    assert!(end(&cloth) > 0.5, "{}", end(&cloth));
    run(&mut cloth, &g, |_| Xform::IDENTITY, 180, STILL);
    assert!(end(&cloth) < 0.03, "{}", end(&cloth));

    let over = |k: usize| {
        let angle = 0.05 * k as f32;
        let axis = Vec3::new(1.0, 0.0, 0.0);
        Xform::new(
            Vec3::default(),
            Quat::from_axis_angle(axis, det::min(angle, core::f32::consts::PI)),
        )
    };
    run(&mut cloth, &g, over, 240, STILL);
    // held at -0.4 now
    assert!(end(&cloth) < -0.7, "{}", end(&cloth));
}

#[test]
fn a_curtain_too_long_lies_on_the_floor() {
    let (_, g) = curtain();
    let mut cloth = Cloth::default();
    let around = Around {
        floor: 0.3,
        ..Around::default()
    };
    for _ in 0..180 {
        cloth.step(&g, &skeleton(), &[Xform::IDENTITY; 2], FRAME, &around);
        assert!(places(&cloth, &g).iter().all(|p| p.y > 0.3));
    }
}

#[test]
fn a_train_follows_over_the_floor_without_stretching() {
    let (corners, g) = curtain();
    let ground = Around {
        floor: 0.6,
        ..Around::default()
    };
    let mut cloth = Cloth::default();
    let step = |cloth: &mut Cloth, z: f32| {
        let place = Xform::at(Vec3::new(0.0, 0.0, z));
        cloth.step(&g, &skeleton(), &[place; 2], FRAME, &ground);
    };
    for _ in 0..120 {
        step(&mut cloth, 0.0);
    }
    // carried off at 1.5 m a second, the end that lies on the floor is drawn along
    for k in 0..120 {
        step(&mut cloth, 0.025 * k as f32);
        let at = places(&cloth, &g);
        let long = (*at.last().unwrap() - at[0]).length()
            / (corners[corners.len() - 1] - corners[0]).length();
        assert!(long < 1.05, "stretched {long} times");
    }
    let end = *places(&cloth, &g).last().unwrap();
    assert!(end.y < 0.65 && end.z > 1.8, "{end:?}");
}

#[test]
fn a_cloth_lies_on_a_block_and_hangs_down_its_side() {
    let corners = grid(24, 24, |u, v| {
        Vec3::new(0.025 * u as f32, 1.0, 0.025 * v as f32)
    });
    let g = dress(
        &corners,
        |p| if p.z < 0.001 { 0.0 } else { f32::INFINITY },
        vec![],
    );
    let block = Block::new(Vec3::new(-1.0, 0.0, -1.0), Vec3::new(2.0, 0.95, 0.3));
    let around = Around {
        blocks: &[block],
        ..Around::default()
    };
    let mut cloth = Cloth::default();
    for _ in 0..240 {
        cloth.step(&g, &skeleton(), &[Xform::IDENTITY; 2], FRAME, &around);
    }
    let at = places(&cloth, &g);
    let inside = |p: &&Vec3| p.y < block.high.y && p.z < block.high.z;
    assert_eq!(at.iter().filter(inside).count(), 0);
    let end = at.last().unwrap();
    assert!(end.y < 0.8 && end.z < 0.4, "{end:?}");
}

#[test]
fn a_cloak_stays_down_when_its_wearer_bends() {
    let (_, g) = curtain();
    let mut cloth = Cloth::default();
    run(&mut cloth, &g, |_| Xform::IDENTITY, 120, STILL);
    // The back turns to level about the shoulders in a third of a second; the cloak hangs on.
    let bent = |k: usize| {
        let turn = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), 0.075 * k.min(20) as f32);
        let shoulders = Vec3::new(0.0, 1.0, 0.0);
        Xform::new(shoulders - turn.rotate(shoulders), turn)
    };
    for k in 0..60 {
        run(&mut cloth, &g, |_| bent(k), 1, STILL);
        let end = places(&cloth, &g).last().unwrap().y;
        assert!(end < 0.15, "picture {k}: {end}");
    }
}

#[test]
fn a_cloth_stays_over_the_one_below_it() {
    // two sheets 3 cm apart; the wind blows the outer one (+z) against the inner one
    let sheet = |z: f32| {
        // clockwise seen from +z, which is outside
        let corners = grid(24, 40, |u, v| {
            Vec3::new(0.025 * u as f32, 1.0 - 0.025 * v as f32, z)
        });
        let out = |p: Vec3| if p.y > 0.999 { 0.0 } else { f32::INFINITY };
        dress(&corners, out, vec![])
    };
    let (inner, outer) = (sheet(0.0), sheet(0.03));
    let mut cloths = [Cloth::default(), Cloth::default()];
    for _ in 0..240 {
        let (below, rest) = cloths.split_at_mut(1);
        let at = [Xform::IDENTITY; 2];
        below[0].step(&inner, &skeleton(), &at, FRAME, &air(STILL));
        let wind = air(Vec3::new(0.0, 0.0, -5.0));
        rest[0].step_over(&Serial, &outer, &skeleton(), &at, FRAME, &wind, below);
        let off = places(&rest[0], &outer)
            .iter()
            .map(|p| p.z)
            .fold(f32::MAX, det::min);
        assert!(off > 0.0, "{off}");
    }
}

#[test]
fn a_cloth_stays_over_what_is_tight() {
    // a shirt that does not move by itself, 3 cm below a sheet blown against it; wider on all
    // sides, for the wind also shifts the sheet's edges
    let sheet = |z: f32, wider: f32| {
        grid(24, 40, |u, v| {
            let (u, v) = (u as f32 - 12.0, v as f32 - 20.0);
            Vec3::new(0.025 * u, -0.025 * v, 0.0) * (1.0 + wider) + Vec3::new(0.0, 0.5, z)
        })
    };
    let shirt = sheet(0.0, 0.3);
    let shirt = Tight::new(&shirt, &vec![Binding::rigid(0); shirt.len()], Tight::FINE);
    let out = |p: Vec3| if p.y > 0.999 { 0.0 } else { f32::INFINITY };
    let outer = dress(&sheet(0.03, 0.0), out, vec![]);
    let lowest = |with: bool| {
        let (mut tight, mut cloth) = (Cloth::default(), Cloth::default());
        let mut low = f32::MAX;
        for _ in 0..240 {
            let at = [Xform::IDENTITY; 2];
            tight.lie(&shirt, &at);
            let below = if with {
                core::slice::from_ref(&tight)
            } else {
                &[]
            };
            let wind = air(Vec3::new(0.0, 0.0, -5.0));
            cloth.step_over(&Serial, &outer, &skeleton(), &at, FRAME, &wind, below);
            let off = places(&cloth, &outer);
            low = off.iter().map(|p| p.z).fold(low, det::min);
        }
        low
    };
    let (with, without) = (lowest(true), lowest(false));
    assert!(with > 0.0 && without < -0.1, "{with} {without}");
}

/// A fine sheet of 1 m that something tight has at height `z`, facing `up` along z.
fn wall(z: f32, up: f32) -> Tight {
    let sheet = grid(80, 80, |u, v| {
        Vec3::new(up * (0.0125 * u as f32 - 0.5), 0.5 - 0.0125 * v as f32, z)
    });
    Tight::new(&sheet, &vec![Binding::rigid(0); sheet.len()], Tight::FINE)
}

/// A coarse curtain before it: threads of 5 cm.
fn coarse(z: f32) -> Garment {
    let corners = grid(10, 14, |u, v| {
        Vec3::new(0.05 * u as f32 - 0.25, 0.4 - 0.05 * v as f32, z)
    });
    let out = |p: Vec3| if p.y > 0.399 { 0.0 } else { f32::INFINITY };
    dress(&corners, out, vec![])
}

#[test]
fn a_fine_ball_does_not_come_through_a_coarse_cloth() {
    // a ball as wide as a triangle comes towards the cloth and leaves again
    let radius = 0.03;
    let ball = grid(24, 12, |u, v| {
        let (s, c) = det::sin_cos(u as f32 * core::f32::consts::TAU / 24.0);
        let (y, r) = det::sin_cos((0.5 - v as f32 / 12.0) * core::f32::consts::PI);
        Vec3::new(s * r, y, c * r) * radius
    });
    let ball = Tight::new(&ball, &vec![Binding::rigid(0); ball.len()], Tight::FINE);
    let g = coarse(0.02);
    let deepest = |with: bool| {
        let (mut tight, mut cloth) = (Cloth::default(), Cloth::default());
        let mut deepest = f32::MAX;
        for k in 0..180 {
            let out = 0.04 - 0.06 * det::cos(k as f32 * 0.07);
            // beside the threads, in the middle of a triangle
            let middle = Vec3::new(0.0167, 0.0667, out - radius);
            tight.lie(&ball, &[Xform::at(middle); 2]);
            let below = if with {
                core::slice::from_ref(&tight)
            } else {
                &[]
            };
            let at = [Xform::IDENTITY; 2];
            cloth.step_over(&Serial, &g, &skeleton(), &at, FRAME, &air(STILL), below);
            // the cloth where the tip is
            let at = places(&cloth, &g);
            let over = at.as_chunks::<3>().0.iter().filter_map(|&[a, b, c]| {
                let (ab, ac, off) = (b - a, c - a, middle - a);
                let area = ab.x * ac.y - ab.y * ac.x;
                let u = (off.x * ac.y - off.y * ac.x) / area;
                let v = (ab.x * off.y - ab.y * off.x) / area;
                let hit = u >= 0.0 && v >= 0.0 && u + v <= 1.0;
                hit.then_some(a.z + ab.z * u + ac.z * v - out)
            });
            deepest = det::min(deepest, over.fold(f32::MIN, det::max));
        }
        deepest
    };
    let (with, without) = (deepest(true), deepest(false));
    assert!(with > -0.004 && without < -0.05, "{with} {without}");
}

#[test]
fn a_cloth_squeezed_from_both_sides_does_not_fly_off() {
    let g = coarse(0.0);
    let mut below = [Cloth::default(), Cloth::default()];
    let mut cloth = Cloth::default();
    for k in 0..180 {
        // the walls meet and pass each other by 2 cm: there is no room at all
        let near = 0.02 + 0.03 * det::cos(k as f32 * 0.1);
        for (b, side) in below.iter_mut().zip([-1.0, 1.0]) {
            b.lie(&wall(side * near, -side), &[Xform::IDENTITY; 2]);
        }
        let at = [Xform::IDENTITY; 2];
        cloth.step_over(&Serial, &g, &skeleton(), &at, FRAME, &air(STILL), &below);
        for p in places(&cloth, &g) {
            let fine = p.z.abs() < 0.08 && p.x.abs() < 0.35 && p.y > -0.4 && p.y < 0.45;
            assert!(fine, "picture {k}: {p:?}");
        }
    }
}

#[test]
fn a_ball_presses_a_cloth_to_what_is_below_it_and_lets_it_go() {
    let g = coarse(0.06);
    let radius = 0.1;
    let (mut tight, mut cloth) = (Cloth::default(), Cloth::default());
    let from = Vec3::new(0.0, 0.05, 0.6);
    let mut was = from;
    let mut pressed = f32::MAX;
    for k in 0..180 {
        tight.lie(&wall(0.0, 1.0), &[Xform::IDENTITY; 2]);
        let touch = tight.stops([from, from - Vec3::new(0.0, 0.0, 2.0)], radius + 0.02);
        let touch = touch.expect("the wall is in its way");
        assert!((touch.z - 0.12).abs() < 0.002, "{touch:?}");
        let to = if k < 90 { touch } else { from };
        let step = to - was;
        let now = was + step * det::min(1.0, 0.03 / det::max(step.length(), 1e-6));
        let balls = [Ball {
            at: [was, now],
            radius,
        }];
        was = now;
        let around = Around {
            balls: &balls,
            ..air(STILL)
        };
        let at = [Xform::IDENTITY; 2];
        let below = core::slice::from_ref(&tight);
        cloth.step_over(&Serial, &g, &skeleton(), &at, FRAME, &around, below);
        for p in places(&cloth, &g) {
            assert!(p.z > -0.005, "picture {k}: through the wall {p:?}");
            let far = (p - now).length();
            assert!(far > radius - 0.01, "picture {k}: in the ball {far}");
            if k == 89 {
                pressed = det::min(pressed, p.z);
            }
        }
    }
    assert!(pressed < 0.03, "{pressed}");
    // from inside it finds the way out
    let out = tight.free(Vec3::new(0.0, 0.0, 0.05), radius);
    assert!(out.z > radius * 0.98, "{out:?}");
}

#[test]
fn hair_falls_over_a_cloak() {
    // a plait in front of a sheet that hangs still, blown against it
    let joints = (0..5).map(|k| Joint {
        parent: (k as u16).checked_sub(1),
        rest: Xform::at(match k {
            0 => Vec3::new(0.3, 1.0, 0.02),
            _ => Vec3::new(0.0, -0.1, 0.0),
        }),
    });
    let head = Skeleton::new(joints.collect()).unwrap();
    let chain = Chain {
        joints: vec![0, 1, 2, 3, 4],
        link: None,
        stiffness: 1.0,
        damping: 2.0,
        air: 1.0,
    };
    let sheet = grid(24, 40, |u, v| {
        Vec3::new(0.025 * u as f32, 1.0 - 0.025 * v as f32, 0.0)
    });
    let sheet = Tight::new(&sheet, &vec![Binding::rigid(0); sheet.len()], Tight::FINE);
    let mut cloak = Cloth::default();
    cloak.lie(&sheet, &[Xform::IDENTITY]);
    let lowest = |cloths: &[Cloth]| {
        let mut swing = Swing::new(&head, vec![chain.clone()], vec![], 0.01).unwrap();
        let (mut low, mut pose) = (f32::MAX, Vec::new());
        for _ in 0..240 {
            head.rest_pose(&mut pose);
            let wind = air(Vec3::new(0.0, 0.0, -5.0));
            swing.step_over(
                &head,
                &mut pose,
                Xform::IDENTITY,
                FRAME,
                &wind,
                cloths.iter(),
            );
            let mut at = Xform::IDENTITY;
            for x in &pose {
                at = at.then(*x);
                low = det::min(low, at.translation.z);
            }
        }
        low
    };
    let (with, without) = (lowest(core::slice::from_ref(&cloak)), lowest(&[]));
    assert!(with > 0.0 && without < -0.03, "{with} {without}");
}

#[test]
fn what_is_round_does_not_come_through_between_the_joints_of_hair() {
    // a plait of one long piece hangs over a ridge halfway down it
    let joints = (0..3).map(|k| Joint {
        parent: (k as u16).checked_sub(1),
        rest: Xform::at(match k {
            0 => Vec3::new(0.3, 1.0, 0.02),
            _ => Vec3::new(0.0, -0.2, 0.0),
        }),
    });
    let head = Skeleton::new(joints.collect()).unwrap();
    let chain = Chain {
        joints: vec![0, 1, 2],
        link: None,
        stiffness: 1.0,
        damping: 5.0,
        air: 0.0,
    };
    let ridge = grid(24, 40, |u, v| {
        let y = 1.0 - 0.0125 * v as f32;
        let up = det::max(1.0 - (y - 0.7).abs() / 0.06, 0.0);
        Vec3::new(0.025 * u as f32, y, 0.05 * up)
    });
    let ridge = Tight::new(&ridge, &vec![Binding::rigid(0); ridge.len()], Tight::FINE);
    let mut body = Cloth::default();
    body.lie(&ridge, &[Xform::IDENTITY]);
    let mut swing = Swing::new(&head, vec![chain], vec![], 0.01).unwrap();
    let mut pose = Vec::new();
    for _ in 0..240 {
        head.rest_pose(&mut pose);
        let below = core::iter::once(&body);
        swing.step_over(&head, &mut pose, Xform::IDENTITY, FRAME, &air(STILL), below);
    }
    let one = pose[0].then(pose[1]);
    let two = one.then(pose[2]);
    let middle = (one.translation + two.translation) * 0.5;
    assert!(middle.z > 0.03, "{middle:?}");
}

#[test]
fn what_is_no_garment_says_so() {
    let corners = grid(1, 1, |u, v| Vec3::new(u as f32, v as f32, 0.0));
    let make = |joint, freedom: &[f32]| {
        let bindings = [Binding::rigid(joint); 6];
        let fabric = Fabric::default();
        let g = Garment::new(&skeleton(), &corners, &bindings, freedom, vec![], fabric);
        g.map_err(|e| e.code.as_str().to_owned()).err()
    };
    let no = Some("knorke.animation.garment".to_owned());
    assert_eq!(make(0, &[0.0; 6]), None);
    assert_eq!(make(0, &[1.0; 6]), no, "nothing holds it");
    assert_eq!(make(7, &[0.0; 6]), no);
    assert_eq!(make(0, &[0.0; 5]), no);
}

#[test]
fn soaked_cloth_flutters_less_sticks_to_what_is_below_and_dries() {
    let (_, g) = curtain();
    let blown = |wet: f32| {
        let mut cloth = Cloth::default();
        cloth.soak(&g, |_| wet);
        run(
            &mut cloth,
            &g,
            |_| Xform::IDENTITY,
            180,
            Vec3::new(0.0, 0.0, 6.0),
        );
        places(&cloth, &g).last().unwrap().z
    };
    let [dry, damp, wet] = [0.0, 0.5, 1.0].map(blown);
    assert!(damp < 0.9 * dry && wet < 0.75 * dry, "{dry} {damp} {wet}");
    // a wall 25 mm behind it
    let wall = grid(48, 80, |u, v| {
        Vec3::new(0.0125 * u as f32, 1.0 - 0.0125 * v as f32, -0.025)
    });
    let bindings = vec![Binding::rigid(0); wall.len()];
    let tight = Tight::new(&wall, &bindings, Tight::FINE);
    let mut below = [Cloth::default()];
    let mut cloth = Cloth::default();
    let mut hang = |wet: f32| {
        cloth.soak(&g, |_| wet);
        for _ in 0..240 {
            let pose = [Xform::IDENTITY; 2];
            below[0].lie(&tight, &pose);
            cloth.step_over(&Serial, &g, &skeleton(), &pose, FRAME, &air(STILL), &below);
        }
        let at = places(&cloth, &g);
        let low = at.iter().map(|p| p.y).fold(f32::MAX, det::min);
        let middle = at.iter().map(|p| p.z).sum::<f32>() / at.len() as f32;
        (middle, low)
    };
    let [dry, wet, again] = [0.0, 1.0, 0.0].map(&mut hang);
    assert!(wet.0 < dry.0 - 0.005 && wet.0 > -0.025, "{dry:?} {wet:?}");
    // it hangs down all the same, and lets go
    assert!(wet.1 < 0.03 && again.0 > wet.0 + 0.002, "{wet:?} {again:?}");
}

#[test]
fn a_cloth_follows_what_gives_way_below_it() {
    let g = coarse(0.06);
    let far = |gives: f32| {
        let (mut tight, mut cloth) = (Cloth::default(), Cloth::default());
        for _ in 0..180 {
            let wall = wall(0.08, 1.0);
            tight.lie(&wall, &[Xform::IDENTITY; 2]);
            tight.give(&wall, |p, n, on| p - n * (gives * on.weights[0]));
            let at = [Xform::IDENTITY; 2];
            let below = core::slice::from_ref(&tight);
            cloth.step_over(&Serial, &g, &skeleton(), &at, FRAME, &air(STILL), below);
        }
        let at = places(&cloth, &g);
        let low = at.iter().filter(|p| p.y < 0.1);
        low.map(|p| p.z).fold(f32::MAX, det::min)
    };
    let (firm, soft) = (far(0.0), far(0.04));
    assert!(firm > 0.075 && soft < firm - 0.015, "{firm} {soft}");
}
