//! Print a tick trace of five reproducible contacts on a simple mesh.
use knorke_animation::Xform;
use knorke_integration::touch::{Contacts, Feeling, Region, Touch, Zone};
use knorke_math::Vec3;
use knorke_scene3d::{Mesh, Vertex};
use knorke_touch::Person;
use knorke_types::Seed;

fn main() {
    let patch = Mesh::new(&[(-1., -1.), (1., -1.), (0., 1.)].map(|(x, y)| Vertex {
        x,
        y,
        ..Vertex::default()
    }));
    let stroke = Touch {
        speed: 3.,
        ..Touch::hand(Region::Palm)
    };
    let tickle = Touch {
        force: 0.8,
        area: 2.,
        speed: 18.,
        rhythm: 4.,
        expected: 0.3,
        ..stroke
    };
    let cases = [
        (
            Person::relaxed(),
            Region::Chest,
            Touch::blow(Region::Palm, 40.),
            18,
        ),
        (Person::relaxed(), Region::Forearm, stroke, 360),
        (Person::relaxed(), Region::Neck, stroke, 120),
        (Person::cautious(), Region::Neck, stroke, 120),
        (Person::ticklish(), Region::Abdomen, tickle, 120),
    ];
    println!("case,tick,region,feel,withdraw,guard,stress,orient,valence,breath");
    for (id, (profile, region, input, length)) in cases.into_iter().enumerate() {
        let mut contacts = Contacts::default();
        let mut feeling = Feeling::new(profile, Seed(41));
        for tick in 0..540 {
            if (30..30 + length).contains(&tick) {
                contacts.add(Vec3::splat(0.), 0.01, input);
            }
            contacts.mesh(&patch, Xform::IDENTITY, &[], |_| Some(Zone::new(region)));
            let r = contacts.step(&mut feeling, &[], 1. / 60.).unwrap();
            let site = r.region.map_or("-", |v| v.key());
            println!(
                "{id},{tick},{site},{:?},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5}",
                r.feel, r.withdraw, r.guard, r.stress, r.orient, r.valence, r.breath
            );
        }
    }
}
