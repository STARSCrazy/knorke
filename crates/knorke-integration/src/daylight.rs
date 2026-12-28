//! Light by time of day: sun by day, moon by night, and ambient light that fades between night and
//! day. The host owns the clock and passes the time of day; this has no clock of its own (ADR 0003)
//! and only turns a time into light. Every number is a field, so each game sets its own day.
//!
//! Path: the sun (and the moon at night) rises in the east (+x), passes the noon side (`noon_side`:
//! +1 south, -1 north) at `max_elevation` and sets in the west (-x).

use knorke_lighting::Sun;
use knorke_math::{Srgba8, Vec3, det};

use crate::pixel::LitRenderer;

/// Minutes in a day.
const DAY: f32 = 1440.0;

/// The parameters of one day. `Default` is a plain mid-latitude day from 6:00 to 18:00.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DayCycle {
    /// Sunrise in minutes after midnight.
    pub sunrise: f32,
    /// Minutes from sunrise to sunset (0..1440).
    pub day_length: f32,
    /// Minutes after sunrise and before sunset over which ambient light fades between night and day.
    pub twilight: f32,
    /// Highest sun and moon, in radians above the horizon.
    pub max_elevation: f32,
    /// Lowest elevation the light of sun and moon comes from, in radians above the horizon:
    /// near sunrise and sunset the direction stays at least this steep, so shadows do not grow
    /// endlessly long. Position along the arc, colour and strength are unchanged. 0 (or less)
    /// = no limit, the light comes from the horizon.
    pub min_elevation: f32,
    /// Side the sun passes at noon: +1 south (+z), -1 north (-z).
    pub noon_side: f32,
    /// Sun colour near the horizon; mixed with `sun_high` by height. Colours here ignore alpha.
    pub sun_low: Srgba8,
    /// Sun colour high up.
    pub sun_high: Srgba8,
    /// Sun strength high up; it fades to 0 at the horizon.
    pub sun_strength: f32,
    /// Moon colour.
    pub moon: Srgba8,
    /// Moon strength high up; 0 = no moon.
    pub moon_strength: f32,
    /// Ambient colour and strength at night.
    pub ambient_night: (Srgba8, f32),
    /// Ambient colour and strength by day.
    pub ambient_day: (Srgba8, f32),
    /// Sun and moon cast shadows.
    pub shadows: bool,
}

impl Default for DayCycle {
    fn default() -> Self {
        Self {
            sunrise: 360.0,
            day_length: 720.0,
            twilight: 60.0,
            max_elevation: 1.0,
            min_elevation: 0.0,
            noon_side: 1.0,
            sun_low: Srgba8::rgb(0xff, 0xa8, 0x68),
            sun_high: Srgba8::rgb(0xff, 0xf4, 0xe0),
            sun_strength: 0.85,
            moon: Srgba8::rgb(0x88, 0x98, 0xc8),
            moon_strength: 0.3,
            ambient_night: (Srgba8::rgb(0x40, 0x4a, 0x78), 0.42),
            ambient_day: (Srgba8::rgb(0xd0, 0xd4, 0xe0), 0.95),
            shadows: true,
        }
    }
}

/// The light of one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Daylight {
    /// Sun by day, moon by night (strength 0 when below the horizon).
    pub sun: Sun,
    /// Ambient colour (opaque).
    pub ambient_color: Srgba8,
    /// Ambient strength.
    pub ambient_strength: f32,
    /// 0 at night, 1 by full day, in between during twilight. Hosts use it for their own lights,
    /// e.g. a torch that is strong at night and fades out by day.
    pub day: f32,
}

impl Daylight {
    /// Sets sun and ambient light of `r`.
    pub fn apply(&self, r: &mut LitRenderer) {
        r.set_sun(Some(self.sun));
        r.set_ambient(self.ambient_color, self.ambient_strength);
    }
}

impl DayCycle {
    /// The light at `minute` after midnight (any value; it wraps around the day).
    pub fn at(&self, minute: f32) -> Daylight {
        let day_len = self.day_length.clamp(1.0, DAY - 1.0);
        let t = if minute.is_finite() {
            (minute - self.sunrise).rem_euclid(DAY)
        } else {
            0.0
        };
        let is_day = t < day_len;
        // 0..1 along the arc of the sun (by day) or the moon (by night)
        let s = if is_day {
            t / day_len
        } else {
            (t - day_len) / (DAY - day_len)
        };
        let fade = self.twilight.max(1e-3);
        let day = if is_day {
            smooth(t / fade) * smooth((day_len - t) / fade)
        } else {
            0.0
        };

        let (rise_sin, rise_cos) = det::sin_cos(core::f32::consts::PI * s);
        let height = rise_sin; // 0 at the horizon, 1 at the top of the arc
        let (el_sin, el_cos) = det::sin_cos(self.lifted(self.max_elevation * height));
        let toward = Vec3::new(
            rise_cos * el_cos,
            el_sin,
            self.noon_side.signum() * rise_sin * el_cos,
        );
        self.shine(toward, height, is_day, day)
    }

    /// The light under a sun at the unit vector `to_sun`, as [`sun_at`] gives it for a place on
    /// earth, in place of the arc of this cycle: `sunrise`, `day_length` and `noon_side` do not
    /// count, and `max_elevation` only says from where on the sun shines in full. The ambient light
    /// rises over the angle the sun climbs in `twilight` minutes. The moon of the night is full: it
    /// stands opposite the sun.
    pub fn under(&self, to_sun: Vec3) -> Daylight {
        let is_day = to_sun.y > 0.0;
        let to = if is_day { to_sun } else { -to_sun };
        let level = det::hypot(to.x, to.z);
        let elevation = det::atan2(to.y, level);
        let height = (elevation / det::max(self.max_elevation, 1e-3)).clamp(0.0, 1.0);
        let day = if is_day {
            let turn = core::f32::consts::TAU / DAY;
            smooth(elevation / (det::max(self.twilight, 1e-3) * turn))
        } else {
            0.0
        };
        let (el_sin, el_cos) = det::sin_cos(self.lifted(elevation));
        let out = el_cos / det::max(level, 1e-6);
        self.shine(
            Vec3::new(to.x * out, el_sin, to.z * out),
            height,
            is_day,
            day,
        )
    }

    /// `elevation`, not below `min_elevation`.
    fn lifted(&self, elevation: f32) -> f32 {
        // Only a positive limit clamps, so the default (0) keeps every direction bit for bit.
        if self.min_elevation > 0.0 && elevation < self.min_elevation {
            self.min_elevation
        } else {
            elevation
        }
    }

    /// The light of sun or moon at the unit vector `toward`, `height` (0..1) up its arc.
    fn shine(&self, toward: Vec3, height: f32, is_day: bool, day: f32) -> Daylight {
        let (color, strength) = if is_day {
            (
                mix(self.sun_low, self.sun_high, smooth(height * 2.0)),
                self.sun_strength,
            )
        } else {
            (self.moon, self.moon_strength)
        };
        let (night, full) = (self.ambient_night, self.ambient_day);
        Daylight {
            sun: Sun {
                dir: -toward,
                color,
                strength: strength * smooth(height * 4.0),
                shadows: self.shadows,
                ..Default::default()
            },
            ambient_color: mix(night.0, full.0, day),
            ambient_strength: night.1 + (full.1 - night.1) * day,
            day,
        }
    }
}

/// The unit vector to the sun (x east, y up, z south) from a place on earth, `latitude` degrees
/// north and `longitude` degrees east, on the `date` (year, month, day) of the Gregorian calendar
/// at `utc` minutes after midnight, universal time. Its elevation is the arc sine of y.
///
/// After Meeus, "Astronomical Algorithms" (1998), chapters 7, 12, 13 and 25: a hundredth of a
/// degree off at most between 1900 and 2100. Without the bend of the light in the air, which lifts
/// a sun at the horizon by half a degree.
pub fn sun_at(latitude: f64, longitude: f64, date: (i32, u32, u32), utc: f64) -> Vec3 {
    let (year, month, day) = date;
    // days since noon of 1 January 2000
    let (y, m) = if month > 2 {
        (year, month)
    } else {
        (year - 1, month + 12)
    };
    let (y, m) = (f64::from(y), f64::from(m));
    let century = (y / 100.0).floor();
    let midnight =
        (365.25 * (y + 4716.0)).floor() + (30.6001 * (m + 1.0)).floor() + f64::from(day) + 2.0
            - century
            + (century / 4.0).floor()
            - 1524.5;
    let days = midnight - 2_451_545.0 + utc / f64::from(DAY);
    let t = days / 36_525.0;

    let turn = |degrees: f64| det::sin_cos(degrees.rem_euclid(360.0).to_radians() as f32);
    let mean = 280.46646 + t * (36000.76983 + 0.0003032 * t);
    let round = 357.52911 + t * (35999.05029 - 0.0001537 * t);
    let part = |k: f64| f64::from(turn(k * round).0);
    let ahead = (1.914602 - t * (0.004817 + 0.000014 * t)) * part(1.0)
        + (0.019993 - 0.000101 * t) * part(2.0)
        + 0.000289 * part(3.0);
    let (node_sin, node_cos) = turn(125.04 - 1934.136 * t);
    let along = mean + ahead - 0.00569 - 0.00478 * f64::from(node_sin);
    let (along_sin, along_cos) = turn(along);
    let (tilt_sin, tilt_cos) = turn(23.439291 - 0.0130042 * t + 0.00256 * f64::from(node_cos));
    // the sun over the turning earth: x to the spring point, z to the pole
    let sun = Vec3::new(along_cos, tilt_cos * along_sin, tilt_sin * along_sin);

    let sidereal = 280.46061837 + 360.98564736629 * days + 0.000387933 * t * t;
    let (here_sin, here_cos) = turn(sidereal + longitude);
    let (lat_sin, lat_cos) = turn(latitude);
    let out = sun.x * here_cos + sun.y * here_sin;
    Vec3::new(
        sun.y * here_cos - sun.x * here_sin,
        lat_cos * out + lat_sin * sun.z,
        lat_sin * out - lat_cos * sun.z,
    )
}

/// A colour that follows the day: `night` at `day` 0, `twilight` at 0.5, `full` at 1 (`day` as in
/// [`Daylight::day`]), mixed per channel between neighbouring keys. For sky, fog or grade colours.
pub fn day_color(day: f32, night: Srgba8, twilight: Srgba8, full: Srgba8) -> Srgba8 {
    let d = if day.is_finite() {
        day.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if d < 0.5 {
        mix(night, twilight, d * 2.0)
    } else {
        mix(twilight, full, d * 2.0 - 1.0)
    }
}

/// Smoothstep on 0..1, clamped.
fn smooth(a: f32) -> f32 {
    let a = a.clamp(0.0, 1.0);
    a * a * (3.0 - 2.0 * a)
}

/// Per-channel mix of two sRGB colours (on the 8-bit codes, rounded); the result is opaque.
fn mix(a: Srgba8, b: Srgba8, t: f32) -> Srgba8 {
    let one = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Srgba8::rgb(one(a.r, b.r), one(a.g, b.g), one(a.b, b.b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_color_passes_through_its_keys() {
        let (n, t, f) = (
            Srgba8::rgb(0, 0, 40),
            Srgba8::rgb(200, 100, 0),
            Srgba8::rgb(100, 150, 250),
        );
        assert_eq!(day_color(0.0, n, t, f), n);
        assert_eq!(day_color(0.5, n, t, f), t);
        assert_eq!(day_color(1.0, n, t, f), f);
        assert_eq!(day_color(0.25, n, t, f), Srgba8::rgb(100, 50, 20));
        assert_eq!(day_color(f32::NAN, n, t, f), n);
    }

    #[test]
    fn noon_sun_is_high_on_the_noon_side_and_bright() {
        let c = DayCycle::default();
        let l = c.at(720.0);
        assert!(l.day == 1.0 && l.sun.strength == c.sun_strength && l.sun.color == c.sun_high);
        // light travels down and away from the south (noon side +1)
        assert!(l.sun.dir.y < -0.8 && l.sun.dir.z < 0.0 && l.sun.dir.x.abs() < 1e-4);
        assert_eq!(l.ambient_color, c.ambient_day.0);
        assert!((l.ambient_strength - c.ambient_day.1).abs() < 1e-6);
        let north = DayCycle {
            noon_side: -1.0,
            ..c
        }
        .at(720.0);
        assert!(north.sun.dir.z > 0.0);
    }

    #[test]
    fn sun_rises_in_the_east_and_night_has_the_moon() {
        let c = DayCycle::default();
        let morning = c.at(c.sunrise + 1.0);
        assert!(morning.sun.dir.x < -0.9 && morning.sun.strength < 0.01 && morning.day < 0.01);
        let evening = c.at(c.sunrise + c.day_length - 1.0);
        assert!(evening.sun.dir.x > 0.9);
        let midnight = c.at(0.0);
        assert!(midnight.day == 0.0 && midnight.sun.color == c.moon);
        assert!((midnight.sun.strength - c.moon_strength).abs() < 1e-6);
        assert_eq!(
            (midnight.ambient_color, midnight.ambient_strength),
            c.ambient_night
        );
    }

    #[test]
    fn min_elevation_keeps_the_light_off_the_horizon() {
        let free = DayCycle::default();
        let low = DayCycle {
            min_elevation: 0.2,
            ..free
        };
        let (a, b) = (free.at(free.sunrise + 1.0), low.at(free.sunrise + 1.0));
        assert!(a.sun.dir.y > -0.01, "unclamped: grazing light");
        assert!((b.sun.dir.y + det::sin(0.2)).abs() < 1e-6);
        assert!(b.sun.dir.x < -0.9, "still in the east");
        assert_eq!(
            (b.sun.strength, b.sun.color, b.day),
            (a.sun.strength, a.sun.color, a.day)
        );
        // the moon too, and nothing above the limit changes
        let dusk_moon = low.at(free.sunrise + free.day_length + 1.0);
        assert!((dusk_moon.sun.dir.y + det::sin(0.2)).abs() < 1e-6);
        assert_eq!(low.at(720.0), free.at(720.0));
        // no limit: any value <= 0 gives the default's light
        let off = DayCycle {
            min_elevation: -1.0,
            ..free
        };
        for m in (0..1440).step_by(7) {
            assert_eq!(off.at(m as f32), free.at(m as f32));
        }
    }

    #[test]
    fn the_sun_stands_where_almanacs_say() {
        let degrees = |v: Vec3| {
            let up = f64::from(det::atan2(v.y, det::hypot(v.x, v.z))).to_degrees();
            // clockwise from north
            let round = f64::from(det::atan2(v.x, -v.z)).to_degrees();
            (up, round.rem_euclid(360.0))
        };
        // Reda and Andreas, "Solar Position Algorithm" (NREL/TP-560-34302), example: elevation
        // without refraction and azimuth at 19:30:30 universal time
        let golden = degrees(sun_at(
            39.742476,
            -105.1786,
            (2003, 10, 17),
            19.0 * 60.0 + 30.5,
        ));
        assert!((golden.0 - 39.872).abs() < 0.02, "{golden:?}");
        assert!((golden.1 - 194.340).abs() < 0.02, "{golden:?}");
        // from the pole the elevation is the declination: Meeus, example 25.a, and the equinox of
        // 20 March 2000 at 7:35
        let pole = |date, utc| degrees(sun_at(90.0, 0.0, date, utc)).0;
        assert!((pole((1992, 10, 13), 0.0) + 7.785).abs() < 0.01);
        assert!(pole((2000, 3, 20), 455.0).abs() < 0.01);
        // south of the equator it passes the north
        let sydney = degrees(sun_at(-33.87, 151.21, (2026, 6, 21), 115.0));
        assert!(
            (sydney.0 - (90.0 - 33.87 - 23.44)).abs() < 0.1,
            "{sydney:?}"
        );
        assert!(sydney.1 < 5.0 || sydney.1 > 355.0, "{sydney:?}");
    }

    #[test]
    fn a_day_cycle_follows_a_given_sun() {
        let c = DayCycle::default();
        let high = Vec3::new(0.6, 0.8, 0.0);
        let noon = c.under(high);
        assert!((noon.sun.dir + high).length() < 1e-6 && noon.sun.color == c.sun_high);
        assert_eq!((noon.day, noon.sun.strength), (1.0, c.sun_strength));
        let night = c.under(-high);
        assert!(
            (night.sun.dir + high).length() < 1e-6,
            "a full moon opposite"
        );
        assert_eq!((night.day, night.sun.color), (0.0, c.moon));
        let low = Vec3::new(1.0, 0.01, 0.0);
        let steep = DayCycle {
            min_elevation: 0.2,
            ..c
        };
        assert!((steep.under(low).sun.dir.y + det::sin(0.2)).abs() < 1e-6);
        let dawn = c.under(low);
        assert!(dawn.day < 0.05 && dawn.sun.strength < 0.05);
    }

    #[test]
    fn time_wraps_around_the_day() {
        let c = DayCycle::default();
        assert_eq!(c.at(600.0), c.at(600.0 + 1440.0));
        assert_eq!(c.at(600.0), c.at(600.0 - 1440.0));
        assert_eq!(c.at(f32::NAN), c.at(c.sunrise));
    }
}
