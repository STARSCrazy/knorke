//! Offline playback of deterministic Knorke simulations.
mod scenes;
use knorke_integration::physics::detail::cluster;
use knorke_math::Vec3;
use knorke_types::Seed;
use scenes::{ALL, Lab, R, TICKS};
use std::{
    env, fs,
    io::{self, BufWriter, Write},
    path::PathBuf,
};

fn main() -> io::Result<()> {
    let dir = env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| "target/grain-lab".into());
    fs::create_dir_all(&dir)?;
    let gpu = include_str!("gpu.html").replace("/*WGSL*/", include_str!("sand.wgsl"));
    fs::write(dir.join("gpu.html"), gpu)?;
    let wasm = env::args_os()
        .nth(2)
        .map(fs::read)
        .transpose()?
        .unwrap_or_default();
    let mut out = BufWriter::new(fs::File::create(dir.join("index.html"))?);
    let viewer = include_str!("viewer.html").replace("/*MATERIALS*/", include_str!("materials.js"));
    let (page, script) = viewer.split_once("/*DATA*/").unwrap();
    writeln!(out, "{page}const liveModule={wasm:?};const samples=[")?;
    for level in [1, 2, 3, 4, 8] {
        write!(out, "[")?;
        for p in cluster(Seed(173), Vec3::ZERO, R, level) {
            write!(
                out,
                "{},{},{},{},",
                p.position.x, p.position.y, p.position.z, p.radius
            )?;
        }
        writeln!(out, "],")?;
    }
    writeln!(out, "];const takes=[")?;
    for scene in ALL {
        let mut lab = Lab::new(scene);
        let (name, caption, poster) = scene.info();
        writeln!(
            out,
            "{{name:{name:?},caption:{caption:?},poster:{poster},linked:{},frames:[",
            lab.linked
        )?;
        for tick in 0..TICKS {
            lab.step(tick, None);
            if tick % 2 == 0 {
                continue;
            }
            let tool = scene
                .obstacle(tick + 1)
                .map(|(p, r)| [p.x, p.y, p.z, r])
                .unwrap_or_default();
            write!(out, "[{:?},{},{},[", tool, lab.cracks, lab.g.bridge_count())?;
            for g in lab.g.particles() {
                let p = g.position * 1000.;
                assert!(p.length_squared().is_finite());
                write!(
                    out,
                    "{},{},{},",
                    p.x.round() as i32,
                    p.y.round() as i32,
                    p.z.round() as i32
                )?;
            }
            write!(out, "],[")?;
            for q in &lab.orientation {
                for v in [q.x, q.y, q.z, q.w] {
                    write!(out, "{},", (127. * v).round() as i8)?;
                }
            }
            write!(out, "],[")?;
            match scene {
                scenes::Scene::Vessel => {
                    for pair in lab.broken_glass() {
                        write!(out, "{pair},")?;
                    }
                }
                scenes::Scene::Cloth => {
                    for p in &lab.g.particles()[lab.linked..] {
                        for v in [p.velocity.x, p.velocity.y, p.velocity.z] {
                            write!(out, "{},", (v * 1000.).round() as i32)?;
                        }
                    }
                }
                _ => {}
            }
            writeln!(out, "]],")?;
        }
        writeln!(out, "]}},")?;
        println!(
            "{scene:?}: {} particles, {} of {} edges broken, {} wet contacts, height {:.3} m",
            lab.g.particles().len(),
            lab.cracks,
            lab.g.bonds().len(),
            lab.g.bridge_count(),
            lab.g
                .particles()
                .iter()
                .map(|p| p.position.z + R)
                .fold(0., knorke_math::det::max)
        );
    }
    writeln!(out, "];{script}")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use scenes::Scene;

    fn run(scene: Scene, end: u32) -> Lab {
        let mut lab = Lab::new(scene);
        for i in 0..end {
            lab.step(i, None);
        }
        lab
    }

    #[test]
    fn the_source_is_not_a_repeating_curtain() {
        let lab = run(Scene::Roll, 12);
        assert_eq!(lab.g.particles().len(), 96);
        let fresh = &lab.g.particles()[88..];
        assert!(fresh.iter().any(|g| g.velocity.z < -3.5));
        assert!(fresh.iter().any(|g| g.velocity.z > -3.));
        assert!(lab.orientation.iter().any(|q| q.w.abs() < 0.9));
    }

    #[test]
    fn rolling_controls_the_footprint() {
        let profile = |scene| {
            let lab = run(scene, TICKS);
            assert_eq!(lab.g.particles().len(), 1344);
            let height = lab
                .g
                .particles()
                .iter()
                .map(|g| g.position.z + R)
                .fold(0., knorke_math::det::max);
            let inside = lab
                .g
                .particles()
                .iter()
                .filter(|g| {
                    let p = g.position;
                    p.x * p.x + p.y * p.y < 1.2 * 1.2
                })
                .count();
            (inside, height)
        };
        let (near, high) = profile(Scene::Pour);
        let (loose, low) = profile(Scene::Roll);
        assert!(near > 2 * loose && high > 1.5 * low);
    }

    #[test]
    fn jelly_recovers_while_mud_spreads() {
        // Track the distance through the centre, independent of the block's rotation.
        let thickness = |lab: &Lab| {
            let p = lab.g.particles();
            p[955].position.distance(p[55].position)
        };
        let mut jelly = Lab::new(Scene::Jelly);
        let rest = thickness(&jelly);
        for i in 0..50 {
            jelly.step(i, None);
        }
        assert!(thickness(&jelly) < rest * 0.75);
        for i in 50..TICKS {
            jelly.step(i, None);
        }
        assert!((thickness(&jelly) - rest).abs() < 0.1 * rest);
        assert_eq!(jelly.cracks, 0);

        let mud = run(Scene::Mud, TICKS);
        assert!(mud.g.bridge_count() > mud.g.particles().len());
        assert!(mud.g.particles().iter().all(|g| g.position.z < 0.7));
        assert!(
            mud.g
                .particles()
                .iter()
                .filter(|g| g.position.x.abs() > 0.8)
                .count()
                > 100
        );
    }
    #[test]
    fn fracture_is_local_and_topology_changes() {
        let mut wall = run(Scene::Wall, 24);
        assert_eq!(wall.cracks, 0);
        assert_eq!(wall.g.particles(), Lab::new(Scene::Wall).g.particles());
        for i in 24..45 {
            wall.step(i, None);
            if let Some(first) = wall.g.fractures().first() {
                assert!(first.position.x.abs() < 0.5 && (first.position.z - 1.04).abs() < 0.5);
                break;
            }
        }
        assert!(wall.cracks > 0);
        // The masonry away from the impact must stay nearly planar.
        let hit = run(Scene::Wall, 44);
        let rest = Lab::new(Scene::Wall);
        let mut warp = 0.0;
        let mut ejected = 0;
        for (g, original) in hit.g.particles().iter().zip(rest.g.particles()) {
            if original.position.x.abs() > 0.85 {
                warp = knorke_math::det::max(warp, (g.position.y - original.position.y).abs());
            }
            if g.position.y > 0.25 {
                ejected += 1;
            }
        }
        assert!(
            warp < 0.035 && ejected >= 10,
            "warp={warp} ejected={ejected}"
        );
        let mut untouched = Lab::new(Scene::Wall);
        for t in 0..180 {
            untouched
                .g
                .step(
                    knorke_types::Tick(t),
                    1. / 60.,
                    6,
                    Vec3::new(0., 0., -9.81),
                    &mut [],
                    &mut knorke_observe::NoProbe,
                )
                .unwrap();
            assert!(
                untouched.g.fractures().is_empty(),
                "unloaded failure at tick {t}"
            );
        }
        let mut tear = run(Scene::Tear, 25);
        assert_eq!(tear.cracks, 0);
        for i in 25..130 {
            tear.step(i, None);
        }
        let mut groups = [0; 600];
        assert_eq!(tear.g.components(&mut groups).unwrap(), 2);
        assert_ne!(groups[0], groups[19]);
        let mut jar = run(Scene::Vessel, 26);
        assert_eq!(jar.cracks, 0);
        for i in 26..65 {
            jar.step(i, None);
        }
        assert!(jar.cracks > 0 && jar.cracks < jar.g.bonds().len());
        assert_eq!(jar.g.particles().len() - jar.linked, 800);
        assert!(
            jar.g.particles()[jar.linked..]
                .iter()
                .any(|g| g.position.x.abs() > 0.6)
        );
    }
    #[test]
    fn wet_imprint_survives_retraction() {
        let lab = run(Scene::Wet, 176);
        assert!(lab.g.bridge_count() > 0);
        let points = lab.g.particles();
        let height = |low: f32, high: f32| {
            points
                .iter()
                .filter_map(|g| {
                    let p = g.position;
                    (low..high)
                        .contains(&(p.x * p.x + p.y * p.y))
                        .then_some(p.z)
                })
                .fold(0., knorke_math::det::max)
        };
        assert!(height(0., 0.04) + R < height(0.25, 0.64));
    }
    #[test]
    fn glass_preserves_the_crack_pattern_on_recontact() {
        let mut jar = Lab::new(Scene::Vessel);
        let mut cuts = std::collections::BTreeSet::new();
        for tick in 0..TICKS {
            jar.step(tick, None);
            let current: std::collections::BTreeSet<_> = jar.broken_glass().collect();
            assert_eq!(current.len(), jar.cracks);
            assert!(cuts.is_subset(&current));
            cuts = current;
        }
        let mut ids = vec![0; jar.g.particles().len()];
        jar.g.components(&mut ids).unwrap();
        let mut pieces = std::collections::BTreeMap::new();
        for id in &ids[..jar.linked] {
            *pieces.entry(*id).or_insert(0) += 1;
        }
        assert!(pieces.values().filter(|&&n| n >= 3).count() >= 10);
        assert!(pieces.values().filter(|&&n| n == 1).count() < jar.linked / 10);
    }

    #[test]
    fn resting_glass_does_not_inherit_contact_spin() {
        let mut jar = run(Scene::Vessel, 180);
        let mut resting = 0;
        for tick in 180..TICKS {
            let previous = jar.orientation[..jar.linked].to_vec();
            jar.step(tick, None);
            resting = 0;
            for (i, before) in previous.iter().enumerate() {
                if jar.g.particles()[i].velocity.length() < 0.08 {
                    assert_eq!(*before, jar.orientation[i]);
                    resting += 1;
                }
            }
        }
        assert!(resting * 100 > jar.linked * 95);
    }
    #[test]
    fn cloth_catches_the_stream() {
        let mut cloth = Lab::new(Scene::Cloth);
        for tick in 0..TICKS {
            let before = cloth.g.particles().len();
            cloth.step(tick, None);
            let points = cloth.g.particles();
            if tick < 112 {
                assert!((3..=5).contains(&(points.len() - before)));
            }
            assert!(points[cloth.linked..].iter().all(|p| p.position.z < 2.6));
        }
        let points = cloth.g.particles();
        assert_eq!(points.len() - cloth.linked, 448);
        assert!(points[312].position.z < points[0].position.z);
        assert!(
            points[cloth.linked..]
                .iter()
                .filter(|p| p.position.z > 0.45)
                .count()
                > 400
        );
        assert_eq!(cloth.cracks, 0);
    }
}
