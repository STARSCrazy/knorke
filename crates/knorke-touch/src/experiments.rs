//! Helper runs and self-tests over the model (JS `experiments.js`): `simulate`, `baseline`,
//! `experiments`. Software consistency checks, not empirical validation.

use crate::contact_processing::{self, Peripheral};
use crate::error::StepError;
use crate::model::{Model, Options, StepInput};
use crate::params::{Normal, ParamValue, Params, normalize};
use crate::systems::output::Output;

/// JS `simulate(input, seconds, options)`: one contact, steps of 0.05 s.
pub fn simulate(input: &Params, seconds: f64, options: Options) -> Result<Vec<Output>, StepError> {
    let mut model = Model::new(options);
    let steps = (seconds / 0.05).round() as usize;
    let frame = StepInput::Legacy(vec![input.clone()]);
    (0..steps)
        .map(|_| model.step(&frame, 0.05, &Params::default()))
        .collect()
}

/// JS `peripheral(input)` (exported from `input.js`): normalize, then peripheral channels.
pub fn peripheral(input: &Params) -> Result<Peripheral, StepError> {
    contact_processing::peripheral(&normalize(Normal::default().overlay(input))?, 1.0)
}

/// JS `{...defaults}` as loose parameters.
pub fn defaults() -> Params {
    let mut p = Params::default();
    Normal::default().visit(|k, v| {
        if v != ParamValue::Null {
            // Keys of `defaults` only; `site` is not one of them.
            let _ = p.set(k, v);
        } else if k == "regionPreference" {
            let _ = p.set(k, ParamValue::Null);
        }
    });
    p
}

/// One result row.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Name (German, as in JS).
    pub name: &'static str,
    /// Control value.
    pub control: f64,
    /// Effect value.
    pub effect: f64,
    /// `effect - control`.
    pub delta: f64,
    /// Criterion text.
    pub criterion: &'static str,
    /// Passed.
    pub pass: bool,
}

/// Speed sweep entry.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub struct SweepPoint {
    pub speed: f64,
    pub ct: f64,
    pub valence: f64,
}

/// JS `experiments()` result (rows and sweep; traces are not returned).
#[derive(Clone, Debug)]
pub struct Experiments {
    /// Result rows.
    pub rows: Vec<Row>,
    /// CT/valence over stroking speed.
    pub sweep: Vec<SweepPoint>,
}

fn with(base: &Params, f: impl FnOnce(&mut Params)) -> Params {
    let mut p = base.clone();
    f(&mut p);
    p
}

fn last(trace: &[Output]) -> &Output {
    &trace[trace.len() - 1]
}

/// JS `experiments()`.
pub fn experiments() -> Result<Experiments, StepError> {
    let mut rows = Vec::new();
    let mut add = |name, control: f64, effect: f64, criterion, pass| {
        rows.push(Row {
            name,
            control,
            effect,
            delta: effect - control,
            criterion,
            pass,
        })
    };
    let off = |f: fn(&mut Options)| {
        let mut o = Options::default();
        f(&mut o);
        o
    };
    let good = defaults();
    let bad = with(&good, |p| p.wanted = Some(false));
    let g = simulate(&good, 8.0, Options::default())?;
    let b = simulate(&bad, 8.0, Options::default())?;
    let ng = simulate(&good, 8.0, off(|o| o.context = false))?;
    let nb = simulate(&bad, 8.0, off(|o| o.context = false))?;
    let (g, b, ng, nb) = (last(&g), last(&b), last(&ng), last(&nb));
    add(
        "Kontext: Valenz erwünscht − unerwünscht",
        peripheral(&good)?.load - peripheral(&bad)?.load,
        g.valence - b.valence,
        "Effekt ≥ 0,40",
        g.valence - b.valence >= 0.4,
    );
    add(
        "Kontextablation: Valenzdifferenz",
        0.0,
        ng.valence - nb.valence,
        "Betrag < 1e−9",
        (ng.valence - nb.valence).abs() < 1e-9,
    );
    let fast = with(&good, |p| p.speed = Some(30.0));
    let speed3 = peripheral(&good)?;
    let speed30 = peripheral(&fast)?;
    add(
        "CT: 3 − 30 cm/s",
        speed3.load - speed30.load,
        speed3.ct - speed30.ct,
        "Effekt ≥ 0,15",
        speed3.ct - speed30.ct >= 0.15,
    );
    let v0 = peripheral(&with(&good, |p| p.vibration = Some(0.0)))?;
    let v1 = peripheral(&with(&good, |p| p.vibration = Some(0.8)))?;
    add(
        "Vibration: an − aus",
        0.0,
        v1.vib - v0.vib,
        "Effekt ≥ 0,15",
        v1.vib - v0.vib >= 0.15,
    );
    let press = with(&good, |p| {
        p.speed = Some(0.0);
        p.force = Some(1.0);
        p.area = Some(4.0);
    });
    let full = simulate(&press, 8.0, Options::default())?;
    let ab = simulate(&press, 8.0, off(|o| o.adaptation = false))?;
    let drop = |x: &[Output]| 1.0 - last(x).intensity / x[9].intensity;
    let sa_drop = |x: &[Output]| 1.0 - last(x).contacts[0].sa / x[9].contacts[0].sa;
    add(
        "Adaptation: SA-Abnahme 0,5 → 8 s",
        sa_drop(&ab),
        sa_drop(&full),
        "Effekt ≥ 0,10; Kontrolle < 0,01",
        sa_drop(&full) >= 0.1 && sa_drop(&ab).abs() < 0.01,
    );
    add(
        "Gesamtintensität: Abnahme 0,5 → 8 s",
        0.0,
        drop(&full),
        "Effekt ≥ 0,10",
        drop(&full) >= 0.1,
    );
    let selfp = with(&good, |p| {
        p.self_ = Some(true);
        p.prediction = Some(1.0);
    });
    let s = simulate(&selfp, 8.0, Options::default())?;
    let ns = simulate(&selfp, 8.0, off(|o| o.prediction = false))?;
    let (s, ns) = (last(&s), last(&ns));
    add(
        "Eigenvorhersage: relative Abschwächung",
        1.0 - ns.intensity / g.intensity,
        1.0 - s.intensity / g.intensity,
        "Effekt ≥ 0,20; Kontrolle < 1e−9",
        1.0 - s.intensity / g.intensity >= 0.2 && (ns.intensity - g.intensity).abs() < 1e-9,
    );
    let pg = peripheral(&good)?;
    let ps = peripheral(&selfp)?;
    let peripheral_diff = [
        (pg.load - ps.load).abs(),
        (pg.movement - ps.movement).abs(),
        (pg.vib - ps.vib).abs(),
        (pg.ct - ps.ct).abs(),
        (pg.nociception - ps.nociception).abs(),
    ]
    .into_iter()
    .fold(f64::NEG_INFINITY, crate::math::max);
    add(
        "Peripherie: Selbst/Fremd max. Abweichung",
        0.0,
        peripheral_diff,
        "Effekt < 1e−9",
        peripheral_diff < 1e-9,
    );
    add(
        "Ohne Adaptation: Gesamtintensitätsabnahme",
        0.0,
        drop(&ab),
        "Ursprüngliches Ziel < 0,01",
        drop(&ab).abs() < 0.01,
    );
    let mut sweep = Vec::new();
    for speed in [0.3, 1.0, 3.0, 10.0, 30.0] {
        let p = with(&good, |p| p.speed = Some(speed));
        sweep.push(SweepPoint {
            speed,
            ct: peripheral(&p)?.ct,
            valence: last(&simulate(&p, 8.0, Options::default())?).valence,
        });
    }
    Ok(Experiments { rows, sweep })
}
