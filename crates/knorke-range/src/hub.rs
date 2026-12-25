//! The hub connecting the test worlds of `knorke-range` through walkthrough portals.
//!
//! Coordinate space: world space of `knorke-scene3d` (x east, y up, z south).

use knorke_math::{Srgba8, Vec2, Vec3};

use crate::beach;

/// One of the playable areas connected by portals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zone {
    /// Central yard with portals to every test world.
    #[default]
    Hub,
    /// Physics playground (`crate::play`): lances, slime, water, ice, crates, haunts.
    Play,
    /// Sunny beach (`crate::beach`): sand, surf, swimming and diving.
    Beach,
    /// First-person shooting range (`crate::Sim`): boards and guards.
    Range,
}

/// A walkthrough portal standing in a [`Zone`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Portal {
    /// Where walking through this portal leads.
    pub to: Zone,
    /// Centre of the threshold on the ground.
    pub at: Vec3,
    /// Facing direction of the arch in radians (0 faces south/+z, PI faces north/-z).
    pub yaw: f32,
    /// Emissive tint of the portal field.
    pub color: Srgba8,
    /// Sign text painted above the arch (`title\nsubtitle`).
    pub label: &'static str,
}

/// Horizontal distance from a portal centre that triggers a transition.
pub const TRIGGER_RADIUS: f32 = 1.05;
/// Maximum vertical offset from the portal ground to trigger.
pub const TRIGGER_HEIGHT: f32 = 2.4;
/// Ticks after arriving in a zone during which portals stay inactive.
pub const ARRIVAL_COOLDOWN: u32 = 45;

const GOLD: Srgba8 = Srgba8::rgb(236, 206, 102);

impl Portal {
    /// True if a figure or player at `pos` stands inside the portal threshold.
    #[must_use]
    pub fn entered(&self, pos: Vec3) -> bool {
        let dx = pos.x - self.at.x;
        let dz = pos.z - self.at.z;
        let dy = (pos.y - self.at.y).abs();
        dx * dx + dz * dz <= TRIGGER_RADIUS * TRIGGER_RADIUS && dy <= TRIGGER_HEIGHT
    }
}

/// All portals standing in `zone`.
#[must_use]
pub fn portals(zone: Zone) -> Vec<Portal> {
    match zone {
        Zone::Hub => vec![
            Portal {
                to: Zone::Play,
                at: Vec3::new(-4.2, 0.0, 10.5),
                yaw: 0.45,
                color: Srgba8::rgb(58, 204, 128),
                label: "Spielplatz\nPhysik, Lanzen, Schleim, Wasser",
            },
            Portal {
                to: Zone::Beach,
                at: Vec3::new(0.0, 0.0, 9.2),
                yaw: 0.0,
                color: Srgba8::rgb(58, 182, 228),
                label: "Badestrand\nMeer, Wellen, Tauchen",
            },
            Portal {
                to: Zone::Range,
                at: Vec3::new(4.2, 0.0, 10.5),
                yaw: -0.45,
                color: Srgba8::rgb(232, 134, 56),
                label: "Schießstand\nEgo-Sicht, Scheiben, Wachen",
            },
        ],
        Zone::Play => vec![Portal {
            to: Zone::Hub,
            at: Vec3::new(0.0, 0.0, 21.0),
            yaw: core::f32::consts::PI,
            color: GOLD,
            label: "Zum Hub\nAndere Welten",
        }],
        Zone::Beach => {
            let at = Vec2::new(0.0, 14.0);
            vec![Portal {
                to: Zone::Hub,
                at: Vec3::new(at.x, beach::height(at), at.y),
                yaw: core::f32::consts::PI,
                color: GOLD,
                label: "Zum Hub\nAndere Welten",
            }]
        }
        Zone::Range => vec![Portal {
            to: Zone::Hub,
            at: Vec3::new(0.0, 0.0, 24.0),
            yaw: core::f32::consts::PI,
            color: GOLD,
            label: "Zum Hub\nAndere Welten",
        }],
    }
}

/// Tracks the active zone and prevents instant bounce-back after a transition.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    zone: Zone,
    cooldown: u32,
}

impl Default for Gate {
    fn default() -> Self {
        Self::new(Zone::Hub)
    }
}

impl Gate {
    /// Starts in `zone` with the arrival cooldown armed.
    #[must_use]
    pub const fn new(zone: Zone) -> Self {
        Self {
            zone,
            cooldown: ARRIVAL_COOLDOWN,
        }
    }

    /// The zone currently active.
    #[must_use]
    pub const fn zone(&self) -> Zone {
        self.zone
    }

    /// Advances one tick and returns the next [`Zone`] if `pos` stepped into a portal.
    pub fn step(&mut self, pos: Vec3) -> Option<Zone> {
        if self.cooldown > 0 {
            self.cooldown -= 1;
            return None;
        }
        let next = portals(self.zone)
            .into_iter()
            .find(|p| p.entered(pos))
            .map(|p| p.to)?;
        self.zone = next;
        self.cooldown = ARRIVAL_COOLDOWN;
        Some(next)
    }

    /// Jumps directly to `zone` (e.g. via a shortcut key).
    pub fn go(&mut self, zone: Zone) {
        self.zone = zone;
        self.cooldown = ARRIVAL_COOLDOWN;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_portals_lead_to_every_world_and_back() {
        let hub_portals = portals(Zone::Hub);
        assert_eq!(hub_portals.len(), 3);
        for target in [Zone::Play, Zone::Beach, Zone::Range] {
            let p = hub_portals.iter().find(|p| p.to == target).expect("portal");
            // Spawn in hub is (0, 0, 16) — must not immediately trigger any portal.
            assert!(!p.entered(Vec3::new(0.0, 0.0, 16.0)));
            assert!(p.entered(p.at));
            let back = portals(target);
            assert_eq!(back.len(), 1);
            assert_eq!(back[0].to, Zone::Hub);
        }
    }

    #[test]
    fn gate_respects_arrival_cooldown_and_switches_zone() {
        let mut gate = Gate::new(Zone::Hub);
        let to_beach = portals(Zone::Hub)
            .into_iter()
            .find(|p| p.to == Zone::Beach)
            .expect("beach portal");
        // During cooldown it does not trigger.
        for _ in 0..ARRIVAL_COOLDOWN {
            assert_eq!(gate.step(to_beach.at), None);
        }
        assert_eq!(gate.step(to_beach.at), Some(Zone::Beach));
        assert_eq!(gate.zone(), Zone::Beach);
        // Immediately after arrival it stays on cooldown.
        let back = portals(Zone::Beach)[0];
        assert_eq!(gate.step(back.at), None);
    }
}
