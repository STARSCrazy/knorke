//! Per-zone profile overrides (`zoneProfiles` input and `resolveContact` profile in JS
//! `contact-processing.js`). Keys are `<zone>` or `<zone>@<contactType>`, values partial
//! profiles. String keys come from the caller, hence a `BTreeMap`.

use crate::data::{ContactType, GenitalZone, Region};
use crate::error::StepError;
use crate::params::{get_str, put_str};
use knorke_types::{Reader, SnapshotError, Writer};
use std::collections::BTreeMap;

/// Resolved local profile of a contact (all fields set).
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(missing_docs)]
pub struct Profile {
    pub overload_recovery_seconds: f64,
    pub pressure_limit: f64,
    pub pressure_preference: f64,
    pub vibration_limit: f64,
    pub overload_seconds: f64,
    pub threshold: f64,
    pub ideal_low: f64,
    pub ideal_high: f64,
    pub max_response: f64,
    pub inhibition: f64,
    pub meaning: f64,
    pub preference: f64,
    pub sensitivity: f64,
    /// `null` = no local override of `wanted`.
    pub wanted: Option<bool>,
}

macro_rules! override_fields {
    ($($js:literal $f:ident [$lo:expr, $hi:expr];)+) => {
        /// A partial profile; `None` = key absent.
        #[derive(Clone, Debug, Default, PartialEq)]
        #[allow(missing_docs)]
        pub struct ProfileOverride {
            $(pub $f: Option<f64>,)+
            /// `Some(None)` = explicit `null`.
            pub wanted: Option<Option<bool>>,
        }

        impl ProfileOverride {
            /// Sets a numeric key by JS name; `false` if the key is unknown.
            pub fn set_num(&mut self, key: &str, v: f64) -> bool {
                match key {
                    $($js => self.$f = Some(v),)+
                    _ => return false,
                }
                true
            }

            fn validate(&self) -> Result<(), StepError> {
                $(if let Some(v) = self.$f {
                    if !v.is_finite() || v < $lo || v > $hi {
                        return Err(StepError::new("knorke.touch.input.profile_value",
                            concat!("invalid profile value: ", $js)));
                    }
                })+
                Ok(())
            }

            fn apply(&self, p: &mut Profile) {
                $(if let Some(v) = self.$f { p.$f = v; })+
                if let Some(w) = self.wanted { p.wanted = w; }
            }

            fn save(&self, w: &mut Writer<'_>, extended: bool) {
                $(if extended || $js != "pressurePreference" { w.put(&self.$f); })+
                w.put(&self.wanted.is_some());
                w.put(&self.wanted.flatten());
            }

            fn load(r: &mut Reader<'_>, extended: bool) -> Result<Self, SnapshotError> {
                let mut o = ProfileOverride::default();
                $(if extended || $js != "pressurePreference" { o.$f = r.get()?; })+
                let has: bool = r.get()?;
                let v: Option<bool> = r.get()?;
                o.wanted = has.then_some(v);
                Ok(o)
            }
        }
    };
}

override_fields! {
    "threshold" threshold [0.0, 1.0];
    "idealLow" ideal_low [0.0, 1.0];
    "idealHigh" ideal_high [0.0, 1.0];
    "maxResponse" max_response [0.0, 1.0];
    "inhibition" inhibition [0.0, 1.0];
    "meaning" meaning [-1.0, 1.0];
    "preference" preference [0.0, 2.0];
    "sensitivity" sensitivity [0.25, 2.0];
    "pressurePreference" pressure_preference [-1.0, 1.0];
    "pressureLimit" pressure_limit [1.0, 60.0];
    "vibrationLimit" vibration_limit [0.0, 1.0];
    "overloadSeconds" overload_seconds [5.0, 600.0];
    "overloadRecoverySeconds" overload_recovery_seconds [1.0, 600.0];
}

/// `zoneProfiles`: zone key (optionally `@type`) → partial profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ZoneProfiles(pub BTreeMap<String, ProfileOverride>);

// Mehr als die Zahl aller gültigen Kombinationen aus Zone und Kontaktart.
const EXTENDED_PROFILES: usize = 65535;
impl ZoneProfiles {
    /// JS `validate` part for `zoneProfiles`.
    pub fn validate(&self) -> Result<(), StepError> {
        for (zone, profile) in &self.0 {
            let mut parts = zone.split('@');
            let place = parts.next().unwrap_or("");
            let ty = parts.next();
            let valid = Region::from_key(place).is_some()
                || place
                    .strip_prefix("genital:")
                    .is_some_and(|z| GenitalZone::from_key(z).is_some());
            if !valid
                || parts.next().is_some()
                || ty.is_some_and(|t| ContactType::from_key(t).is_none())
            {
                return Err(StepError::new(
                    "knorke.touch.input.profile",
                    format!("invalid contact profile: {zone}"),
                ));
            }
            profile.validate()?;
        }
        Ok(())
    }

    /// Applies `zoneProfiles[zone]`, then `zoneProfiles[zone@type]`.
    pub fn apply(&self, zone: &str, ty: ContactType, p: &mut Profile) {
        if let Some(o) = self.0.get(zone) {
            o.apply(p);
        }
        if !self.0.is_empty()
            && let Some(o) = self.0.get(&format!("{zone}@{}", ty.key()))
        {
            o.apply(p);
        }
    }

    pub(crate) fn save(&self, w: &mut Writer<'_>) {
        let extended = self.0.values().any(|v| v.pressure_preference.is_some());
        if extended {
            w.put_len(EXTENDED_PROFILES);
        }
        w.put_len(self.0.len());
        for (k, v) in &self.0 {
            put_str(w, k);
            v.save(w, extended);
        }
    }

    pub(crate) fn load(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        let n = r.get_len()?;
        let extended = n == EXTENDED_PROFILES;
        let n = if extended { r.get_len()? } else { n };
        r.check_len(n, 5)?;
        let mut m = BTreeMap::new();
        for _ in 0..n {
            let k = get_str(r)?;
            m.insert(k, ProfileOverride::load(r, extended)?);
        }
        Ok(ZoneProfiles(m))
    }
}
