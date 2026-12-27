//! Static model data (JS `src/model/data/*.js`): regions, genital zones, zone table,
//! vibration profiles, non-touch sources. All numbers are uncalibrated design assumptions.
//!
//! JS string keys that come from static data become enums here; the tables themselves are
//! generated from the committed JS by `reference/gen-tables.mjs` (`tables.rs`).

mod tables;

pub use tables::{GENITAL_KEYS, REGION_KEYS};

macro_rules! key_enum {
    ($(#[$doc:meta])* $name:ident, $keys:path, [$($v:ident),+ $(,)?]) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[allow(missing_docs)]
        pub enum $name { $($v),+ }
        impl $name {
            /// JS key.
            pub fn key(self) -> &'static str {
                $keys[self as usize]
            }
            /// From the JS key.
            pub fn from_key(key: &str) -> Option<Self> {
                const ALL: &[$name] = &[$($name::$v),+];
                ALL.iter().copied().find(|v| v.key() == key)
            }
            /// From the index (`self as u8`), for snapshots.
            pub fn from_index(i: u8) -> Option<Self> {
                const ALL: &[$name] = &[$($name::$v),+];
                ALL.get(i as usize).copied()
            }
        }
    };
}

key_enum!(
    /// Body region (`regions` in data/regions.js), in JS key order.
    Region,
    REGION_KEYS,
    [
        Fingertip, Palm, Forearm, Forehead, Lips, Neck, Shoulder, Chest, Back, Abdomen, Innerthigh,
        Thigh, Shin, Breast, Buttocks, Genital, Sole, Nipple, Anus, Rectum
    ]
);

key_enum!(
    /// Genital sub-zone (`genitalZones` in data/genital-zones.js), in JS key order.
    GenitalZone,
    GENITAL_KEYS,
    [
        Generic,
        Mons,
        Labiamajora,
        Labiaminora,
        Vestibule,
        Clitoralhood,
        Clitoralglans,
        Vaginalentrance,
        Vaginalanterior,
        Vaginalother,
        Clitoralinternal
    ]
);

const CONTACT_TYPE_KEYS: [&str; 6] = ["auto", "touch", "stroke", "press", "inner", "indirect"];

key_enum!(
    /// Contact type (`contactTypes` in contact-processing.js).
    ContactType,
    CONTACT_TYPE_KEYS,
    [Auto, Touch, Stroke, Press, Inner, Indirect]
);

/// Per-region parameters (`regions`, `eroticProfiles`, `populationPriors`).
#[derive(Clone, Copy, Debug)]
pub struct RegionSpec {
    /// German display name.
    pub name: &'static str,
    /// Mechanical gain.
    pub gain: f64,
    /// Simulated localization spread (mm), not a measured threshold.
    pub sigma: f64,
    /// C-tactile weight.
    pub ct: f64,
    /// Vibration sensitivity at the best frequency.
    pub vib: f64,
    /// Tickle weight.
    pub tickle: f64,
    /// Privacy weight.
    pub privacy: f64,
    /// Erotic profile: direct.
    pub direct: f64,
    /// Erotic profile: associative.
    pub associative: f64,
    /// Population prior mean (0..10), if any.
    pub prior_mean: Option<f64>,
}

/// Zone table entry (`catalog` in data/zone-table.js).
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct ZoneSpec {
    /// Zone key (`forearm`, `genital:clitoralglans`).
    pub key: &'static str,
    pub threshold: f64,
    pub ideal_low: f64,
    pub ideal_high: f64,
    pub max_response: f64,
    pub has_ideal: bool,
    pub mucosal: bool,
    pub external_lubrication: bool,
    pub orgasm_capable: bool,
}

/// Channel weights of a genital zone (`zoneMechanics`).
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct Mechanics {
    pub pressure: f64,
    pub movement: f64,
    pub vibration: f64,
    pub reflex: f64,
}

/// Low-frequency receptor channel of a vibration profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum LowChannel {
    Meissner,
    Krause,
}

/// Vibration profile: share of the low channel, rest Pacini.
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct VibrationProfile {
    pub low: LowChannel,
    pub share: f64,
}

/// Receptor channel peak (Hz) and log width (`channels` in data/receptors.js).
pub const PACINI: (f64, f64) = (250.0, 0.75);
/// Meissner channel.
pub const MEISSNER: (f64, f64) = (30.0, 0.6);
/// Krause channel.
pub const KRAUSE: (f64, f64) = (60.0, 0.6);

impl Region {
    /// All regions in JS key order.
    pub const ALL: [Region; 20] = tables::REGION_ALL;
    /// Static parameters.
    pub fn spec(self) -> &'static RegionSpec {
        &tables::REGIONS[self as usize]
    }
}

impl GenitalZone {
    /// All genital zones in JS key order.
    pub const ALL: [GenitalZone; 11] = tables::GENITAL_ALL;
    /// `genitalZones[z].gain`.
    pub fn gain(self) -> f64 {
        tables::GENITAL_GAIN[self as usize]
    }
    /// `zoneMechanics[z]`, `None` if absent.
    pub fn mechanics(self) -> Option<&'static Mechanics> {
        tables::GENITAL_MECHANICS[self as usize].as_ref()
    }
    /// `startsWith('vaginal')`.
    pub fn is_vaginal(self) -> bool {
        self.key().starts_with("vaginal")
    }
    /// `startsWith('clitoral')`.
    pub fn is_clitoral(self) -> bool {
        self.key().starts_with("clitoral")
    }
}

/// Zone-table entry of a contact zone (`contactZone`: region, or `genital:<zone>`).
pub fn zone_spec(region: Region, genital: GenitalZone) -> &'static ZoneSpec {
    if region == Region::Genital {
        &tables::GENITAL_ZONES[genital as usize]
    } else {
        &tables::ZONES[region as usize]
    }
}

/// Population prior means of clitoris and vagina.
pub const PRIOR_CLITORIS: f64 = tables::PRIOR_CLITORIS;
/// See [`PRIOR_CLITORIS`].
pub const PRIOR_VAGINA: f64 = tables::PRIOR_VAGINA;

/// Vibration profile by key (`default`, region, `genital`, `genital:<zone>`).
pub fn vibration_profile(key: &str) -> Option<(usize, &'static VibrationProfile)> {
    tables::VIBRATION_PROFILES
        .iter()
        .enumerate()
        .find(|(_, (k, _))| *k == key)
        .map(|(i, (_, p))| (i, p))
}

/// Number of vibration profiles.
pub const VIBRATION_PROFILE_COUNT: usize = tables::VIBRATION_PROFILES.len();

/// Local overload profile (`localProfiles` in contact-processing.js): pressure limit (kPa),
/// vibration limit, overload seconds. Keyed by genital zone or region; `skin` otherwise.
pub fn local_profile(region: Region, genital: GenitalZone) -> (f64, f64, f64) {
    use GenitalZone as G;
    use Region as R;
    const SKIN: (f64, f64, f64) = (50.0, 1.0, 120.0);
    match region {
        R::Genital => match genital {
            G::Generic => (12.0, 1.0, 120.0),
            G::Clitoralglans => (8.0, 0.8, 35.0),
            G::Clitoralhood => (12.0, 1.0, 90.0),
            G::Vaginalentrance => (10.0, 1.0, 60.0),
            G::Vaginalanterior | G::Vaginalother | G::Clitoralinternal => (14.0, 1.0, 90.0),
            G::Mons => SKIN,
            G::Labiamajora => (20.0, 1.0, 100.0),
            G::Labiaminora => (12.0, 1.0, 90.0),
            G::Vestibule => (10.0, 1.0, 60.0),
        },
        R::Lips => (10.0, 1.0, 60.0),
        R::Nipple => (10.0, 0.9, 60.0),
        R::Anus => (9.0, 1.0, 50.0),
        R::Rectum => (10.0, 1.0, 60.0),
        _ => SKIN,
    }
}

/// Non-touch source (`sourceCatalog` in data/sources.js), in JS key order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Source {
    Visual,
    Audio,
    Odor,
    Fantasy,
    Memory,
    Anticipation,
}

impl Source {
    /// All sources in JS key order.
    pub const ALL: [Source; 6] = [
        Source::Visual,
        Source::Audio,
        Source::Odor,
        Source::Fantasy,
        Source::Memory,
        Source::Anticipation,
    ];
    /// JS key.
    pub fn key(self) -> &'static str {
        [
            "visual",
            "audio",
            "odor",
            "fantasy",
            "memory",
            "anticipation",
        ][self as usize]
    }
    /// Highest loss of effect under a constant stimulus (design assumption).
    pub fn habituation(self) -> f64 {
        [0.1, 0.1, 0.5, 0.1, 0.1, 0.25][self as usize]
    }
    /// `category === 'mental'`.
    pub fn is_mental(self) -> bool {
        matches!(
            self,
            Source::Fantasy | Source::Memory | Source::Anticipation
        )
    }
}

/// Vibration profile by index (from [`vibration_profile`]).
pub fn vibration_profile_at(i: usize) -> &'static VibrationProfile {
    &tables::VIBRATION_PROFILES[i].1
}
