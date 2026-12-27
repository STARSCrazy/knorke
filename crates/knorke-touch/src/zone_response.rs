//! Zone response (JS `zone-response.js`): readiness, response ceiling and discomfort per zone
//! from the zone table. All numbers are editable model assumptions.

use crate::contact_processing::Peripheral;
use crate::data::ZoneSpec;
use crate::math::{max, sq};
use crate::zone_profiles::Profile;

fn unit(v: f64) -> f64 {
    crate::math::clamp(v)
}

fn ramp(x: f64) -> f64 {
    let x = unit(x);
    x * x * (3.0 - 2.0 * x)
}

/// JS `x || 0`.
fn or_zero(x: f64) -> f64 {
    if x == 0.0 || x.is_nan() { 0.0 } else { x }
}

/// Rounded ceiling: the corner is smoothed over ±10 % of the cap.
pub fn soft_cap(x: f64, cap: f64) -> f64 {
    let w = 0.1 * cap;
    if x <= cap - w {
        return x;
    }
    if x >= cap + w {
        return cap;
    }
    x - sq(x - cap + w) / (4.0 * w)
}

/// Readiness of a zone (JS `readiness` return value).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub struct Readiness {
    pub activation: f64,
    pub threshold: f64,
    pub ideal_low: f64,
    pub ideal_high: f64,
    pub max_response: f64,
    pub moisture: f64,
    pub threshold_factor: f64,
    pub ideal_factor: f64,
    pub factor: f64,
    pub within_ideal: bool,
}

/// JS `readiness(zone, profile, previous, lubricant)`; `previous` reduced to the three
/// values it reads (delayed readiness, delayed genital readiness, lubrication).
pub fn readiness(
    zone: &ZoneSpec,
    profile: &Profile,
    readiness_activation: f64,
    genital_readiness: f64,
    lubrication: f64,
    lubricant: f64,
) -> Readiness {
    let activation = max(
        readiness_activation,
        if zone.key.starts_with("genital:") {
            or_zero(genital_readiness)
        } else {
            0.0
        },
    );
    let moisture = if zone.mucosal {
        max(lubricant, or_zero(lubrication))
    } else if zone.external_lubrication {
        lubricant
    } else {
        0.0
    };
    let threshold = max(0.0, profile.threshold - 0.15 * moisture);
    let threshold_factor = if threshold == 0.0 {
        1.0
    } else {
        0.2 + 0.8 * ramp(activation / threshold)
    };
    let ideal_rise = if !zone.has_ideal {
        1.0
    } else if profile.ideal_low == 0.0 {
        1.15
    } else {
        0.65 + 0.5 * ramp(activation / profile.ideal_low)
    };
    let ideal_fall =
        if !zone.has_ideal || profile.ideal_high >= 1.0 || activation <= profile.ideal_high {
            1.0
        } else {
            1.0 - (0.15 / 1.15)
                * ramp((activation - profile.ideal_high) / (1.0 - profile.ideal_high))
        };
    let ideal_factor = ideal_rise * ideal_fall;
    Readiness {
        activation,
        threshold,
        ideal_low: profile.ideal_low,
        ideal_high: profile.ideal_high,
        max_response: profile.max_response,
        moisture,
        threshold_factor,
        ideal_factor,
        factor: threshold_factor * ideal_factor,
        within_ideal: zone.has_ideal
            && activation >= profile.ideal_low
            && activation <= profile.ideal_high,
    }
}

/// JS `ceilingScale(value, maxResponse)`.
pub fn ceiling_scale(value: f64, max_response: f64) -> f64 {
    if value <= 0.0 || max_response >= 1.0 {
        return 1.0;
    }
    soft_cap(value, max_response) / value
}

/// JS `discomfort(zone, readiness, contact)`.
pub fn discomfort(zone: &ZoneSpec, readiness: &Readiness, contact: &Peripheral) -> f64 {
    if contact.c.force <= 0.0 || readiness.activation >= readiness.threshold {
        return 0.0;
    }
    let sensitive =
        zone.key == "genital:clitoralglans" || zone.mucosal || zone.external_lubrication;
    if !sensitive {
        return 0.0;
    }
    let dry = 1.0
        - max(
            or_zero(contact.c.lubricant),
            if zone.external_lubrication {
                0.0
            } else {
                readiness.moisture
            },
        );
    unit(
        0.45 * dry
            * (1.0 - ramp(readiness.activation / max(0.001, readiness.threshold)))
            * (0.25 * contact.load + 0.5 * contact.vib + 0.25 * contact.movement),
    )
}
