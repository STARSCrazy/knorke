//! Snapshot mid-run → restore into a fresh model → continue: identical output bits.
//! Also: a failing step leaves the state unchanged; bad snapshot data is rejected.

use knorke_touch::{Flat, Model, Options, ParamValue, Params, StepInput};
use knorke_types::{Reader, SnapshotBuf, restore};

fn contact(pairs: &[(&str, ParamValue)]) -> Params {
    let mut p = Params::default();
    for (k, v) in pairs {
        p.set(k, v.clone()).unwrap();
    }
    p
}

fn num(v: f64) -> ParamValue {
    ParamValue::Num(v)
}

fn scenario() -> (StepInput, Params) {
    let s = |v: &str| ParamValue::Str(v.into());
    let input = StepInput::Legacy(vec![
        contact(&[
            ("region", s("genital")),
            ("genitalZone", s("clitoralglans")),
            ("force", num(0.5)),
            ("speed", num(2.0)),
            ("rhythm", num(1.5)),
            ("vibration", num(0.6)),
            ("lubricant", num(0.5)),
        ]),
        contact(&[
            ("region", s("neck")),
            ("force", num(0.3)),
            ("speed", num(3.0)),
        ]),
    ]);
    let background = contact(&[
        ("sexualContext", num(0.9)),
        ("receptivity", num(0.9)),
        ("inhibition", num(0.05)),
        ("stress", num(0.05)),
        ("orgasmEnabled", ParamValue::Bool(true)),
        ("orgasmBuildSeconds", num(30.0)),
        ("orgasmThreshold", num(0.55)),
        ("responsiveEnabled", ParamValue::Bool(true)),
    ]);
    (input, background)
}

fn bits(out: &knorke_touch::Output) -> Vec<(String, u64)> {
    out.flatten()
        .into_iter()
        .map(|(k, v)| {
            let b = match v {
                Flat::Num(n) => n.to_bits(),
                Flat::Bool(b) => b as u64,
                Flat::Str(s) => s.len() as u64,
                Flat::Null => u64::MAX,
            };
            (k, b)
        })
        .collect()
}

#[test]
fn snapshot_restore_continues_bit_identically() {
    let (input, background) = scenario();
    let mut a = Model::new(Options::default());
    let mut events = 0;
    // Long enough to pass through an event, so the optional climax fields are set.
    for _ in 0..1500 {
        events += a.step(&input, 0.1, &background).unwrap().orgasm_event as u32;
    }
    assert!(events > 0, "scenario should reach an event");
    let mut buf = SnapshotBuf::new();
    buf.save(&a);
    let mut b = Model::new(Options::default());
    restore(&mut Reader::new(buf.bytes()), &mut b).unwrap();
    assert_eq!(a.state, b.state);
    for i in 0..600 {
        let dt = [0.1, 0.05, 0.2, 0.013][i % 4];
        let oa = a.step(&input, dt, &background).unwrap();
        let ob = b.step(&input, dt, &background).unwrap();
        assert_eq!(bits(&oa), bits(&ob), "step {i}");
    }
    let mut again = SnapshotBuf::new();
    again.save(&b);
    buf.clear();
    buf.save(&a);
    assert_eq!(buf.checksum(), again.checksum());
}

#[test]
fn pressure_preference_snapshot_roundtrip() {
    use knorke_touch::zone_profiles::{ProfileOverride, ZoneProfiles};
    for pressure_preference in [None, Some(-0.75)] {
        let mut profiles = ZoneProfiles::default();
        profiles.0.insert(
            "neck".into(),
            ProfileOverride {
                pressure_preference,
                pressure_limit: Some(12.0),
                wanted: Some(Some(true)),
                ..Default::default()
            },
        );
        let (input, mut background) = scenario();
        background
            .set("zoneProfiles", ParamValue::Profiles(profiles))
            .unwrap();
        let mut a = Model::default();
        a.step(&input, 0.1, &background).unwrap();
        let mut buf = SnapshotBuf::new();
        buf.save(&a);
        let mut b = Model::default();
        restore(&mut Reader::new(buf.bytes()), &mut b).unwrap();
        assert_eq!(a.state, b.state);
    }
}

#[test]
fn failed_step_leaves_state_unchanged() {
    let (input, background) = scenario();
    let mut m = Model::default();
    for _ in 0..20 {
        m.step(&input, 0.05, &background).unwrap();
    }
    let before = m.state.clone();
    assert_eq!(
        m.step(&input, 0.0, &background).unwrap_err().code,
        "knorke.touch.step.dt"
    );
    assert_eq!(
        m.step(&input, 0.25, &background).unwrap_err().code,
        "knorke.touch.step.dt"
    );
    let bad = StepInput::Legacy(vec![contact(&[
        ("region", ParamValue::Str("forearm".into())),
        ("contactType", ParamValue::Str("inner".into())),
    ])]);
    assert_eq!(
        m.step(&bad, 0.05, &background).unwrap_err().code,
        "knorke.touch.input.inner_contact"
    );
    let nan = StepInput::Legacy(vec![contact(&[("force", num(f64::NAN))])]);
    assert!(m.step(&nan, 0.05, &background).is_err());
    assert_eq!(m.state, before);
}

#[test]
fn bad_snapshot_data_is_rejected_without_panic() {
    let (input, background) = scenario();
    let mut m = Model::default();
    for _ in 0..50 {
        m.step(&input, 0.1, &background).unwrap();
    }
    let mut buf = SnapshotBuf::new();
    buf.save(&m);
    let bytes = buf.bytes().to_vec();
    let mut fresh = Model::default();
    // Every truncation and a sweep of corrupted bytes: errors, never panics.
    for n in 0..bytes.len() {
        let _ = restore(&mut Reader::new(&bytes[..n]), &mut fresh);
    }
    for i in (0..bytes.len()).step_by(7) {
        let mut b = bytes.clone();
        b[i] = b[i].wrapping_add(0x5b);
        let mut fresh = Model::default();
        let _ = restore(&mut Reader::new(&b), &mut fresh);
        // Whatever was restored must step without panicking.
        let _ = fresh.step(&input, 0.1, &background);
    }
    assert!(restore(&mut Reader::new(&bytes[..bytes.len() - 1]), &mut fresh).is_err());
}

#[test]
fn restores_version_one_before_texture_memory() {
    use knorke_types::{Snapshot, Writer};
    let (input, background) = scenario();
    let mut a = Model::new(Options::default());
    a.step(&input, 0.1, &background).unwrap();
    a.state.texture_by_site.0.clear();
    let mut bytes = Vec::new();
    a.save(&mut Writer::new(&mut bytes));
    // The empty map appended in v2 is a single length field.
    let mut suffix = Vec::new();
    Writer::new(&mut suffix).put_len(0);
    let mut old = Reader::new(bytes.strip_suffix(suffix.as_slice()).unwrap());
    let mut b = Model::new(Options::default());
    b.restore(1, &mut old).unwrap();
    assert_eq!(old.remaining(), 0);
    assert_eq!(b.state, a.state);
}
