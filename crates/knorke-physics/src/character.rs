//! Character movement (ADR 0034): move-and-slide for a kinematic body. The controller asks
//! the world with shape casts and returns where the body may go; it changes nothing itself.
//! [`World::drive_character`] turns the result into the body's velocity for the next step,
//! so the step moves it and it pushes dynamic bodies on the way.

use crate::UNKNOWN_BODY;
use crate::body::{BodyHandle, BodyKind};
use crate::dim::{Dim, Vector};
use crate::query::QueryFilter;
use crate::world::World;
use knorke_types::Diagnostic;

/// How a character moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterSettings {
    /// Gap kept to surfaces (world units).
    pub skin: f32,
    /// Steepest walkable ground as `cos(angle)` against "up" (0.7 ≈ 45°).
    pub min_ground_dot: f32,
    /// Steps up to this height are climbed (0 = off).
    pub step_height: f32,
    /// Most slide iterations per move.
    pub max_slides: u32,
    /// How far below the feet ground still counts (for `grounded`).
    pub ground_probe: f32,
}

impl Default for CharacterSettings {
    fn default() -> Self {
        Self {
            skin: 0.01,
            min_ground_dot: 0.7,
            step_height: 0.0,
            max_slides: 4,
            ground_probe: 0.05,
        }
    }
}

impl CharacterSettings {
    /// Values scaled for `unit` world units per metre (as `Settings::for_length_unit`).
    pub fn for_length_unit(mut self, unit: f32) -> Self {
        self.skin *= unit;
        self.step_height *= unit;
        self.ground_probe *= unit;
        self
    }
}

/// The outcome of a move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterMove<D: Dim> {
    /// Where the body ends up.
    pub position: D::Vector,
    /// Standing on walkable ground after the move.
    pub grounded: bool,
    /// Normal of that ground (zero if not grounded).
    pub ground_normal: D::Vector,
    /// Something blocked the way (the move was shortened or bent).
    pub blocked: bool,
}

impl<D: Dim> World<D> {
    /// Where kinematic or static-shaped `body` gets when it tries to move by `motion`,
    /// sliding along what it hits; `up` points away from the ground (unit vector).
    /// Bodies excluded by `filter` are passed through (e.g. leave crates out of the mask to
    /// push them instead of stopping). The body itself is always excluded.
    pub fn move_character(
        &self,
        body: BodyHandle<D>,
        motion: D::Vector,
        up: D::Vector,
        settings: &CharacterSettings,
        filter: &QueryFilter<D>,
    ) -> Result<CharacterMove<D>, Diagnostic> {
        let b = self
            .body(body)
            .ok_or_else(|| Diagnostic::error(UNKNOWN_BODY, "knorke.physics: no such body"))?;
        let filter = QueryFilter {
            exclude: Some(body),
            ..*filter
        };
        let shape = b.shape();
        let rot = b.rotation();
        let mut pos = b.position();
        let mut blocked = false;
        let mut grounded = false;
        let mut ground_normal = D::Vector::ZERO;
        let mut remaining = motion;
        for _ in 0..settings.max_slides {
            let len = remaining.length();
            if len <= 1e-7 {
                break;
            }
            let Some(hit) = self.shape_cast(shape, pos, rot, remaining, 1.0, &filter) else {
                pos += remaining;
                break;
            };
            blocked = true;
            // Keep the skin: back off along the direction of travel.
            let back = if hit.t * len > settings.skin {
                settings.skin / len
            } else {
                hit.t
            };
            pos += remaining * (hit.t - back);
            let n = hit.normal;
            let ground = n.dot(up) >= settings.min_ground_dot;
            if ground {
                grounded = true;
                ground_normal = n;
            }
            let mut rest = remaining * (1.0 - (hit.t - back));
            // A low wall: try to step over it.
            if !ground
                && settings.step_height > 0.0
                && let Some(p) = self.step_up(shape, pos, rot, rest, up, settings, &filter)
            {
                pos = p;
                grounded = true;
                ground_normal = up;
                break;
            }
            rest -= n * rest.dot(n);
            // Do not climb steep slopes by sliding: drop the upward part.
            if !ground && rest.dot(up) > 0.0 && n.dot(up) > 0.0 {
                rest -= up * rest.dot(up);
            }
            remaining = rest;
        }
        if !grounded {
            let probe = -up * (settings.ground_probe + settings.skin);
            if let Some(hit) = self.shape_cast(shape, pos, rot, probe, 1.0, &filter)
                && hit.normal.dot(up) >= settings.min_ground_dot
            {
                grounded = true;
                ground_normal = hit.normal;
            }
        }
        Ok(CharacterMove {
            position: pos,
            grounded,
            ground_normal,
            blocked,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn step_up(
        &self,
        shape: &D::Shape,
        pos: D::Vector,
        rot: D::Rotation,
        forward: D::Vector,
        up: D::Vector,
        settings: &CharacterSettings,
        filter: &QueryFilter<D>,
    ) -> Option<D::Vector> {
        let lift = up * settings.step_height;
        if self
            .shape_cast(shape, pos, rot, lift, 1.0, filter)
            .is_some()
        {
            return None;
        }
        let high = pos + lift;
        // Move forward on the step level; must get past the obstacle's edge.
        let ahead = forward - up * forward.dot(up);
        if ahead.length() <= settings.skin {
            return None;
        }
        if self
            .shape_cast(shape, high, rot, ahead, 1.0, filter)
            .is_some()
        {
            return None;
        }
        let over = high + ahead;
        let down = -up * (settings.step_height + settings.skin);
        let hit = self.shape_cast(shape, over, rot, down, 1.0, filter)?;
        if hit.normal.dot(up) < settings.min_ground_dot {
            return None;
        }
        let len = down.length();
        let back = (settings.skin / len).min_or(hit.t);
        Some(over + down * (hit.t - back))
    }

    /// [`move_character`](Self::move_character) for a kinematic body, then sets its
    /// velocity so the next step carries it there (and it pushes what it does not stop at).
    pub fn drive_character(
        &mut self,
        body: BodyHandle<D>,
        motion: D::Vector,
        up: D::Vector,
        settings: &CharacterSettings,
        filter: &QueryFilter<D>,
    ) -> Result<CharacterMove<D>, Diagnostic> {
        let m = self.move_character(body, motion, up, settings, filter)?;
        let b = self.body(body).expect("checked by move_character");
        if b.kind() != BodyKind::Kinematic {
            return Err(Diagnostic::error(
                crate::INVALID_BODY,
                "knorke.physics: drive_character needs a kinematic body",
            ));
        }
        let v = (m.position - b.position()) * (1.0 / self.settings().dt);
        self.set_velocity(body, v, D::Angular::ZERO)?;
        Ok(m)
    }
}

trait MinOr {
    fn min_or(self, o: Self) -> Self;
}

impl MinOr for f32 {
    #[inline]
    fn min_or(self, o: f32) -> f32 {
        if o < self { o } else { self }
    }
}
