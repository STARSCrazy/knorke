//! Joints (ADR 0034): a grab joint that pulls a point of a body towards a target (holding,
//! carrying, dragging), and a distance joint between two bodies or a body and the world
//! (rod, rope, spring). Soft constraints after Box2D v3 (`mouse_joint.c`,
//! `distance_joint.c`, Erin Catto, MIT), rewritten generic over the space.

use crate::body::BodyHandle;
use crate::dim::{Dim, Vector};
use crate::solver::{Soft, SolverBody};
use knorke_types::{Handle, Reader, SnapshotError, SnapshotValue, Writer};

/// Identity of a joint in a [`World`](crate::World).
pub type JointHandle<D> = Handle<Joint<D>>;

/// A soft spring: stiffness in Hz, damping ratio (1 = critical).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    /// Stiffness as frequency; 0 = no spring force.
    pub hertz: f32,
    /// Damping ratio.
    pub damping_ratio: f32,
}

/// What to connect.
#[derive(Clone, Debug, PartialEq)]
pub enum JointDesc<D: Dim> {
    /// Pulls the point `anchor` (world, on `body` now) towards `target` with at most
    /// `max_force`; the pull is a spring. Damps the body's spin while held.
    Grab {
        /// The held body (dynamic).
        body: BodyHandle<D>,
        /// Where it is held, in world coordinates at creation.
        anchor: D::Vector,
        /// Where it is pulled.
        target: D::Vector,
        /// Strongest pull (force), e.g. a few times the body's weight.
        max_force: f32,
        /// Stiffness of the pull.
        spring: Spring,
        /// Spin damping per second while held.
        angular_damping: f32,
    },
    /// Keeps `anchor_a` on `a` and `anchor_b` on `b` (or a fixed world point when `b` is
    /// `None`) at `length`. Without a spring a rigid rod; with a spring of 0 Hz a rope that
    /// only limits to `min_length..=max_length`; with a stiffer spring a spring plus limits.
    Distance {
        /// First body.
        a: BodyHandle<D>,
        /// Second body, or the world.
        b: Option<BodyHandle<D>>,
        /// Point on `a`, world coordinates at creation.
        anchor_a: D::Vector,
        /// Point on `b` (or in the world), world coordinates at creation.
        anchor_b: D::Vector,
        /// Rest length.
        length: f32,
        /// Shortest allowed length (with a spring).
        min_length: f32,
        /// Longest allowed length (with a spring).
        max_length: f32,
        /// `None` = rigid.
        spring: Option<Spring>,
    },
}

impl<D: Dim> JointDesc<D> {
    /// A grab of `body` at `anchor` towards `target`: 5 Hz, critically damped.
    pub fn grab(body: BodyHandle<D>, anchor: D::Vector, target: D::Vector, max_force: f32) -> Self {
        JointDesc::Grab {
            body,
            anchor,
            target,
            max_force,
            spring: Spring {
                hertz: 5.0,
                damping_ratio: 1.0,
            },
            angular_damping: 2.0,
        }
    }

    /// A rope of `length` between two points.
    pub fn rope(
        a: BodyHandle<D>,
        b: Option<BodyHandle<D>>,
        anchor_a: D::Vector,
        anchor_b: D::Vector,
        length: f32,
    ) -> Self {
        JointDesc::Distance {
            a,
            b,
            anchor_a,
            anchor_b,
            length,
            min_length: 0.0,
            max_length: length,
            spring: Some(Spring {
                hertz: 0.0,
                damping_ratio: 0.0,
            }),
        }
    }

    /// A rigid rod keeping the current distance between the two points.
    pub fn rod(
        a: BodyHandle<D>,
        b: Option<BodyHandle<D>>,
        anchor_a: D::Vector,
        anchor_b: D::Vector,
    ) -> Self {
        JointDesc::Distance {
            a,
            b,
            anchor_a,
            anchor_b,
            length: (anchor_b - anchor_a).length(),
            min_length: 0.0,
            max_length: f32::MAX,
            spring: None,
        }
    }
}

pub(crate) const GRAB: u8 = 0;
const DISTANCE: u8 = 1;

/// A joint in a world.
#[derive(Clone, Debug, PartialEq)]
pub struct Joint<D: Dim> {
    pub(crate) kind: u8,
    pub(crate) a: BodyHandle<D>,
    pub(crate) b: Option<BodyHandle<D>>,
    /// Anchor on `a` in its body frame.
    pub(crate) local_a: D::Vector,
    /// Anchor on `b` in its body frame, or the world point.
    pub(crate) local_b: D::Vector,
    pub(crate) target: D::Vector,
    pub(crate) max_force: f32,
    pub(crate) has_spring: bool,
    pub(crate) hertz: f32,
    pub(crate) damping_ratio: f32,
    pub(crate) angular_damping: f32,
    pub(crate) length: f32,
    pub(crate) min_length: f32,
    pub(crate) max_length: f32,
    // Accumulated impulses (state: warm starting).
    pub(crate) linear_impulse: D::Vector,
    pub(crate) impulse: f32,
    pub(crate) spring_impulse: f32,
    pub(crate) lower_impulse: f32,
    pub(crate) upper_impulse: f32,
    // Per step (derived).
    pub(crate) sa: u32,
    pub(crate) sb: u32,
    pub(crate) ra: D::Vector,
    pub(crate) rb: D::Vector,
    pub(crate) delta_center: D::Vector,
}

impl<D: Dim> Joint<D> {
    /// First (or held) body.
    pub fn body_a(&self) -> BodyHandle<D> {
        self.a
    }
    /// Second body, `None` for the world (and for grabs).
    pub fn body_b(&self) -> Option<BodyHandle<D>> {
        self.b
    }
    /// Target of a grab.
    pub fn target(&self) -> D::Vector {
        self.target
    }

    /// From a description; `pa`/`qa` and `pb`/`qb` are the bodies' poses now.
    pub(crate) fn from_desc(
        desc: &JointDesc<D>,
        (pa, qa): (D::Vector, D::Rotation),
        b_pose: Option<(D::Vector, D::Rotation)>,
    ) -> Result<Self, &'static str> {
        let fin = |v: f32| v.is_finite();
        let a = match *desc {
            JointDesc::Grab { body, .. } => body,
            JointDesc::Distance { a, .. } => a,
        };
        let mut j = Joint {
            kind: GRAB,
            a,
            b: None,
            local_a: D::Vector::ZERO,
            local_b: D::Vector::ZERO,
            target: D::Vector::ZERO,
            max_force: 0.0,
            has_spring: false,
            hertz: 0.0,
            damping_ratio: 0.0,
            angular_damping: 0.0,
            length: 0.0,
            min_length: 0.0,
            max_length: 0.0,
            linear_impulse: D::Vector::ZERO,
            impulse: 0.0,
            spring_impulse: 0.0,
            lower_impulse: 0.0,
            upper_impulse: 0.0,
            sa: 0,
            sb: 0,
            ra: D::Vector::ZERO,
            rb: D::Vector::ZERO,
            delta_center: D::Vector::ZERO,
        };
        match *desc {
            JointDesc::Grab {
                anchor,
                target,
                max_force,
                spring,
                angular_damping,
                ..
            } => {
                if !(anchor.is_finite()
                    && target.is_finite()
                    && fin(max_force)
                    && max_force >= 0.0
                    && fin(spring.hertz)
                    && spring.hertz > 0.0
                    && fin(spring.damping_ratio)
                    && spring.damping_ratio >= 0.0
                    && fin(angular_damping)
                    && angular_damping >= 0.0)
                {
                    return Err("knorke.physics: grab joint values out of range");
                }
                j.kind = GRAB;
                j.local_a = D::inv_rotate(qa, anchor - pa);
                j.target = target;
                j.max_force = max_force;
                j.has_spring = true;
                j.hertz = spring.hertz;
                j.damping_ratio = spring.damping_ratio;
                j.angular_damping = angular_damping;
            }
            JointDesc::Distance {
                b,
                anchor_a,
                anchor_b,
                length,
                min_length,
                max_length,
                spring,
                ..
            } => {
                if !(anchor_a.is_finite()
                    && anchor_b.is_finite()
                    && fin(length)
                    && length > 0.0
                    && fin(min_length)
                    && min_length >= 0.0
                    && max_length >= min_length
                    && !max_length.is_nan())
                {
                    return Err("knorke.physics: distance joint values out of range");
                }
                if let Some(s) = spring
                    && (!(fin(s.hertz) && s.hertz >= 0.0 && fin(s.damping_ratio))
                        || s.damping_ratio < 0.0)
                {
                    return Err("knorke.physics: spring values out of range");
                }
                j.kind = DISTANCE;
                j.b = b;
                j.local_a = D::inv_rotate(qa, anchor_a - pa);
                j.local_b = match b_pose {
                    Some((pb, qb)) => D::inv_rotate(qb, anchor_b - pb),
                    None => anchor_b,
                };
                j.length = length;
                j.min_length = min_length;
                j.max_length = max_length;
                j.has_spring = spring.is_some();
                if let Some(s) = spring {
                    j.hertz = s.hertz;
                    j.damping_ratio = s.damping_ratio;
                }
            }
        }
        Ok(j)
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        let ok = self.kind <= DISTANCE
            && self.local_a.is_finite()
            && self.local_b.is_finite()
            && self.target.is_finite()
            && self.linear_impulse.is_finite()
            && [
                self.max_force,
                self.hertz,
                self.damping_ratio,
                self.angular_damping,
                self.length,
                self.min_length,
                self.impulse,
                self.spring_impulse,
                self.lower_impulse,
                self.upper_impulse,
            ]
            .iter()
            .all(|v| v.is_finite())
            && !self.max_length.is_nan();
        if ok {
            Ok(())
        } else {
            Err("knorke.physics: joint state not finite")
        }
    }

    /// Anchors and centre offset at step start.
    pub(crate) fn prepare(
        &mut self,
        (pa, qa): (D::Vector, D::Rotation),
        b_pose: Option<(D::Vector, D::Rotation)>,
    ) {
        self.ra = D::rotate(qa, self.local_a);
        match (self.kind, b_pose) {
            (GRAB, _) => {
                self.rb = D::Vector::ZERO;
                self.delta_center = pa - self.target;
            }
            (_, Some((pb, qb))) => {
                self.rb = D::rotate(qb, self.local_b);
                self.delta_center = pb - pa;
            }
            (_, None) => {
                self.rb = D::Vector::ZERO;
                self.delta_center = self.local_b - pa;
            }
        }
    }

    pub(crate) fn warm_start(&self, a: &mut SolverBody<D>, b: &mut SolverBody<D>) {
        if self.kind == GRAB {
            a.v += self.linear_impulse * a.inv_mass;
            a.w += D::apply_inertia(a.inv_i, D::cross(self.ra, self.linear_impulse));
            return;
        }
        let Some(u) = self.axis(a, b).map(|x| x.1) else {
            return;
        };
        let total = self.impulse + self.spring_impulse + self.lower_impulse - self.upper_impulse;
        apply(a, b, self.ra, self.rb, u * total);
    }

    /// Current length and unit axis from A to B, with the motion inside the step.
    fn axis(&self, a: &SolverBody<D>, b: &SolverBody<D>) -> Option<(f32, D::Vector)> {
        let ra = D::rotate(a.dq, self.ra);
        let rb = D::rotate(b.dq, self.rb);
        let d = (b.dp - a.dp) + self.delta_center + (rb - ra);
        let len = d.length();
        if len > 1e-6 {
            Some((len, d * (1.0 / len)))
        } else {
            None
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn solve(
        &mut self,
        a: &mut SolverBody<D>,
        b: &mut SolverBody<D>,
        h: f32,
        inv_h: f32,
        use_bias: bool,
        joint_soft: Soft,
    ) {
        if self.kind == GRAB {
            self.solve_grab(a, h);
        } else {
            self.solve_distance(a, b, h, inv_h, use_bias, joint_soft);
        }
    }

    /// Always soft, also in the relax pass (as Box2D's mouse joint): a rigid relax would
    /// pin the held point.
    fn solve_grab(&mut self, a: &mut SolverBody<D>, h: f32) {
        a.w = a.w * (1.0 / (1.0 + h * self.angular_damping));
        let r = D::rotate(a.dq, self.ra);
        let cdot = a.v + D::cross_wr(a.w, r);
        let soft = Soft::new(self.hertz, self.damping_ratio, h);
        let sep = a.dp + r + self.delta_center;
        let (bias, mass_scale, impulse_scale) =
            (sep * soft.bias_rate, soft.mass_scale, soft.impulse_scale);
        let k = D::solve_point(a.inv_mass, a.inv_i, r, cdot + bias);
        let old = self.linear_impulse;
        let mut new = old - k * mass_scale - old * impulse_scale;
        let max = self.max_force * h;
        let l = new.length();
        if l > max {
            new = new * (max / l);
        }
        self.linear_impulse = new;
        let d = new - old;
        a.v += d * a.inv_mass;
        a.w += D::apply_inertia(a.inv_i, D::cross(r, d));
    }

    #[allow(clippy::too_many_arguments)]
    fn solve_distance(
        &mut self,
        a: &mut SolverBody<D>,
        b: &mut SolverBody<D>,
        h: f32,
        inv_h: f32,
        use_bias: bool,
        joint_soft: Soft,
    ) {
        let Some((len, u)) = self.axis(a, b) else {
            return;
        };
        let ra = D::rotate(a.dq, self.ra);
        let rb = D::rotate(b.dq, self.rb);
        let rna = D::cross(ra, u);
        let rnb = D::cross(rb, u);
        let k = a.inv_mass
            + b.inv_mass
            + rna.dot(D::apply_inertia(a.inv_i, rna))
            + rnb.dot(D::apply_inertia(b.inv_i, rnb));
        if k <= 0.0 {
            return;
        }
        let mass = 1.0 / k;
        let vr = |a: &SolverBody<D>, b: &SolverBody<D>| {
            ((b.v + D::cross_wr(b.w, rb)) - (a.v + D::cross_wr(a.w, ra))).dot(u)
        };
        // Bias, mass scale, impulse scale for a position error `c` (≥ 0 allowed gap).
        let limit_terms = |c: f32| {
            if c > 0.0 {
                (c * inv_h, 1.0, 0.0)
            } else if use_bias {
                (
                    joint_soft.bias_rate * c,
                    joint_soft.mass_scale,
                    joint_soft.impulse_scale,
                )
            } else {
                (0.0, 1.0, 0.0)
            }
        };
        if self.has_spring {
            if self.hertz > 0.0 {
                let soft = Soft::new(self.hertz, self.damping_ratio, h);
                let c = len - self.length;
                let impulse = -soft.mass_scale * mass * (vr(a, b) + soft.bias_rate * c)
                    - soft.impulse_scale * self.spring_impulse;
                self.spring_impulse += impulse;
                apply(a, b, ra, rb, u * impulse);
            }
            if self.min_length < self.max_length {
                let (bias, ms, is) = limit_terms(len - self.min_length);
                let impulse = -ms * mass * (vr(a, b) + bias) - is * self.lower_impulse;
                let new = knorke_math::det::max(self.lower_impulse + impulse, 0.0);
                let d = new - self.lower_impulse;
                self.lower_impulse = new;
                apply(a, b, ra, rb, u * d);

                let (bias, ms, is) = limit_terms(self.max_length - len);
                let impulse = -ms * mass * (-vr(a, b) + bias) - is * self.upper_impulse;
                let new = knorke_math::det::max(self.upper_impulse + impulse, 0.0);
                let d = new - self.upper_impulse;
                self.upper_impulse = new;
                apply(a, b, ra, rb, -(u * d));
            }
        } else {
            let c = len - self.length;
            let (bias, ms, is) = if use_bias {
                (
                    joint_soft.bias_rate * c,
                    joint_soft.mass_scale,
                    joint_soft.impulse_scale,
                )
            } else {
                (0.0, 1.0, 0.0)
            };
            let impulse = -ms * mass * (vr(a, b) + bias) - is * self.impulse;
            self.impulse += impulse;
            apply(a, b, ra, rb, u * impulse);
        }
    }
}

#[inline]
fn apply<D: Dim>(
    a: &mut SolverBody<D>,
    b: &mut SolverBody<D>,
    ra: D::Vector,
    rb: D::Vector,
    p: D::Vector,
) {
    a.v -= p * a.inv_mass;
    a.w -= D::apply_inertia(a.inv_i, D::cross(ra, p));
    b.v += p * b.inv_mass;
    b.w += D::apply_inertia(b.inv_i, D::cross(rb, p));
}

impl<D: Dim> SnapshotValue for Joint<D> {
    const MIN_ENCODED_LEN: usize = 1;
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.kind);
        w.put(&self.a);
        w.put(&self.b);
        w.put(&self.local_a);
        w.put(&self.local_b);
        w.put(&self.target);
        w.put(&self.max_force);
        w.put(&self.has_spring);
        w.put(&self.hertz);
        w.put(&self.damping_ratio);
        w.put(&self.angular_damping);
        w.put(&self.length);
        w.put(&self.min_length);
        w.put(&self.max_length);
        w.put(&self.linear_impulse);
        w.put(&self.impulse);
        w.put(&self.spring_impulse);
        w.put(&self.lower_impulse);
        w.put(&self.upper_impulse);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(Joint {
            kind: r.get()?,
            a: r.get()?,
            b: r.get()?,
            local_a: r.get()?,
            local_b: r.get()?,
            target: r.get()?,
            max_force: r.get()?,
            has_spring: r.get()?,
            hertz: r.get()?,
            damping_ratio: r.get()?,
            angular_damping: r.get()?,
            length: r.get()?,
            min_length: r.get()?,
            max_length: r.get()?,
            linear_impulse: r.get()?,
            impulse: r.get()?,
            spring_impulse: r.get()?,
            lower_impulse: r.get()?,
            upper_impulse: r.get()?,
            sa: 0,
            sb: 0,
            ra: D::Vector::ZERO,
            rb: D::Vector::ZERO,
            delta_center: D::Vector::ZERO,
        })
    }
}

impl SnapshotValue for Spring {
    const MIN_ENCODED_LEN: usize = 8;
    fn put(&self, w: &mut Writer<'_>) {
        w.put(&self.hertz);
        w.put(&self.damping_ratio);
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(Spring {
            hertz: r.get()?,
            damping_ratio: r.get()?,
        })
    }
}

impl<D: Dim> SnapshotValue for JointDesc<D> {
    const MIN_ENCODED_LEN: usize = 1;
    fn put(&self, w: &mut Writer<'_>) {
        match self {
            JointDesc::Grab {
                body,
                anchor,
                target,
                max_force,
                spring,
                angular_damping,
            } => {
                w.put(&GRAB);
                w.put(body);
                w.put(anchor);
                w.put(target);
                w.put(max_force);
                w.put(spring);
                w.put(angular_damping);
            }
            JointDesc::Distance {
                a,
                b,
                anchor_a,
                anchor_b,
                length,
                min_length,
                max_length,
                spring,
            } => {
                w.put(&DISTANCE);
                w.put(a);
                w.put(b);
                w.put(anchor_a);
                w.put(anchor_b);
                w.put(length);
                w.put(min_length);
                w.put(max_length);
                w.put(spring);
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(match r.get::<u8>()? {
            GRAB => JointDesc::Grab {
                body: r.get()?,
                anchor: r.get()?,
                target: r.get()?,
                max_force: r.get()?,
                spring: r.get()?,
                angular_damping: r.get()?,
            },
            DISTANCE => JointDesc::Distance {
                a: r.get()?,
                b: r.get()?,
                anchor_a: r.get()?,
                anchor_b: r.get()?,
                length: r.get()?,
                min_length: r.get()?,
                max_length: r.get()?,
                spring: r.get()?,
            },
            _ => return Err(SnapshotError::Invalid("knorke.physics: joint tag")),
        })
    }
}
