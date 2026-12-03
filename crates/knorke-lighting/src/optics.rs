//! CPU reference optics for transparent media such as water (ADR 0037): Snell refraction,
//! Fresnel reflectance, Beer attenuation with approximate ambient in-scattering, fog and a
//! caustic estimate. The host samples scene radiance along the returned directions and
//! composites in linear space. All positions and directions are in one world space with +Z up.

use knorke_math::{Vec3, det};

/// Optical coefficients in linear RGB, per unit path length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpticalMaterial {
    /// Liquid index relative to air.
    pub index_of_refraction: f32,
    /// Absorption coefficient for each RGB channel.
    pub absorption: Vec3,
    /// Scattering coefficient for each RGB channel.
    pub scattering: Vec3,
}

impl OpticalMaterial {
    /// Illustrative clear water, with stronger absorption in the red channel.
    pub const WATER: Self = Self {
        index_of_refraction: 1.333,
        absorption: Vec3::new(0.35, 0.06, 0.02),
        scattering: Vec3::new(0.015, 0.025, 0.03),
    };

    /// `true` for an index of refraction in `0.01..=100` and finite, non-negative
    /// absorption and scattering coefficients.
    pub fn is_valid(self) -> bool {
        let amount = |v: f32| (0.0..=1.0e12).contains(&v);
        (0.01..=100.0).contains(&self.index_of_refraction)
            && [self.absorption, self.scattering]
                .into_iter()
                .all(|v| [v.x, v.y, v.z].into_iter().all(amount))
    }

    /// Estimates caustic gain on an arbitrarily oriented receiver plane.
    /// Each surface sample is a world position and a unit outward normal.
    /// The receiver supplies a point and a unit normal. The incident light
    /// direction points toward the liquid. The host resolves occlusion.
    pub fn projected_caustic_gain(
        self,
        surface: [(Vec3, Vec3); 3],
        light: Vec3,
        receiver: (Vec3, Vec3),
        options: Optics,
    ) -> f32 {
        if !options.caustics || !options.refraction {
            return 1.0;
        }
        let project = |position: Vec3, ray: Vec3| {
            let cosine = ray.dot(receiver.1);
            if cosine.abs() < 1.0e-5 {
                return None;
            }
            let distance = (receiver.0 - position).dot(receiver.1) / cosine;
            (distance > 0.0 && distance.is_finite()).then(|| position + ray * distance)
        };
        let mut baseline = [Vec3::ZERO; 3];
        let mut refracted = [Vec3::ZERO; 3];
        for (i, (position, normal)) in surface.into_iter().enumerate() {
            if light.dot(normal) >= 0.0 {
                return 1.0;
            }
            let Some(ray) = self.interface(light, normal, options).transmission else {
                return 1.0;
            };
            let (Some(a), Some(b)) = (project(position, light), project(position, ray)) else {
                return 1.0;
            };
            baseline[i] = a;
            refracted[i] = b;
        }
        let area = |p: [Vec3; 3]| (p[1] - p[0]).cross(p[2] - p[0]).dot(receiver.1).abs();
        let initial = area(baseline);
        let focused = area(refracted);
        if initial <= 0.0 || !initial.is_finite() || !focused.is_finite() {
            return 1.0;
        }
        (initial / focused).clamp(0.0, 8.0)
    }

    /// Computes Snell refraction and unpolarized dielectric Fresnel.
    /// Incident and outward normal must be unit vectors. The exterior is air.
    pub fn interface(self, incident: Vec3, outward: Vec3, options: Optics) -> Interface {
        let entering = incident.dot(outward) <= 0.0;
        let (normal, eta) = if entering {
            (outward, 1.0 / self.index_of_refraction)
        } else {
            (-outward, self.index_of_refraction)
        };
        let cosine = (-normal.dot(incident)).clamp(0.0, 1.0);
        let reflection = incident + normal * (2.0 * cosine);
        let sin_transmitted_sq = eta * eta * (1.0 - cosine * cosine);
        if sin_transmitted_sq >= 1.0 && eta != 1.0 {
            return Interface {
                reflection,
                transmission: None,
                reflectance: 1.0,
            };
        }
        let transmitted_cosine = det::max(1.0 - sin_transmitted_sq, 0.0).sqrt();
        let reflectance = if !options.fresnel || eta == 1.0 {
            0.0
        } else {
            let s = (eta * cosine - transmitted_cosine) / (eta * cosine + transmitted_cosine);
            let p = (cosine - eta * transmitted_cosine) / (cosine + eta * transmitted_cosine);
            0.5 * (s * s + p * p)
        };
        let transmitted = if options.refraction {
            incident * eta + normal * (eta * cosine - transmitted_cosine)
        } else {
            incident
        };
        Interface {
            reflection,
            transmission: Some(transmitted),
            reflectance,
        }
    }

    /// Homogeneous Beer attenuation with a constant isotropic in-scattering
    /// approximation. Multiplies the scene and ambient radiance respectively.
    pub fn transport(self, distance: f32, options: Optics) -> Transport {
        let absorption = if options.absorption {
            self.absorption
        } else {
            Vec3::ZERO
        };
        let scattering = if options.scattering {
            self.scattering
        } else {
            Vec3::ZERO
        };
        let channel = |a, s| {
            let extinction: f32 = a + s;
            if extinction == 0.0 {
                return (1.0, 0.0);
            }
            let transmitted = det::exp(-extinction * det::max(distance, 0.0));
            (transmitted, (1.0 - transmitted) * s / extinction)
        };
        let (r, sr) = channel(absorption.x, scattering.x);
        let (g, sg) = channel(absorption.y, scattering.y);
        let (b, sb) = channel(absorption.z, scattering.z);
        Transport {
            transmittance: Vec3::new(r, g, b),
            in_scatter: Vec3::new(sr, sg, sb),
        }
    }
}

/// Independent optical work switches. Disable Fresnel to skip reflected radiance
/// sampling except at total internal reflection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Optics {
    /// Bend transmitted rays according to the index of refraction.
    pub refraction: bool,
    /// Weight the reflected ray with Fresnel reflectance.
    pub fresnel: bool,
    /// Apply absorption along the transmitted path.
    pub absorption: bool,
    /// Apply out-scattering and approximate ambient in-scattering.
    pub scattering: bool,
    /// Estimate focusing of refracted light onto a receiver plane.
    pub caustics: bool,
}

impl Default for Optics {
    fn default() -> Self {
        Self {
            refraction: true,
            fresnel: true,
            absorption: true,
            scattering: true,
            caustics: false,
        }
    }
}

/// Directions point away from the interface into their respective media.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interface {
    /// Reflected ray direction.
    pub reflection: Vec3,
    /// Absent under total internal reflection.
    pub transmission: Option<Vec3>,
    /// Fraction of light reflected at the interface.
    pub reflectance: f32,
}

/// Linear RGB weights for the background ray and ambient light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transport {
    /// Surviving original radiance per channel.
    pub transmittance: Vec3,
    /// Weight of the constant ambient radiance per channel.
    pub in_scatter: Vec3,
}

impl Transport {
    /// Grey fog with isotropic in-scattering. Optical depth is the integral
    /// of extinction along the ray through the fog, or extinction times
    /// distance for constant density. Zero gives clear air.
    pub fn fog(optical_depth: f32) -> Self {
        let transmittance = det::exp(-det::max(optical_depth, 0.0));
        let scatter = 1.0 - transmittance;
        Self {
            transmittance: Vec3::new(transmittance, transmittance, transmittance),
            in_scatter: Vec3::new(scatter, scatter, scatter),
        }
    }

    /// Applies volume attenuation and adds in-scattered light in linear RGB.
    pub fn through(self, background: Vec3, ambient: Vec3) -> Vec3 {
        Vec3::new(
            self.transmittance.x * background.x + self.in_scatter.x * ambient.x,
            self.transmittance.y * background.y + self.in_scatter.y * ambient.y,
            self.transmittance.z * background.z + self.in_scatter.z * ambient.z,
        )
    }

    /// Combines radiance sampled by the host. Inputs and output use linear light.
    pub fn shade(
        self,
        interface: Interface,
        reflected: Vec3,
        transmitted: Vec3,
        ambient: Vec3,
    ) -> Vec3 {
        let medium = self.through(transmitted, ambient);
        reflected * interface.reflectance + medium * (1.0 - interface.reflectance)
    }
}
