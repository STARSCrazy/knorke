//! Input as commands (ADR 0008: everything from outside enters at the sync point) and output
//! as events.

use crate::body::{BodyDesc, BodyHandle};
use crate::dim::Dim;
use crate::environment::Wind;
use crate::joint::{JointDesc, JointHandle};
use knorke_types::{Reader, SnapshotError, SnapshotValue, Writer};

/// A radial push: bodies within `radius` of `center` get an impulse away from it, `impulse`
/// at the centre falling off linearly to 0 at `radius`, applied at the body's closest point
/// (so boxes start to spin).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Explosion<D: Dim> {
    /// Centre.
    pub center: D::Vector,
    /// Reach.
    pub radius: f32,
    /// Impulse (mass × velocity) at the centre.
    pub impulse: f32,
    /// Static bodies between the centre and a body shield it (one ray per body).
    pub occlusion: bool,
}

impl<D: Dim> Explosion<D> {
    /// A blast without occlusion.
    pub fn new(center: D::Vector, radius: f32, impulse: f32) -> Self {
        Self {
            center,
            radius,
            impulse,
            occlusion: false,
        }
    }

    /// Walls shield bodies behind them.
    pub fn occluded(mut self) -> Self {
        self.occlusion = true;
        self
    }
}

/// An expanding radial pressure front with finite speed and reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressureWave<D: Dim> {
    /// Origin, maximum reach, peak impulse per projected area or width, and shielding.
    pub pulse: Explosion<D>,
    /// Propagation speed in world units per second.
    pub speed: f32,
}

/// A change to a world from outside the simulation (player, agent, script, network). All
/// of them are also methods on [`World`](crate::World); the command form is for replays,
/// agents and command buffers.
#[derive(Clone, Debug, PartialEq)]
pub enum Command<D: Dim> {
    /// Adds a body (drop or spawn). Its handle is the next free slot, deterministic.
    Insert(BodyDesc<D>),
    /// Removes a body; bodies resting on it wake up.
    Remove(BodyHandle<D>),
    /// Adds a linear impulse at a world point (`None` = centre of mass): a throw or a hit.
    Impulse {
        /// Target.
        body: BodyHandle<D>,
        /// Impulse.
        impulse: D::Vector,
        /// Where it acts.
        at: Option<D::Vector>,
    },
    /// Sets the velocity (throwing from a hand, driving a kinematic body).
    SetVelocity {
        /// Target.
        body: BodyHandle<D>,
        /// Linear velocity.
        linear: D::Vector,
        /// Angular velocity.
        angular: D::Angular,
    },
    /// Moves a body without simulating the way (respawn, editor).
    Teleport {
        /// Target.
        body: BodyHandle<D>,
        /// New position.
        position: D::Vector,
        /// New orientation.
        rotation: D::Rotation,
    },
    /// An explosion.
    Explode(Explosion<D>),
    /// A blast scaled by projected area (3D) or width (2D).
    ExplodePressure(Explosion<D>),
    /// Applies the part of a pressure wave swept during a tick.
    ApplyPressureWave {
        /// Wave description.
        wave: PressureWave<D>,
        /// Age at the start of the tick, in seconds since emission.
        previous_age: f32,
        /// Age at the end of the tick, in seconds since emission.
        age: f32,
    },
    /// Applies a wind field for a tick.
    ApplyWind {
        /// Airflow to sample.
        wind: Wind<D>,
        /// Exposure duration.
        seconds: f32,
    },
    /// Changes gravity.
    SetGravity(D::Vector),
    /// Adds a joint (grab, rope, rod, spring).
    InsertJoint(JointDesc<D>),
    /// Removes a joint (let go).
    RemoveJoint(JointHandle<D>),
    /// Moves the target of a grab joint (the hand moved).
    SetGrabTarget {
        /// The grab joint.
        joint: JointHandle<D>,
        /// New target.
        target: D::Vector,
    },
}

/// Something that happened during a step, in body-index order of the pair.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<D: Dim> {
    /// Two bodies started touching. `speed` is how fast they approached along the normal
    /// (for impact sounds and noise), `impulse` how hard the solver pushed.
    Began {
        /// First body (lower index).
        a: BodyHandle<D>,
        /// Second body.
        b: BodyHandle<D>,
        /// A contact point (average of the manifold).
        point: D::Vector,
        /// Normal from `a` to `b`.
        normal: D::Vector,
        /// Approach speed, ≥ 0.
        speed: f32,
        /// Summed normal impulse of the step.
        impulse: f32,
    },
    /// Two bodies stopped touching. Not sent when a body is removed.
    Ended {
        /// First body.
        a: BodyHandle<D>,
        /// Second body.
        b: BodyHandle<D>,
    },
    /// A dynamic or kinematic body started to overlap a sensor.
    Entered {
        /// The sensor.
        sensor: BodyHandle<D>,
        /// The body inside.
        visitor: BodyHandle<D>,
    },
    /// A body stopped overlapping a sensor. Not sent when either is removed.
    Left {
        /// The sensor.
        sensor: BodyHandle<D>,
        /// The body that left.
        visitor: BodyHandle<D>,
    },
}

knorke_types::by_fields! { [D: Dim] Explosion<D> { center, radius, impulse, occlusion } }
knorke_types::by_fields! { [D: Dim] PressureWave<D> { pulse, speed } }

impl<D: Dim> SnapshotValue for Command<D> {
    const MIN_ENCODED_LEN: usize = 1;
    fn put(&self, w: &mut Writer<'_>) {
        match self {
            Command::Insert(d) => {
                w.put(&0u8);
                w.put(d);
            }
            Command::Remove(h) => {
                w.put(&1u8);
                w.put(h);
            }
            Command::Impulse { body, impulse, at } => {
                w.put(&2u8);
                w.put(body);
                w.put(impulse);
                w.put(at);
            }
            Command::SetVelocity {
                body,
                linear,
                angular,
            } => {
                w.put(&3u8);
                w.put(body);
                w.put(linear);
                w.put(angular);
            }
            Command::Teleport {
                body,
                position,
                rotation,
            } => {
                w.put(&4u8);
                w.put(body);
                w.put(position);
                w.put(rotation);
            }
            Command::Explode(e) => {
                w.put(&5u8);
                w.put(e);
            }
            Command::SetGravity(g) => {
                w.put(&6u8);
                w.put(g);
            }
            Command::InsertJoint(d) => {
                w.put(&7u8);
                w.put(d);
            }
            Command::RemoveJoint(h) => {
                w.put(&8u8);
                w.put(h);
            }
            Command::SetGrabTarget { joint, target } => {
                w.put(&9u8);
                w.put(joint);
                w.put(target);
            }
            Command::ExplodePressure(e) => {
                w.put(&10u8);
                w.put(e);
            }
            Command::ApplyWind { wind, seconds } => {
                w.put(&11u8);
                w.put(wind);
                w.put(seconds);
            }
            Command::ApplyPressureWave {
                wave,
                previous_age,
                age,
            } => {
                w.put(&12u8);
                w.put(wave);
                w.put(previous_age);
                w.put(age);
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(match r.get::<u8>()? {
            0 => Command::Insert(r.get()?),
            1 => Command::Remove(r.get()?),
            2 => Command::Impulse {
                body: r.get()?,
                impulse: r.get()?,
                at: r.get()?,
            },
            3 => Command::SetVelocity {
                body: r.get()?,
                linear: r.get()?,
                angular: r.get()?,
            },
            4 => Command::Teleport {
                body: r.get()?,
                position: r.get()?,
                rotation: r.get()?,
            },
            5 => Command::Explode(r.get()?),
            6 => Command::SetGravity(r.get()?),
            7 => Command::InsertJoint(r.get()?),
            8 => Command::RemoveJoint(r.get()?),
            9 => Command::SetGrabTarget {
                joint: r.get()?,
                target: r.get()?,
            },
            10 => Command::ExplodePressure(r.get()?),
            11 => Command::ApplyWind {
                wind: r.get()?,
                seconds: r.get()?,
            },
            12 => Command::ApplyPressureWave {
                wave: r.get()?,
                previous_age: r.get()?,
                age: r.get()?,
            },
            _ => return Err(SnapshotError::Invalid("knorke.physics: command tag")),
        })
    }
}

impl<D: Dim> SnapshotValue for Event<D> {
    const MIN_ENCODED_LEN: usize = 17;
    fn put(&self, w: &mut Writer<'_>) {
        match self {
            Event::Began {
                a,
                b,
                point,
                normal,
                speed,
                impulse,
            } => {
                w.put(&0u8);
                w.put(a);
                w.put(b);
                w.put(point);
                w.put(normal);
                w.put(speed);
                w.put(impulse);
            }
            Event::Ended { a, b } => {
                w.put(&1u8);
                w.put(a);
                w.put(b);
            }
            Event::Entered { sensor, visitor } => {
                w.put(&2u8);
                w.put(sensor);
                w.put(visitor);
            }
            Event::Left { sensor, visitor } => {
                w.put(&3u8);
                w.put(sensor);
                w.put(visitor);
            }
        }
    }
    fn get(r: &mut Reader<'_>) -> Result<Self, SnapshotError> {
        Ok(match r.get::<u8>()? {
            0 => Event::Began {
                a: r.get()?,
                b: r.get()?,
                point: r.get()?,
                normal: r.get()?,
                speed: r.get()?,
                impulse: r.get()?,
            },
            1 => Event::Ended {
                a: r.get()?,
                b: r.get()?,
            },
            2 => Event::Entered {
                sensor: r.get()?,
                visitor: r.get()?,
            },
            3 => Event::Left {
                sensor: r.get()?,
                visitor: r.get()?,
            },
            _ => return Err(SnapshotError::Invalid("knorke.physics: event tag")),
        })
    }
}
