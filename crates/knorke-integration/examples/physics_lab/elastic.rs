//! Axisymmetric elastic rings at fixed heights. A damped hoop spring pulls each ring
//! toward its rest radius. The hose also shares radial forces between adjacent rings.
//! Unilateral contact keeps the bore outside the moving tool.

use super::friction::SlidingFriction;
use knorke_math::det;
use knorke_physics::liquid::{BodyFilm, Material};

pub(super) const TAPER_LENGTH: f32 = 3.35;
pub(super) const TAPER_RADIUS: f32 = 0.88;
pub(super) const TAPER_SHAFT: f32 = 1.0;
pub(super) const BALL_RADIUS: f32 = 0.73;
pub(super) const BALL_SHAFT_RADIUS: f32 = 0.22;
pub(super) const BALL_SHAFT_LENGTH: f32 = 3.1;
pub(super) const ROUNDED_LENGTH: f32 = 2.55;
// Veale et al. (2015): 13.12 cm erect length and 11.66 cm circumference.
const CM_PER_UNIT: f32 = 13.12 / ROUNDED_LENGTH;
// Stretched-state glans length from Mehraban et al. (2007).
pub(super) const ROUNDED_TIP: f32 = 3.04 / CM_PER_UNIT;
// Approximate 4 cm head diameter at the rim, scaling the resting
// head-to-shaft ratio reported by Nguyen Hoai et al. (2021).
const ROUNDED_RADIUS: f32 = 0.456;
const ROUNDED_SHAFT: f32 = 0.428;
const REST_CURVE: f32 = 0.065;
const NARROW_REST: f32 = 0.060;
pub(super) const CANAL_DEEP_END: f32 = 1.9;
pub(super) const CANAL_ENTRANCE: f32 = 3.42;
const RING_SPACING: f32 = (CANAL_ENTRANCE - CANAL_DEEP_END) / 8.0;
const SOFT_OUTER_REST: [f32; 9] = [
    0.596, 0.706, 0.826, 0.906, 0.936, 0.936, 0.886, 0.796, 0.676,
];
const OUTWARD_TRANSFER: f32 = 0.30;
const REST: f32 = 0.39;
const REST_OUTER: f32 = 0.59;
const WALL_AREA_FACTOR: f32 = REST_OUTER * REST_OUTER - REST * REST;
const DT: f32 = 1.0 / 60.0;

/// Approximate compressible tissue: only part of the bore displacement moves the
/// outer surface. The rest reduces the wall thickness. This applies to the soft
/// opening, while the rubber hose keeps the area of its wall.
pub(super) fn soft_outer_radius(section: usize, bore_radius: f32) -> f32 {
    SOFT_OUTER_REST[section] + OUTWARD_TRANSFER * (bore_radius - NARROW_REST)
}

pub(super) fn rounded_section_width(radius: f32) -> f32 {
    0.66 + radius * 0.48
}

pub(super) fn rounded_section_depth(radius: f32) -> f32 {
    // Narrow sections rest with only a thin front-to-back gap. A loaded
    // section approaches a round cross-section, as does the shaft.
    0.14 + radius * 1.5
}

pub(super) fn canal_center(height: f32) -> f32 {
    let depth = ((CANAL_ENTRANCE - height) / (CANAL_ENTRANCE - CANAL_DEEP_END)).clamp(0.0, 1.0);
    depth * depth * 0.36
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Tool {
    Point,
    Ball,
    Rounded,
}

impl Tool {
    fn limits(self) -> (f32, f32) {
        match self {
            Self::Point => (4.2, 0.32),
            Self::Ball => (4.65, 0.8),
            Self::Rounded => (4.65, 2.0),
        }
    }

    pub(super) fn radius_at(self, reference: f32, height: f32) -> f32 {
        let z = height - reference;
        match self {
            Self::Point if (0.0..=TAPER_LENGTH + TAPER_SHAFT).contains(&z) => {
                det::min(z / TAPER_LENGTH, 1.0) * TAPER_RADIUS
            }
            Self::Ball if z.abs() < BALL_RADIUS => {
                let sphere = (BALL_RADIUS * BALL_RADIUS - z * z).sqrt();
                if z >= 0.0 {
                    det::max(sphere, BALL_SHAFT_RADIUS)
                } else {
                    sphere
                }
            }
            Self::Ball if (0.0..=BALL_SHAFT_LENGTH).contains(&z) => BALL_SHAFT_RADIUS,
            Self::Rounded if (0.0..ROUNDED_TIP).contains(&z) => {
                let offset = 1.0 - z / ROUNDED_TIP;
                (1.0 - offset * offset).sqrt() * ROUNDED_RADIUS
            }
            Self::Rounded if (ROUNDED_TIP..=ROUNDED_LENGTH).contains(&z) => {
                let neck = ((z - ROUNDED_TIP) / 0.19).clamp(0.0, 1.0);
                let base = ((z - ROUNDED_TIP - 0.19) / 1.79).clamp(0.0, 1.0);
                ROUNDED_RADIUS
                    + (ROUNDED_SHAFT - ROUNDED_RADIUS) * smoothstep(neck)
                    + 0.035 * smoothstep(base)
            }
            _ => 0.0,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Ring {
    pub(super) height: f32,
    pub(super) radius: f32,
    speed: f32,
}

impl Ring {
    // Keep the annular area constant at each fixed height. The wall thins as the bore grows.
    pub(super) fn outer_radius(self) -> f32 {
        (self.radius * self.radius + WALL_AREA_FACTOR).sqrt()
    }
}

pub(super) struct Elastic {
    rings: [Ring; 9],
    count: usize,
    bend: f32,
    bend_speed: f32,
    folds: [f32; 2],
    slide: Option<SlideDrive>,
    pub(super) tool: Tool,
    /// Point of the taper or centre of the ball head.
    pub(super) tip: f32,
}

struct SlideDrive {
    material: SlidingFriction,
    speed: f32,
    film: Option<ContactFilm>,
}

#[derive(Clone, Copy)]
pub(super) enum Lubrication {
    Dry,
    SelfWet,
    ExternalGel,
}

#[derive(Clone, Copy, Default)]
pub(super) struct LubricationSettings {
    pub(super) wall: f32,
    pub(super) tip: f32,
    pub(super) gel: f32,
}

const WALL_FILM: Material = Material {
    adhesion: 0.001,
    friction_ratio: 0.28,
    ..Material::WATER
};
const TIP_FILM: Material = Material {
    friction_ratio: 0.24,
    ..WALL_FILM
};
const GEL_FILM: Material = Material {
    friction_ratio: 0.14,
    ..WALL_FILM
};

struct ContactFilm {
    rings: [BodyFilm; 9],
    tip: BodyFilm,
    gel: BodyFilm,
    secretion_rate: f32,
    tip_rate: f32,
}

impl ContactFilm {
    fn factor(&self, ring: usize, tool: Tool, axial_offset: f32) -> f32 {
        let tip_weight = if tool == Tool::Rounded && axial_offset >= 0.0 {
            smoothstep(((ROUNDED_TIP * 0.92 - axial_offset) / (ROUNDED_TIP * 0.55)).clamp(0.0, 1.0))
        } else {
            0.0
        };
        let tip_factor = 1.0 + tip_weight * (self.tip.friction_ratio(TIP_FILM) - 1.0);
        det::min(
            det::min(
                self.rings[ring].friction_ratio(WALL_FILM),
                self.gel.friction_ratio(GEL_FILM),
            ),
            tip_factor,
        )
    }
}

impl Elastic {
    pub(super) fn new(hose: bool, tool: Tool) -> Self {
        let rest = if tool == Tool::Rounded {
            NARROW_REST
        } else {
            REST
        };
        Self {
            rings: core::array::from_fn(|i| Ring {
                height: match (hose, tool) {
                    (_, Tool::Rounded) => CANAL_DEEP_END + i as f32 * RING_SPACING,
                    (true, _) => 1.65 + i as f32 * 0.254,
                    _ => 2.65,
                },
                radius: rest,
                speed: 0.0,
            }),
            count: if hose { 9 } else { 1 },
            bend: 0.0,
            bend_speed: 0.0,
            folds: [0.0; 2],
            slide: None,
            tool,
            tip: tool.limits().0,
        }
    }

    pub(super) fn rings(&self) -> &[Ring] {
        &self.rings[..self.count]
    }

    pub(super) fn set_friction(&mut self, material: SlidingFriction) {
        self.slide = Some(SlideDrive {
            material,
            speed: 0.0,
            film: None,
        });
    }

    pub(super) fn set_lubrication(&mut self, lubrication: Lubrication) {
        let mut settings = LubricationSettings::default();
        match lubrication {
            Lubrication::Dry => {}
            Lubrication::SelfWet => settings.wall = 1.0,
            Lubrication::ExternalGel => settings.gel = 1.0,
        }
        self.set_lubrication_settings(settings);
    }

    pub(super) fn set_lubrication_settings(&mut self, settings: LubricationSettings) {
        self.set_friction(SlidingFriction::new(0.95, 0.68).unwrap());
        if settings.wall == 0.0 && settings.tip == 0.0 && settings.gel == 0.0 {
            return;
        }
        let bare = BodyFilm::new(1.0).unwrap();
        let mut gel = bare;
        gel.seep(GEL_FILM, settings.gel * GEL_FILM.adhesion, 1.0)
            .unwrap();
        self.slide.as_mut().unwrap().film = Some(ContactFilm {
            rings: [bare; 9],
            tip: bare,
            gel,
            secretion_rate: settings.wall * 0.00072,
            tip_rate: settings.tip * 0.00125,
        });
    }

    /// Advances a unit-mass tool under a prescribed force and returns the
    /// fraction of the push load available to excite bending at contact.
    fn advance_driven_tool(&mut self, tick: u64, start: f32, end: f32, rest: f32) -> f32 {
        let contact_scale = if self.count == 1 { 190.0 } else { 25.0 };
        if tick >= 24
            && let Some(film) = self.slide.as_mut().and_then(|slide| slide.film.as_mut())
        {
            if film.secretion_rate > 0.0 {
                for ring in &mut film.rings[..self.count] {
                    ring.seep(WALL_FILM, film.secretion_rate, DT).unwrap();
                }
            }
            film.tip.seep(TIP_FILM, film.tip_rate, DT).unwrap();
        }
        let film = self.slide.as_ref().and_then(|slide| slide.film.as_ref());
        let mut normal = 0.0;
        let mut friction_load = 0.0;
        let mut wedge = 0.0;
        for (i, ring) in self.rings().iter().enumerate() {
            let radius = self.contact_radius(ring.height);
            let squeeze = det::max(radius - rest, 0.0) * contact_scale;
            if squeeze > 0.0 {
                let below = self.tool.radius_at(self.tip, ring.height - 0.02);
                let above = self.tool.radius_at(self.tip, ring.height + 0.02);
                let slope = ((above - below) / 0.04).clamp(-1.5, 1.5);
                normal += squeeze;
                let factor = film.map_or(1.0, |f| f.factor(i, self.tool, ring.height - self.tip));
                friction_load += squeeze * factor;
                wedge += squeeze * slope;
            }
        }

        let push = if self.tool == Tool::Rounded {
            35.0
        } else {
            22.0
        };
        let force = if tick < 165 {
            -push * smoothstep((tick.saturating_sub(24) as f32 / 18.0).clamp(0.0, 1.0))
        } else {
            56.0 * smoothstep(((tick - 165) as f32 / 12.0).clamp(0.0, 1.0))
        };
        let slide = self.slide.as_mut().expect("driven tool");
        let driven = (force - 8.0 * slide.speed + wedge) * DT;
        let delta = slide.material.step(slide.speed, driven, friction_load * DT) * DT;
        let next = (self.tip + delta).clamp(end, start);
        slide.speed = (next - self.tip) / DT;
        self.tip = next;
        if force < 0.0 {
            (normal / -force).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    pub(super) fn bend_at(&self, height: f32) -> f32 {
        let toward_handle = ((height - self.tip) / ROUNDED_LENGTH).clamp(0.0, 1.0);
        let reach = 1.0 - toward_handle;
        let resting = if self.tool == Tool::Rounded {
            REST_CURVE
        } else {
            0.0
        };
        (resting + self.bend) * reach * reach
    }

    /// Interpolates the two labial loads between the left and right sides.
    pub(super) fn fold_load(&self, side: f32) -> f32 {
        let right = (side + 1.0) * 0.5;
        (1.0 - right) * self.folds[0] + right * self.folds[1]
    }

    fn contact_radius(&self, height: f32) -> f32 {
        let radius = self.tool.radius_at(self.tip, height);
        if self.tool != Tool::Rounded || radius == 0.0 {
            return radius;
        }
        let offset = self.bend_at(height) - self.bore_offset(height);
        radius + offset.abs() / rounded_section_width(radius)
    }

    /// Let compressed tissue follow the curved contact surface. Near the apex,
    /// blend into the stationary canal so the wall joins the unloaded section.
    pub(super) fn bore_offset(&self, height: f32) -> f32 {
        let radius = self.tool.radius_at(self.tip, height);
        let contact = ((radius - NARROW_REST) / 0.16).clamp(0.0, 1.0);
        self.bend_at(height) * smoothstep(contact)
    }

    /// Sample the deformed wall between the simulation rings. An interpolated
    /// ring alone can miss the shoulder of the head as it moves between rings.
    pub(super) fn rendered_bore_radius(&self, height: f32) -> f32 {
        let position = (height - CANAL_DEEP_END) / RING_SPACING;
        let lower = (position as usize).min(self.count - 2);
        let a = self.rings[lower].radius;
        let b = self.rings[lower + 1].radius;
        let radius = a + (b - a) * (position - lower as f32).clamp(0.0, 1.0);
        det::max(radius, self.contact_radius(height))
    }

    pub(super) fn step(&mut self, tick: u64) {
        let (start, end) = self.tool.limits();
        let rest = if self.tool == Tool::Rounded {
            NARROW_REST
        } else {
            REST
        };
        let push_load = if self.slide.is_some() {
            self.advance_driven_tool(tick, start, end, rest)
        } else {
            // Prescribed travel is used by geometry tests that isolate the contact shape.
            let descent = (tick.saturating_sub(24) as f32 / 120.0).clamp(0.0, 1.0);
            let lift = (tick.saturating_sub(165) as f32 / 78.0).clamp(0.0, 1.0);
            let travel = if self.tool == Tool::Rounded {
                smoothstep(descent) - smoothstep(lift)
            } else {
                descent - lift
            };
            self.tip = start - travel * (start - end);
            0.0
        };
        let previous = self.rings;

        if self.tool == Tool::Rounded {
            // A small lateral share of the radial squeeze excites the compliant shaft.
            let load: f32 = self
                .rings()
                .iter()
                .map(|ring| det::max(self.tool.radius_at(self.tip, ring.height) - rest, 0.0))
                .sum();
            let target = (0.13 + 0.065 * push_load) * load / (0.7 + load);
            self.bend_speed += DT * (124.0 * (target - self.bend) - 19.0 * self.bend_speed);
            self.bend += DT * self.bend_speed;
        }

        for i in 0..self.count {
            let ring = previous[i];
            let lower = previous[i.saturating_sub(1)].radius;
            let upper = previous[(i + 1).min(self.count - 1)].radius;
            let spring = 95.0 * (rest - ring.radius);
            let coupling = 42.0 * (lower + upper - 2.0 * ring.radius);
            let speed = ring.speed + DT * (spring + coupling - 13.0 * ring.speed);
            let free = ring.radius + DT * speed;
            let contact = self.contact_radius(ring.height);
            let radius = det::max(free, contact);
            self.rings[i].radius = radius;
            self.rings[i].speed = (radius - ring.radius) / DT;
        }
        if self.tool == Tool::Rounded {
            let entrance = self.rings[self.count - 1];
            let spreading = ((entrance.radius - NARROW_REST) / 0.49).clamp(0.0, 1.0);
            let lateral = (self.bend_at(entrance.height) * 2.5).clamp(-0.3, 0.3);
            for (load, bias) in self.folds.iter_mut().zip([-lateral, lateral]) {
                let target = (spreading * (1.0 + bias)).clamp(0.0, 1.0);
                let response = if target > *load { 0.25 } else { 0.11 };
                *load += (target - *load) * response;
            }
        }
    }
}

fn smoothstep(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loaded_canal_conforms_to_the_curved_profile() {
        let mut lab = Elastic::new(true, Tool::Rounded);
        for tick in 1..=160 {
            lab.step(tick);
        }
        let ring = lab.rings()[3];
        let body = lab.tool.radius_at(lab.tip, ring.height);
        assert!(body > 0.4);
        assert!((lab.bore_offset(ring.height) - lab.bend_at(ring.height)).abs() < 0.005);
        assert!(
            (0.0..0.02).contains(&(ring.radius - body)),
            "radial clearance {}",
            ring.radius - body
        );
        for i in 0..=160 {
            let height = CANAL_DEEP_END + i as f32 * RING_SPACING / 20.0;
            assert!(lab.rendered_bore_radius(height) >= lab.contact_radius(height));
        }
    }

    #[test]
    fn anatomy_uses_one_scale_for_the_canal_and_tool() {
        let waist = Tool::Rounded.radius_at(0.0, ROUNDED_LENGTH / 2.0);
        let a = waist * rounded_section_width(waist);
        let b = waist * rounded_section_depth(waist);
        let perimeter =
            core::f32::consts::PI * (3.0 * (a + b) - ((3.0 * a + b) * (a + 3.0 * b)).sqrt());
        assert!((perimeter * CM_PER_UNIT - 11.66).abs() < 0.1);
        assert!((ROUNDED_TIP * CM_PER_UNIT - 3.04).abs() < 0.01);
        let rim = Tool::Rounded.radius_at(0.0, ROUNDED_TIP);
        let mean_diameter = rim * (rounded_section_width(rim) + rounded_section_depth(rim));
        assert!((mean_diameter * CM_PER_UNIT - 4.0).abs() < 0.1);
        let mut length = 0.0;
        for i in 0..80 {
            let step = RING_SPACING / 10.0;
            let height = CANAL_DEEP_END + i as f32 * step;
            let dy = canal_center(height + step) - canal_center(height);
            length += (step * step + dy * dy).sqrt();
        }
        assert!((length * CM_PER_UNIT - 8.1).abs() < 0.1);
    }

    #[test]
    fn anatomical_canal_is_a_near_closed_slit_at_rest_and_after_withdrawal() {
        let mut lab = Elastic::new(true, Tool::Rounded);
        for tick in 1..=288 {
            lab.step(tick);
            if tick < 25 || tick == 288 {
                for ring in &lab.rings()[1..6] {
                    let gap = 2.0 * ring.radius * rounded_section_depth(ring.radius);
                    assert!(gap < 0.045, "rest gap {gap}");
                }
            }
        }
    }

    #[test]
    fn resting_curve_and_labial_folds_respond_to_contact() {
        let mut lab = Elastic::new(true, Tool::Rounded);
        lab.set_friction(SlidingFriction::new(0.23, 0.14).unwrap());
        let rest_curve = lab.bend_at(lab.tip);
        assert!(rest_curve > 0.04);
        let mut peak_load: f32 = 0.0;
        let mut peak_bend: f32 = 0.0;
        let mut max_asymmetry: f32 = 0.0;
        for tick in 1..=288 {
            lab.step(tick);
            let left = lab.fold_load(-1.0);
            let right = lab.fold_load(1.0);
            peak_load = det::max(peak_load, right);
            max_asymmetry = det::max(max_asymmetry, right - left);
            peak_bend = det::max(peak_bend, lab.bend_at(lab.tip) - rest_curve);
        }
        assert!(peak_load > 0.5);
        assert!(max_asymmetry > 0.05);
        assert!(peak_bend > 0.06);
        assert!(lab.fold_load(1.0) < 0.03);
        assert!((lab.bend_at(lab.tip) - rest_curve).abs() < 0.01);
    }

    #[test]
    fn a_fixed_push_can_stall_against_dry_rubber() {
        let mut dry = Elastic::new(true, Tool::Ball);
        dry.set_friction(SlidingFriction::new(0.95, 0.68).unwrap());
        let mut moist = Elastic::new(true, Tool::Ball);
        moist.set_friction(SlidingFriction::new(0.23, 0.14).unwrap());
        for tick in 1..=146 {
            dry.step(tick);
            moist.step(tick);
        }
        let dry_at_contact = dry.tip;
        for tick in 147..165 {
            dry.step(tick);
            moist.step(tick);
        }
        assert!(dry.tip > dry.rings()[0].height + BALL_RADIUS);
        assert!((dry.tip - dry_at_contact).abs() < 0.12);
        assert!(moist.tip + BALL_RADIUS < moist.rings()[0].height);
    }

    #[test]
    fn low_friction_material_moves_further_under_the_same_drive() {
        for (hose, tool) in [
            (false, Tool::Point),
            (true, Tool::Point),
            (true, Tool::Ball),
            (true, Tool::Rounded),
        ] {
            let mut dry = Elastic::new(hose, tool);
            dry.set_friction(SlidingFriction::new(0.95, 0.68).unwrap());
            let mut moist = Elastic::new(hose, tool);
            moist.set_friction(SlidingFriction::new(0.23, 0.14).unwrap());
            let mut extra_travel = 0.0;
            let mut peak_dry_bend = 0.0;
            let resting = dry.bend_at(dry.tip);
            let mut deepest_dry_tip = dry.tip;
            for tick in 1..=288 {
                dry.step(tick);
                moist.step(tick);
                deepest_dry_tip = det::min(deepest_dry_tip, dry.tip);
                peak_dry_bend = det::max(peak_dry_bend, (dry.bend_at(dry.tip) - resting).abs());
                if (95..=175).contains(&tick) {
                    extra_travel = det::max(extra_travel, dry.tip - moist.tip);
                }
            }
            assert!(extra_travel > 0.15, "difference {extra_travel}");
            if tool == Tool::Rounded {
                assert!(
                    deepest_dry_tip < CANAL_ENTRANCE - 0.1,
                    "dry tip {deepest_dry_tip}"
                );
                assert!(peak_dry_bend > 0.08);
                assert!((dry.bend_at(dry.tip) - resting).abs() < 0.01);
            }
            assert!((dry.tip - tool.limits().0).abs() < 0.04);
            assert!((moist.tip - tool.limits().0).abs() < 0.04);
        }
    }

    #[test]
    fn rounded_body_bends_under_contact_and_relaxes_after_removal() {
        let mut lab = Elastic::new(true, Tool::Rounded);
        let resting = lab.bend_at(lab.tip);
        let mut peak = 0.0;
        for tick in 1..=288 {
            lab.step(tick);
            let displacement = lab.bend_at(lab.tip) - resting;
            if tick < 25 {
                assert_eq!(displacement, 0.0);
            }
            for ring in lab.rings() {
                assert!(ring.radius >= lab.contact_radius(ring.height));
            }
            peak = det::max(peak, displacement.abs());
            assert!(lab.bend_at(lab.tip + ROUNDED_LENGTH).abs() < 1e-6);
        }
        assert!((0.07..=0.16).contains(&peak), "peak bend {peak}");
        assert!((lab.bend_at(lab.tip) - resting).abs() < 0.01);
    }

    #[test]
    fn rounded_body_opens_the_narrow_bore_and_it_recovers() {
        let mut lab = Elastic::new(true, Tool::Rounded);
        let mut widest = NARROW_REST;
        let outer_at_rest = soft_outer_radius(8, NARROW_REST);
        let mut largest_wall_loss = 0.0;
        for tick in 1..=288 {
            lab.step(tick);
            assert!(lab.tip > lab.rings()[0].height);
            for ring in lab.rings() {
                assert!(ring.radius >= lab.tool.radius_at(lab.tip, ring.height));
                widest = det::max(widest, ring.radius);
            }
            let bore = lab.rings()[8].radius;
            let opening_change = bore - NARROW_REST;
            let outside_change = soft_outer_radius(8, bore) - outer_at_rest;
            if opening_change > 0.05 {
                assert!(outside_change < opening_change * 0.5);
                largest_wall_loss = det::max(largest_wall_loss, opening_change - outside_change);
            }
        }
        assert!(widest > NARROW_REST * 3.0);
        assert!(largest_wall_loss > 0.2);
        assert!(
            lab.rings()
                .iter()
                .all(|ring| (ring.radius - NARROW_REST).abs() < 0.025)
        );
    }

    #[test]
    fn ball_head_opens_the_hose_from_top_to_bottom_then_clears_it() {
        let mut experiment = Elastic::new(true, Tool::Ball);
        experiment.step(65);
        let rings = experiment.rings();
        assert!(rings[8].radius > rings[0].radius + 0.2);
        assert!(rings[8].outer_radius() > rings[8].radius);

        for tick in 66..=122 {
            experiment.step(tick);
        }
        let rings = experiment.rings();
        assert!(rings[0].radius > rings[8].radius + 0.2);

        for tick in 123..=165 {
            experiment.step(tick);
        }
        assert!(experiment.tip + BALL_RADIUS < experiment.rings()[0].height);
        assert!(
            experiment
                .rings()
                .iter()
                .all(|ring| (ring.radius - REST).abs() < 0.05)
        );
    }

    #[test]
    fn both_experiments_clear_the_cone_and_return_to_rest() {
        for hose in [false, true] {
            let mut experiment = Elastic::new(hose, Tool::Point);
            for tick in 1..=288 {
                experiment.step(tick);
                for ring in experiment.rings() {
                    let contact = experiment.tool.radius_at(experiment.tip, ring.height);
                    assert!(ring.radius >= contact);
                    let outer = ring.outer_radius();
                    assert!(
                        (outer * outer - ring.radius * ring.radius - WALL_AREA_FACTOR).abs() < 1e-6
                    );
                }
                if tick == 153 {
                    let top = experiment.rings().last().unwrap().radius;
                    assert!(top > if hose { 0.8 } else { 0.55 });
                    if hose {
                        assert!(top > experiment.rings()[0].radius + 0.4);
                    }
                }
            }
            for ring in experiment.rings() {
                assert!((ring.radius - REST).abs() < 0.025);
            }
        }
    }
    #[test]
    fn surface_films_change_motion_under_the_same_force() {
        for tool in [Tool::Ball, Tool::Rounded] {
            let mut runs = [
                Lubrication::Dry,
                Lubrication::SelfWet,
                Lubrication::ExternalGel,
            ]
            .map(|lubrication| {
                let mut lab = Elastic::new(true, tool);
                lab.set_lubrication(lubrication);
                lab
            });
            let ratio = |lab: &Elastic| {
                lab.slide
                    .as_ref()
                    .unwrap()
                    .film
                    .as_ref()
                    .map_or(1.0, |f| f.factor(4, lab.tool, 1.85))
            };
            assert_eq!(ratio(&runs[1]), 1.0);
            assert!(ratio(&runs[2]) < 0.25);
            let mut self_gain = 0.0;
            let mut gel_gain = 0.0;
            for tick in 1..=164 {
                for lab in &mut runs {
                    lab.step(tick);
                }
                self_gain = det::max(self_gain, runs[0].tip - runs[1].tip);
                gel_gain = det::max(gel_gain, runs[1].tip - runs[2].tip);
            }
            assert!(ratio(&runs[1]) < 0.85 && ratio(&runs[1]) > ratio(&runs[2]));
            assert!(
                self_gain > 0.08 && gel_gain > 0.08,
                "{self_gain} {gel_gain}"
            );
        }
    }

    #[test]
    fn tip_moisture_reduces_friction_only_on_the_tip() {
        let mut lab = Elastic::new(true, Tool::Rounded);
        lab.set_lubrication_settings(LubricationSettings {
            tip: 1.0,
            ..LubricationSettings::default()
        });
        for tick in 1..=100 {
            lab.step(tick);
        }
        let film = lab.slide.as_ref().unwrap().film.as_ref().unwrap();
        assert!(film.factor(4, Tool::Rounded, ROUNDED_TIP * 0.30) < 0.5);
        assert_eq!(film.factor(4, Tool::Rounded, ROUNDED_TIP + 0.10), 1.0);
        assert_eq!(film.rings[4].volume(), 0.0);
    }
}
