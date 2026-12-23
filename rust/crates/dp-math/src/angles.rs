//! Conversion between view angles and directions.
//!
//! Angles are pitch, yaw and roll in degrees. A positive pitch looks down.

use core::f64::consts::PI;

use crate::vector::{Vec3, dot};

const PITCH: usize = 0;
const YAW: usize = 1;
const ROLL: usize = 2;

const TO_RADIANS: f64 = PI * 2.0 / 360.0;

/// The directions of something that is turned by some angles.
pub struct Axes {
    /// Where it looks.
    pub forward: Vec3,
    /// To its left.
    pub left: Vec3,
    /// To its right.
    pub right: Vec3,
    /// Above it.
    pub up: Vec3,
}

/// What pitch does to the forward and the up direction, before yaw and roll.
struct Pitch {
    /// Along the ground and up, for the forward direction.
    forward: [f64; 2],
    /// The same for the up direction.
    up: [f64; 2],
}

impl Pitch {
    fn rotation(angle: f64) -> Self {
        let (sin, cos) = (angle.sin(), angle.cos());
        Self {
            forward: [cos, -sin],
            up: [sin, cos],
        }
    }

    /// Shears the picture instead, as the Build engine does. From `max` degrees
    /// on, where that would distort too much, it goes over to a rotation.
    fn shear(angle: f64, max: f64) -> Self {
        let max = max * TO_RADIANS;
        let (cos_max, tan_max) = (max.cos(), max.tan());
        let cos = angle.cos();
        if cos.abs() > cos_max {
            return Self {
                forward: [1.0, -angle.tan()],
                up: [0.0, 1.0],
            };
        }
        // The screen touches a capsule around the viewer: the cylinder in the
        // middle is the case above, and this is one of the half-spheres.
        let sin = angle.sin();
        let t = tan_max * sin.abs() + (1.0 - (tan_max * cos) * (tan_max * cos)).sqrt();
        let forward = [cos * t, -sin * t];
        let up = [
            sin * t - tan_max * if sin > 0.0 { 1.0 } else { -1.0 },
            cos * t,
        ];
        // The part of the view that a pixel covers must not jump.
        let covered = (forward[0] * up[1] - up[0] * forward[1])
            / (forward[0] * forward[0] + forward[1] * forward[1]);
        let scale = cos_max * cos_max / covered;
        Self {
            forward,
            up: up.map(|x| x * scale),
        }
    }
}

impl Axes {
    /// The directions for some angles.
    pub fn new(angles: Vec3) -> Self {
        let pitch = Pitch::rotation(f64::from(angles[PITCH]) * TO_RADIANS);
        Self::turn(angles, &pitch)
    }

    /// Like [`Axes::new`], but looks up and down by shearing the picture, up to a
    /// pitch of `max` degrees.
    pub fn sheared(angles: Vec3, max: f64) -> Self {
        let pitch = Pitch::shear(f64::from(angles[PITCH]) * TO_RADIANS, max);
        Self::turn(angles, &pitch)
    }

    /// Only the forward direction of [`Axes::new`], in less time.
    pub fn forward(angles: Vec3) -> Vec3 {
        Self::new([angles[PITCH], angles[YAW], 0.0]).forward
    }

    #[inline(always)]
    fn turn(angles: Vec3, pitch: &Pitch) -> Self {
        let yaw = f64::from(angles[YAW]) * TO_RADIANS;
        let (sy, cy) = (yaw.sin(), yaw.cos());
        let [along, above] = pitch.forward;
        let forward = narrow([along * cy, along * sy, above]);
        let [along, above] = pitch.up;
        if angles[ROLL] == 0.0 {
            return Self {
                forward,
                left: narrow([-sy, cy, 0.0]),
                right: narrow([sy, -cy, 0.0]),
                up: narrow([along * cy, along * sy, above]),
            };
        }
        let roll = f64::from(angles[ROLL]) * TO_RADIANS;
        let (sr, cr) = (roll.sin(), roll.cos());
        let left = narrow([
            sr * along * cy + cr * -sy,
            sr * along * sy + cr * cy,
            sr * above,
        ]);
        Self {
            forward,
            left,
            right: left.map(|x| -x),
            up: narrow([
                cr * along * cy + -sr * -sy,
                cr * along * sy + -sr * cy,
                cr * above,
            ]),
        }
    }
}

fn narrow(v: [f64; 3]) -> Vec3 {
    v.map(|x| x as f32)
}

/// The angles from 0 to 360 of something that looks forward, and whose up
/// direction is as close as possible to `up`. Without `up` there is no roll.
///
/// Pitch is positive when looking down, unless `flip_pitch` is set.
pub fn from_directions(forward: Vec3, up: Option<Vec3>, flip_pitch: bool) -> Vec3 {
    let wide = |x: f32| f64::from(x);
    // In radians.
    let mut angles = [0.0_f32; 3];
    if forward[0] == 0.0 && forward[1] == 0.0 {
        // Straight up or down: there is no yaw but that of the up direction.
        let sign = if forward[2] > 0.0 { -1.0 } else { 1.0 };
        angles[PITCH] = (sign * PI * 0.5) as f32;
        if let Some(up) = up {
            angles[YAW] = (wide(sign as f32 * up[1])).atan2(wide(sign as f32 * up[0])) as f32;
        }
    } else {
        let ground = wide(forward[0] * forward[0] + forward[1] * forward[1]).sqrt();
        angles[YAW] = wide(forward[1]).atan2(wide(forward[0])) as f32;
        angles[PITCH] = -wide(forward[2]).atan2(ground) as f32;
        if let Some(up) = up {
            let sin_cos = |angle: f32| (wide(angle).sin() as f32, wide(angle).cos() as f32);
            let (sp, cp) = sin_cos(angles[PITCH]);
            let (sy, cy) = sin_cos(angles[YAW]);
            // What the directions would be without roll.
            let level_left = [-sy, cy, 0.0];
            let level_up = [sp * cy, sp * sy, cp];
            angles[ROLL] = -wide(dot(up, level_left)).atan2(wide(dot(up, level_up))) as f32;
        }
    }

    let mut angles = angles.map(|angle| (wide(angle) * (180.0 / PI)) as f32);
    if flip_pitch {
        angles[PITCH] = -angles[PITCH];
    }
    angles.map(|angle| if angle < 0.0 { angle + 360.0 } else { angle })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn directions_of_simple_angles() {
        let axes = Axes::new([0.0, 90.0, 0.0]);
        assert!(close(axes.forward, [0.0, 1.0, 0.0]));
        assert!(close(axes.right, [1.0, 0.0, 0.0]));
        assert!(close(axes.up, [0.0, 0.0, 1.0]));
        assert!(close(Axes::forward([90.0, 0.0, 0.0]), [0.0, 0.0, -1.0]));
    }

    #[test]
    fn angles_survive_the_round_trip() {
        for angles in [[10.0, 200.0, 30.0], [300.0, 1.0, 359.0], [0.0; 3]] {
            let axes = Axes::new(angles);
            let back = from_directions(axes.forward, Some(axes.up), false);
            assert!(close(back, angles), "{back:?}");
        }
    }
}
