//! Additive expression, independent of the source of the emotion.
use crate::{Limbs, Stance, Xform};
use knorke_math::{Quat, Vec3};

/// Per-frame controls. Face weights are normalized, rotations are in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Expression {
    /// Brief, open expression at the peak of an emotional response.
    pub awe: f32,
    /// Delayed upward head pitch in radians.
    pub chin: f32,
    /// Fraction of cervical extension for a backward head movement.
    pub neck_arc: f32,
    /// Backward weight transfer while standing, normalized.
    pub recline: f32,
    /// Lift the upper lip independently from the jaw.
    pub upper_lip: f32,
    /// Slow lateral head tilt in radians, independent of fine tremor.
    pub tilt: f32,
    /// Mouth aperture for breathing, vocalization or expression.
    pub jaw: f32,
    /// Lift of the cheeks and corners of the mouth.
    pub smile: f32,
    /// Inner brow lift and tension around the eyes.
    pub strain: f32,
    /// Raised outer brows and widened eyes.
    pub surprise: f32,
    /// Breath and shoulder lift in metres.
    pub lift: f32,
    /// Rib and shoulder expansion relative to a full breath.
    pub inhale: f32,
    /// Sustained arm and hand tension.
    pub brace: f32,
    /// Yield of the knees when standing.
    pub soften: f32,
    /// Sideways transfer of weight in metres.
    pub shift: f32,
    /// Fine movement of wrists and legs, independent of the trunk.
    pub shake: f32,
    /// Partial closure in addition to natural blinking.
    pub lids: f32,
    /// Additional horizontal eye turn, in radians.
    pub side_look: f32,
    /// Lip rounding and contact independent of jaw rotation.
    pub rounding: f32,
    /// Fraction of current jaw opening compensated by the lips.
    pub seal: f32,
    /// Tension between the eyebrows, independent of blinking.
    pub focus: f32,
    /// Downward glance in radians (negative to look up).
    pub glance: f32,
    /// Brief lift of the throat.
    pub swallow: f32,
    /// Nose wing movement with airflow.
    pub nostrils: f32,
    /// Curl per hand, left first.
    pub curl: [f32; 2],
    /// Local cheek warmth.
    pub flush: f32,
    /// Delayed skin gloss.
    pub sheen: f32,
    /// Change in pupil diameter.
    pub pupil: f32,
    /// Lingering effort in head, shoulders and timing.
    pub fatigue: f32,
    /// Forward bend.
    pub bend: f32,
    /// Alternating turn of the upper body.
    pub twist: f32,
    /// Small rapid movement.
    pub tremor: f32,
    /// Weight of the protective crouch.
    pub crouch: f32,
}

impl Expression {
    /// Protective pose for a standing figure, with the feet planted.
    pub fn shelter(self) -> Option<(Stance, f32)> {
        (self.crouch > 0.001).then_some((
            Stance {
                hips: Vec3::new(0., 0.59, -0.21),
                lean: [0.24, 0.64, 0.92],
                hands: [Vec3::new(0.16, 1.05, 0.28), Vec3::new(-0.15, 1.0, 0.31)],
                feet: [Vec3::new(0.16, 0.1, 0.04), Vec3::new(-0.16, 0.1, -0.04)],
                knees: [0.35; 2],
                ..Stance::default()
            },
            self.crouch.clamp(0., 1.),
        ))
    }

    /// Layer motion on the parent-relative pose, before reach and ragdoll.
    pub fn apply(self, limbs: &Limbs, pose: &mut [Xform]) {
        if self == Self::default() {
            return;
        }
        // Widen the shoulders and carry the rib cage forward with the breath.
        // Xform is rigid, so there is no scale inherited by the neck or face.
        if let Some(chest) = pose.get_mut(usize::from(limbs.chest)) {
            chest.translation.z += 0.012 * self.inhale;
        }
        for (arm, side) in limbs.arms.into_iter().zip([1., -1.]) {
            if let Some(shoulder) = pose.get_mut(usize::from(arm[0])) {
                shoulder.translation.x += side * 0.009 * self.inhale;
            }
        }
        let mut turn = |id: u16, x: f32, y: f32, z: f32, up: f32| {
            let Some(j) = pose.get_mut(usize::from(id)) else {
                return;
            };
            let rot = Quat::from_axis_angle(Vec3::new(1., 0., 0.), x)
                * Quat::from_axis_angle(Vec3::new(0., 1., 0.), y)
                * Quat::from_axis_angle(Vec3::new(0., 0., 1.), z);
            j.rotation = (rot * j.rotation).normalize();
            j.translation.y += up;
        };
        let t = self.tremor;
        turn(
            limbs.chest,
            self.bend - 0.093 * self.recline - 0.042 * self.inhale + 0.044 * self.fatigue,
            self.twist,
            t + 0.38 * self.twist,
            self.lift,
        );
        if self.neck_arc > 0. && limbs.neck != limbs.head && limbs.neck != limbs.chest {
            turn(
                limbs.neck,
                -0.29 * self.neck_arc,
                0.,
                0.021 * self.neck_arc,
                0.,
            );
        }
        turn(
            limbs.head,
            -0.42 * self.bend + t + 0.08 * self.glance + 0.093 * self.fatigue
                - 0.047 * self.swallow
                - 0.065 * self.awe
                - self.chin,
            -0.6 * self.twist,
            -t - 1.6 * self.shift + self.tilt,
            0.,
        );
        for (arm, side) in limbs.arms.into_iter().zip([1., -1.]) {
            // The two hands release at different rates. Carry that delay
            // up to the elbow, and let one arm take more of the load.
            let grip = self.curl[usize::from(side < 0.)];
            let flex = (0.25 + 0.12 * side) * grip;
            let settle = (0.14 - 0.07 * side) * self.soften;
            turn(
                arm[0],
                side * self.twist * 0.6 - 0.36 * flex - 0.2 * settle,
                0.,
                side * (t * 1.6 + 0.048 * self.brace + 0.076 * self.soften) + 2.2 * self.shift,
                self.lift * 0.45 - 0.013 * self.fatigue,
            );
            turn(
                arm[1],
                -0.18 * self.brace - flex - settle - 1.5 * side * self.shift,
                side * (t + self.shake),
                self.twist * 0.6 - side * (0.32 * flex + 0.13 * settle),
                0.,
            );
            turn(
                arm[2],
                0.09 * self.brace + 0.32 * flex - 0.15 * settle,
                side * self.shake * 1.7,
                side * 0.08 * self.brace,
                0.,
            );
        }
    }
}
