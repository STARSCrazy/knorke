//! Local contact processing (JS `contact-processing.js`, `vibration-tuning.js` and
//! `regionPreference` from `input.js`): contact type and local profile, peripheral channels.
//! All coefficients are uncalibrated design assumptions.

use crate::data::{
    self, ContactType, GenitalZone, KRAUSE, LowChannel, MEISSNER, PACINI, Region, RegionSpec,
    VibrationProfile, ZoneSpec,
};
use crate::error::StepError;
use crate::math::{bell, clamp, clamp_to, max};
use crate::params::Normal;
use crate::zone_profiles::Profile;
use knorke_math::det64;
use std::sync::OnceLock;

/// Result of `resolveContact`.
#[derive(Clone, Debug)]
pub struct Resolved {
    /// Zone key (`contactZone`).
    pub zone: &'static ZoneSpec,
    /// Effective contact type.
    pub ty: ContactType,
    /// Local profile after overrides.
    pub profile: Profile,
}

/// JS `resolveContact`.
pub fn resolve_contact(c: &Normal) -> Result<Resolved, StepError> {
    use GenitalZone as G;
    let genital = c.region == Region::Genital;
    let inner = c.region == Region::Rectum
        || (genital && matches!(c.genital_zone, G::Vaginalanterior | G::Vaginalother));
    let ty = if genital && c.genital_zone == G::Clitoralinternal {
        ContactType::Indirect
    } else if c.contact_type == ContactType::Auto {
        if inner {
            ContactType::Inner
        } else if c.speed > 0.0 {
            ContactType::Stroke
        } else {
            ContactType::Touch
        }
    } else {
        c.contact_type
    };
    if ty == ContactType::Inner
        && !(c.region == Region::Rectum || (genital && c.genital_zone.is_vaginal()))
    {
        return Err(StepError::new(
            "knorke.touch.input.inner_contact",
            "inner contact needs a vaginal zone or the rectum",
        ));
    }
    if ty == ContactType::Indirect && !(genital && c.genital_zone == G::Clitoralinternal) {
        return Err(StepError::new(
            "knorke.touch.input.indirect_contact",
            "indirect coupling needs the internal clitoral zone",
        ));
    }
    let zone = data::zone_spec(c.region, c.genital_zone);
    let (pressure_limit, vibration_limit, overload_seconds) =
        data::local_profile(c.region, c.genital_zone);
    let mut profile = Profile {
        overload_recovery_seconds: 25.0,
        pressure_limit,
        pressure_preference: 0.0,
        vibration_limit,
        overload_seconds,
        threshold: zone.threshold,
        ideal_low: zone.ideal_low,
        ideal_high: zone.ideal_high,
        max_response: zone.max_response,
        inhibition: 0.0,
        meaning: 0.0,
        preference: 1.0,
        sensitivity: 1.0,
        wanted: None,
    };
    c.zone_profiles.apply(zone.key, ty, &mut profile);
    if profile.ideal_low > profile.ideal_high {
        return Err(StepError::new(
            "knorke.touch.input.ideal_range",
            "ideal range must be ascending",
        ));
    }
    Ok(Resolved { zone, ty, profile })
}

/// JS `regionPreference(c)`: relative preference prior; the 0.65 blend is an engineering
/// assumption.
pub fn region_preference(c: &Normal) -> f64 {
    let prior = if c.region == Region::Genital {
        if c.genital_zone.is_vaginal() {
            Some(data::PRIOR_VAGINA)
        } else if c.genital_zone.is_clitoral() {
            Some(data::PRIOR_CLITORIS)
        } else {
            None
        }
    } else {
        c.region.spec().prior_mean
    };
    // `prior?.mean / 10` is NaN without a prior, which is falsy like 0.
    let reference = prior.map(|m| m / 10.0).filter(|r| *r != 0.0);
    if let Some(p) = c.region_preference {
        return match reference {
            Some(r) => clamp_to(p / r, 0.0, 2.0),
            None => p,
        };
    }
    match reference {
        Some(r) if c.use_population_priors => 0.35 + (0.65 * r) / 0.917,
        _ => 1.0,
    }
}

fn profile_key(c: &Normal) -> usize {
    let found = if c.region != Region::Genital {
        data::vibration_profile(c.region.key()).or_else(|| data::vibration_profile("default"))
    } else {
        let key = format!("genital:{}", c.genital_zone.key());
        data::vibration_profile(&key).or_else(|| data::vibration_profile("genital"))
    };
    found.map_or(0, |(i, _)| i)
}

fn mix(profile: &VibrationProfile, freq: f64) -> f64 {
    let low = match profile.low {
        LowChannel::Meissner => MEISSNER,
        LowChannel::Krause => KRAUSE,
    };
    let high = PACINI;
    (1.0 - profile.share) * bell(det64::ln(freq), det64::ln(high.0), high.1)
        + profile.share * bell(det64::ln(freq), det64::ln(low.0), low.1)
}

/// Highest mix value per profile over 1–500 Hz in 0.5 Hz steps (JS `peak`, cached).
fn peak(i: usize) -> f64 {
    static PEAKS: OnceLock<Vec<f64>> = OnceLock::new();
    PEAKS.get_or_init(|| {
        (0..data::VIBRATION_PROFILE_COUNT)
            .map(|i| {
                let p = data::vibration_profile_at(i);
                let mut best = 0.0;
                let mut f = 1.0;
                while f <= 500.0 {
                    best = max(best, mix(p, f));
                    f += 0.5;
                }
                best
            })
            .collect()
    })[i]
}

/// JS `vibrationTuning(c)`: 0.2..1, 1 at the zone's best frequency.
pub fn vibration_tuning(c: &Normal) -> f64 {
    let i = profile_key(c);
    0.2 + (0.8 * mix(data::vibration_profile_at(i), c.freq)) / peak(i)
}

/// Result of `peripheral` (peripheral channels of one contact).
#[derive(Clone, Debug)]
pub struct Peripheral {
    /// The contact as processed (force after rhythm, `wanted` after the local profile).
    pub c: Normal,
    /// Region parameters.
    pub r: &'static RegionSpec,
    /// Type and local profile.
    pub contact: Resolved,
    #[allow(missing_docs)]
    pub pressure: f64,
    #[allow(missing_docs)]
    pub pressure_limit: f64,
    #[allow(missing_docs)]
    pub load: f64,
    #[allow(missing_docs)]
    pub movement: f64,
    #[allow(missing_docs)]
    pub vib: f64,
    #[allow(missing_docs)]
    pub ct: f64,
    #[allow(missing_docs)]
    pub gentle: f64,
    #[allow(missing_docs)]
    pub nociception: f64,
    #[allow(missing_docs)]
    pub hair: f64,
    #[allow(missing_docs)]
    pub hairy: bool,
}

/// JS `peripheral(input, painTolerance)` on an already normalized contact.
pub fn peripheral(input: &Normal, pain_tolerance: f64) -> Result<Peripheral, StepError> {
    use GenitalZone as G;
    let mut c = input.clone();
    let r = c.region.spec();
    let contact = resolve_contact(&c)?;
    let profile = contact.profile;
    let pelvic_zone = c.region == Region::Anus
        || c.region == Region::Rectum
        || (c.region == Region::Genital
            && matches!(
                c.genital_zone,
                G::Vestibule | G::Vaginalentrance | G::Vaginalanterior | G::Vaginalother
            ));
    let pressure_limit = profile.pressure_limit
        * pain_tolerance
        * (if pelvic_zone {
            1.0 - 0.8 * c.pelvic_tension
        } else {
            1.0
        });
    if let Some(w) = profile.wanted {
        c.wanted = w;
    }
    let pressure = (10.0 * c.force) / c.area;
    let active = c.force > 0.0;
    let gain = r.gain * c.sensitivity * profile.sensitivity;
    let type_factor = match contact.ty {
        ContactType::Press => 1.1,
        ContactType::Inner => 1.05,
        _ => 1.0,
    };
    let drive = pressure * gain * type_factor / 2.0;
    let load = if c.region == Region::Fingertip {
        drive / (1.0 + drive)
    } else {
        1.0 - det64::exp(-drive)
    };
    let hairy = !matches!(
        c.region,
        Region::Palm
            | Region::Fingertip
            | Region::Lips
            | Region::Sole
            | Region::Genital
            | Region::Nipple
            | Region::Anus
            | Region::Rectum
    );
    let hair = if active && hairy {
        (1.0 - det64::exp(-c.force / 0.03))
            * (c.speed / (0.5 + c.speed))
            * det64::exp(-pressure / 4.0)
    } else {
        0.0
    };
    let movement = if active {
        clamp(
            load * (0.45 * (c.speed / 10.0).sqrt() + (c.roughness * c.speed) / 12.0) + 0.25 * hair,
        )
    } else {
        0.0
    };
    let vib = if active {
        clamp(c.vibration * r.vib * c.sensitivity * profile.sensitivity * vibration_tuning(&c))
    } else {
        0.0
    };
    let ct = if active && c.speed > 0.0 {
        r.ct * (1.0 - det64::exp(-c.force / 0.1))
            * bell(det64::ln(c.speed), det64::ln(3.0), 0.95)
            * bell(c.temp, 32.0, 8.0)
            * det64::exp(-max(0.0, pressure - 2.0) / 6.0)
            * (1.0 - 0.7 * c.roughness)
    } else {
        0.0
    };
    let nociception = if active {
        clamp((pressure - pressure_limit) / 40.0 + 0.35 * c.roughness * clamp(c.speed / 20.0))
    } else {
        0.0
    };
    let gentle = if active && c.speed > 0.0 {
        (1.0 - det64::exp(-c.force / 0.1))
            * bell(det64::ln(c.speed), det64::ln(3.0), 0.95)
            * det64::exp(-max(0.0, pressure - 2.0) / 6.0)
            * (1.0 - 0.7 * c.roughness)
    } else {
        0.0
    };
    Ok(Peripheral {
        c,
        r,
        contact,
        pressure,
        pressure_limit,
        load,
        movement,
        vib,
        ct,
        gentle,
        nociception,
        hair,
        hairy,
    })
}
