//! Replays the JS reference traces (`reference/*.json`, written by `reference/dump.mjs` from
//! git HEAD of `src/model`) and compares every output value.

use knorke_touch::zone_profiles::{ProfileOverride, ZoneProfiles};
use knorke_touch::{Flat, Model, Options, ParamValue, Params, StepInput};
use serde_json::Value;
use std::collections::BTreeMap;

const TRACES: &[&str] = &[
    "forearm-stroke",
    "regions",
    "genital-zones",
    "vibration",
    "overload",
    "climax-long",
    "mental-orgasm",
    "ablation-no-adaptation",
    "ablation-no-habituation",
    "ablation-no-prediction",
    "ablation-no-context",
    "ablation-no-regulation",
    "ablation-multisensory",
    "texture-attention",
    "prediction-pressure",
    "resume-plateau",
    "reaction-pattern",
    "divided-attention",
    "varying-dt",
    "profiles-and-types",
];

fn load(name: &str) -> Value {
    let path = format!("{}/reference/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(&path).expect(&path)).expect("json")
}

fn profiles(v: &Value) -> ZoneProfiles {
    let mut m = BTreeMap::new();
    for (zone, p) in v.as_object().expect("zoneProfiles object") {
        let mut o = ProfileOverride::default();
        for (k, v) in p.as_object().expect("profile object") {
            if k == "wanted" {
                o.wanted = Some(v.as_bool());
            } else {
                assert!(o.set_num(k, v.as_f64().expect("number")), "profile key {k}");
            }
        }
        m.insert(zone.clone(), o);
    }
    ZoneProfiles(m)
}

fn params(v: &Value) -> Params {
    let mut p = Params::default();
    for (k, v) in v.as_object().expect("object") {
        let value = match v {
            Value::Number(n) => ParamValue::Num(n.as_f64().expect("f64")),
            Value::Bool(b) => ParamValue::Bool(*b),
            Value::String(s) => ParamValue::Str(s.clone()),
            Value::Null => ParamValue::Null,
            Value::Object(_) if k == "zoneProfiles" => ParamValue::Profiles(profiles(v)),
            _ => panic!("unsupported value for {k}"),
        };
        p.set(k, value).unwrap_or_else(|e| panic!("{e}"));
    }
    p
}

fn step_input(v: &Value) -> StepInput {
    match v {
        Value::Array(a) => StepInput::Legacy(a.iter().map(params).collect()),
        Value::Object(o) => StepInput::Structured {
            contacts: o["contacts"]
                .as_array()
                .expect("contacts")
                .iter()
                .map(params)
                .collect(),
            person: o.get("person").map(params).unwrap_or_default(),
            situation: o.get("situation").map(params).unwrap_or_default(),
        },
        _ => panic!("bad input"),
    }
}

fn options(v: &Value) -> Options {
    let mut o = Options::default();
    for (k, v) in v.as_object().expect("options") {
        match k.as_str() {
            "adaptation" => o.adaptation = v.as_bool().unwrap(),
            "habituation" => o.habituation = v.as_bool().unwrap(),
            "prediction" => o.prediction = v.as_bool().unwrap(),
            "context" => o.context = v.as_bool().unwrap(),
            "regulation" => o.regulation = v.as_bool().unwrap(),
            "pressureResponse" => o.pressure_response = v.as_f64().unwrap(),
            "movementResponse" => o.movement_response = v.as_f64().unwrap(),
            "vibrationResponse" => o.vibration_response = v.as_f64().unwrap(),
            "resumePlateau" => o.resume_plateau = v.as_bool().unwrap(),
            "pausePersistence" => o.pause_persistence = v.as_f64().unwrap(),
            "useContactDistraction" => o.use_contact_distraction = v.as_bool().unwrap(),
            "multisensoryNovelty" => o.multisensory_novelty = v.as_bool().unwrap(),
            "seed" => o.seed = v.as_f64().unwrap(),
            _ => panic!("option {k}"),
        }
    }
    o
}

/// JS value as written by dump.mjs (NaN, ±Infinity and -0 as strings).
fn decode(v: &Value) -> Option<Flat> {
    Some(match v {
        Value::String(s) if s == "~" => return None,
        Value::String(s) => match s.as_str() {
            "NaN" => Flat::Num(f64::NAN),
            "Infinity" => Flat::Num(f64::INFINITY),
            "-Infinity" => Flat::Num(f64::NEG_INFINITY),
            "-0" => Flat::Num(-0.0),
            _ => Flat::Str(s.clone()),
        },
        Value::Number(n) => Flat::Num(n.as_f64().unwrap()),
        Value::Bool(b) => Flat::Bool(*b),
        Value::Null => Flat::Null,
        _ => panic!("nested value"),
    })
}

#[derive(Default)]
struct Stats {
    values: usize,
    differing: usize,
    max_abs: f64,
    worst: String,
    errors: Vec<String>,
}

impl Stats {
    fn num(&mut self, what: &str, js: f64, rs: f64) {
        self.values += 1;
        let same = js.to_bits() == rs.to_bits() || (js.is_nan() && rs.is_nan());
        if !same {
            self.differing += 1;
            let d = (js - rs).abs();
            if d.is_nan() || d > self.max_abs {
                self.max_abs = d;
                self.worst = format!("{what}: js {js:e} rs {rs:e}");
            }
        }
    }
    fn other(&mut self, what: &str, js: &Flat, rs: Option<&Flat>) {
        match (js, rs) {
            (Flat::Num(a), Some(Flat::Num(b))) => self.num(what, *a, *b),
            (a, Some(b)) if a == b => self.values += 1,
            _ => {
                if self.errors.len() < 20 {
                    self.errors.push(format!("{what}: js {js:?} rs {rs:?}"));
                }
            }
        }
    }
}

fn run(name: &str) -> Stats {
    let file = load(name);
    let mut model = Model::new(options(&file["options"]));
    let paths: Vec<&str> = file["paths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    let mut samples = file["samples"].as_array().unwrap().iter().peekable();
    let track = |k: &str| -> Vec<f64> {
        file["track"][k]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| match decode(v) {
                Some(Flat::Num(n)) => n,
                other => panic!("track {other:?}"),
            })
            .collect()
    };
    let tracks: Vec<(&str, Vec<f64>)> = [
        "time",
        "sexualSubjective",
        "charge",
        "genitalResponse",
        "valence",
    ]
    .into_iter()
    .map(|k| (k, track(k)))
    .collect();
    let mut stats = Stats::default();
    let mut i = 0usize;
    for seg in file["segments"].as_array().unwrap() {
        let dt = seg["dt"].as_f64().unwrap();
        let input = step_input(&seg["input"]);
        let background = seg.get("background").map(params).unwrap_or_default();
        for _ in 0..seg["steps"].as_u64().unwrap() {
            let out = model
                .step(&input, dt, &background)
                .unwrap_or_else(|e| panic!("{name} step {i}: {e}"));
            for (k, values) in &tracks {
                let rs = match *k {
                    "time" => out.time,
                    "sexualSubjective" => out.sexual_subjective,
                    "charge" => out.climax.charge,
                    "genitalResponse" => out.genital_response,
                    _ => out.valence,
                };
                stats.num(&format!("{name}[{i}].{k}"), values[i], rs);
            }
            if samples
                .peek()
                .is_some_and(|s| s["i"].as_u64() == Some(i as u64))
            {
                let sample = samples.next().unwrap();
                let flat: BTreeMap<String, Flat> = out.flatten().into_iter().collect();
                let mut seen = 0;
                for (p, v) in paths.iter().zip(sample["v"].as_array().unwrap()) {
                    let what = format!("{name}[{i}].{p}");
                    match decode(v) {
                        None => {
                            if flat.contains_key(*p) {
                                stats.errors.push(format!("{what}: only in Rust"));
                            }
                        }
                        Some(js) => {
                            seen += 1;
                            stats.other(&what, &js, flat.get(*p));
                        }
                    }
                }
                if seen != flat.len() {
                    let extra: Vec<&String> = flat
                        .keys()
                        .filter(|k| !paths.contains(&k.as_str()))
                        .take(5)
                        .collect();
                    stats.errors.push(format!(
                        "{name}[{i}]: Rust has {} values, JS {seen}; extra {extra:?}",
                        flat.len()
                    ));
                }
            }
            i += 1;
        }
    }
    stats
}

#[test]
fn matches_js_reference() {
    let mut total = Stats::default();
    for name in TRACES {
        let s = run(name);
        println!(
            "{name:24} {:>7} values, {:>5} differ, max |Δ| {:e} {}",
            s.values, s.differing, s.max_abs, s.worst
        );
        for e in &s.errors {
            println!("  ERROR {e}");
        }
        total.values += s.values;
        total.differing += s.differing;
        if s.max_abs > total.max_abs {
            total.max_abs = s.max_abs;
            total.worst = s.worst.clone();
        }
        total.errors.extend(s.errors);
    }
    println!(
        "TOTAL {} values, {} differ, max |Δ| {:e} ({})",
        total.values, total.differing, total.max_abs, total.worst
    );
    assert!(
        total.errors.is_empty(),
        "{} structural mismatches",
        total.errors.len()
    );
    assert_eq!(total.differing, 0, "values not bit-identical");
}

#[test]
fn experiments_match_js() {
    let file = load("experiments");
    let ex = knorke_touch::experiments::experiments().unwrap();
    let rows = file["rows"].as_array().unwrap();
    assert_eq!(rows.len(), ex.rows.len());
    for (js, rs) in rows.iter().zip(&ex.rows) {
        assert_eq!(js["name"].as_str().unwrap(), rs.name);
        assert_eq!(js["criterion"].as_str().unwrap(), rs.criterion);
        assert_eq!(js["pass"].as_bool().unwrap(), rs.pass, "{}", rs.name);
        for (k, v) in [
            ("control", rs.control),
            ("effect", rs.effect),
            ("delta", rs.delta),
        ] {
            let Some(Flat::Num(j)) = decode(&js[k]) else {
                panic!()
            };
            assert_eq!(j.to_bits(), v.to_bits(), "{} {k}: js {j} rs {v}", rs.name);
        }
        println!("{:45} pass={} effect={}", rs.name, rs.pass, rs.effect);
    }
    let sweep = file["sweep"].as_array().unwrap();
    for (js, rs) in sweep.iter().zip(&ex.sweep) {
        assert_eq!(js["ct"].as_f64().unwrap().to_bits(), rs.ct.to_bits());
        assert_eq!(
            js["valence"].as_f64().unwrap().to_bits(),
            rs.valence.to_bits()
        );
    }
}
