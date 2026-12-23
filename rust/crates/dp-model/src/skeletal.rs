//! Models that move with their bones.
//!
//! Each bone has a transform in relation to its parent, which an animation
//! changes. A vertex follows up to four bones, some more than others. Few such
//! combinations exist in a model, so each gets a transform of its own first, and
//! then each vertex needs only one.

use std::iter;

use dp_math::matrix::{BonePose, Vec4};
use dp_math::vector::{Transform, Vec3};

/// A transform by columns: what becomes of each axis, and the origin. The fourth
/// number of each has no meaning. It makes them fit the registers of the
/// processor.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug)]
pub struct Columns([Vec4; 4]);

/// `a * x + b * y + c * z`
#[inline(always)]
fn combine([a, b, c]: [&Vec4; 3], [x, y, z]: [f32; 3]) -> Vec4 {
    std::array::from_fn(|i| a[i] * x + b[i] * y + c[i] * z)
}

#[inline(always)]
fn add(a: Vec4, b: &Vec4) -> Vec4 {
    std::array::from_fn(|i| a[i] + b[i])
}

const NOTHING: Columns = Columns([[0.0; 4]; 4]);

impl Columns {
    fn from_rows([x, y, z]: &Transform) -> Self {
        Self(std::array::from_fn(|i| [x[i], y[i], z[i], 0.0]))
    }

    /// The transform that applies `inner` first and then this one.
    fn concat(&self, inner: &Transform) -> Self {
        let mut out = Self(std::array::from_fn(|i| self.turn(inner.map(|row| row[i]))));
        out.0[3] = add(out.0[3], &self.0[3]);
        out
    }

    fn scaled(&self, scale: f32) -> Self {
        Self(self.0.map(|column| column.map(|x| x * scale)))
    }

    fn plus(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| add(self.0[i], &other.0[i])))
    }

    /// Transforms a direction.
    #[inline(always)]
    fn turn(&self, v: Vec3) -> Vec4 {
        let [x, y, z, _] = &self.0;
        combine([x, y, z], v)
    }

    /// Transforms a position.
    #[inline(always)]
    fn displace(&self, v: Vec3) -> Vec4 {
        add(self.turn(v), &self.0[3])
    }
}

/// Which bones a vertex follows, and how much, in 255ths (`blendweights_t`). The
/// first one always counts, the others up to the first with no influence.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    /// The numbers of the bones.
    pub bones: [u8; 4],
    /// The influence of each.
    pub influences: [u8; 4],
}

/// A pose between others, each with its share, as a transform. Positions are
/// multiples of `scale`.
///
/// This adds up dual quaternions. Unlike a sum of matrices, the result always is
/// a rotation and a movement.
pub fn blend<'a>(
    first: (&BonePose, f32),
    others: impl IntoIterator<Item = (&'a BonePose, f32)>,
    scale: f32,
) -> Transform {
    /// A rotation, and the second half of the dual quaternion.
    fn weighted(pose: &BonePose, share: impl FnOnce(Vec4) -> f32) -> (Vec4, Vec4) {
        let [x, y, z, rotation @ ..] = pose.map(f32::from);
        let share = share(rotation);
        let r = rotation.map(|v| v * share);
        let dual = [
            x * r[3] + y * r[2] - z * r[1],
            -x * r[2] + y * r[3] + z * r[0],
            x * r[1] - y * r[0] + z * r[3],
            -x * r[0] - y * r[1] - z * r[2],
        ];
        (r, dual)
    }

    let (mut r, mut d) = weighted(first.0, |_| first.1);
    for (pose, share) in others {
        // Of the two quaternions for a rotation, take the closer one.
        let (rotation, dual) = weighted(pose, |q| {
            let same = r[0] * q[0] + r[1] * q[1] + r[2] * q[2] + r[3] * q[3];
            if same < 0.0 { -share } else { share }
        });
        r = add(r, &rotation);
        d = add(d, &dual);
    }

    let [x, y, z, w] = r;
    let [dx, dy, dz, dw] = d;
    let normalize = 1.0 / (x * x + y * y + z * z + w * w);
    let [sx, sy, sz, sw] = r.map(|v| v * normalize);
    [
        [
            sw * w + sx * x - sy * y - sz * z,
            2.0 * (sx * y - sw * z),
            2.0 * (sx * z + sw * y),
            scale * (dx * sw - dy * sz + dz * sy - dw * sx),
        ],
        [
            2.0 * (sx * y + sw * z),
            sw * w + sy * y - sx * x - sz * z,
            2.0 * (sy * z - sw * x),
            scale * (dx * sz + dy * sw - dz * sx - dw * sy),
        ],
        [
            2.0 * (sx * z - sw * y),
            2.0 * (sy * z + sw * x),
            sw * w + sz * z - sx * x - sy * y,
            scale * (dy * sx + dz * sw - dx * sy - dw * sz),
        ],
    ]
}

/// A bone without a transform of its own, as a pose.
pub const REST: BonePose = [0, 0, 0, 0, 0, 0, -32767];

/// How much memory [`transforms`] needs.
pub fn work_size(bones: usize, combinations: usize) -> usize {
    bones * 2 + combinations
}

/// Finds how each bone moves vertices away from where they are in the base pose,
/// and then the same for each combination of bones. The result has them in this
/// order.
///
/// `bones` has the parent of each bone, which must come before it, and the
/// transform in relation to that. `inverses` has the opposite of each bone's
/// transform in the base pose. The size of `work` is [`work_size`].
pub fn transforms<'a>(
    bones: impl IntoIterator<Item = (Option<usize>, Transform)>,
    inverses: &[Transform],
    combinations: &[Weights],
    work: &'a mut [Columns],
) -> &'a [Columns] {
    let (poses, moves) = work.split_at_mut(inverses.len());
    let (moves_of_bones, blended) = moves.split_at_mut(inverses.len());
    for (i, ((parent, local), inverse)) in bones.into_iter().zip(inverses).enumerate() {
        let pose = match parent {
            Some(parent) => poses[parent].concat(&local),
            None => Columns::from_rows(&local),
        };
        poses[i] = pose;
        moves_of_bones[i] = pose.concat(inverse);
    }
    for (out, weights) in blended.iter_mut().zip(combinations) {
        let part = |i: usize| {
            let share = f32::from(weights.influences[i]) * (1.0 / 255.0);
            // Files can name bones that don't exist. Those have no influence.
            let bone = moves_of_bones.get(usize::from(weights.bones[i]));
            bone.unwrap_or(&NOTHING).scaled(share)
        };
        *out = (1..4)
            .take_while(|&i| weights.influences[i] != 0)
            .fold(part(0), |sum, i| part(i).plus(&sum));
    }
    moves
}

/// Transforms positions, each by the one of the [`transforms`] that `which` names.
pub fn move_points(
    transforms: &[Columns],
    which: &[u16],
    points: &[Vec3],
) -> impl Iterator<Item = Vec3> {
    iter::zip(points, which).map(|(&point, &which)| {
        let [x, y, z, _] = transforms[usize::from(which)].displace(point);
        [x, y, z]
    })
}

/// The same for directions.
pub fn turn_vectors(
    transforms: &[Columns],
    which: &[u16],
    vectors: &[Vec3],
) -> impl Iterator<Item = Vec3> {
    iter::zip(vectors, which).map(|(&vector, &which)| {
        let [x, y, z, _] = transforms[usize::from(which)].turn(vector);
        [x, y, z]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quarter turn around the vertical axis.
    const TURNED: BonePose = [0, 0, 0, 0, 0, -23170, -23170];

    fn near(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    /// An arm with an elbow at 10 units, which bends.
    #[test]
    fn vertices_follow_their_bones() {
        let elbow: BonePose = [10, 0, 0, 0, 0, -23170, -23170];
        let bones = [
            (None, blend((&REST, 1.0), [], 1.0)),
            (Some(0), blend((&elbow, 1.0), [], 1.0)),
        ];
        let row = |i: usize, x| {
            std::array::from_fn(|j| {
                if i == j {
                    1.0
                } else if j == 3 {
                    x
                } else {
                    0.0
                }
            })
        };
        let inverses = [
            [row(0, 0.0), row(1, 0.0), row(2, 0.0)],
            [row(0, -10.0), row(1, 0.0), row(2, 0.0)],
        ];
        let both = Weights {
            bones: [0, 1, 0, 0],
            influences: [51, 204, 0, 255],
        };
        let mut work = [NOTHING; 5];
        let transforms = transforms(bones, &inverses, &[both], &mut work);
        let from = [[20.0, 0.0, 0.0]; 3];
        let to: Vec<Vec3> = move_points(transforms, &[0, 1, 2], &from).collect();
        assert!(near(to[0], [20.0, 0.0, 0.0]), "{to:?}");
        assert!(near(to[1], [10.0, 10.0, 0.0]), "{to:?}");
        assert!(near(to[2], [12.0, 8.0, 0.0]), "{to:?}");
        let to: Vec<Vec3> = turn_vectors(transforms, &[0, 1, 1], &from).collect();
        assert!(near(to[1], [0.0, 20.0, 0.0]), "{to:?}");
    }

    #[test]
    fn halfway_is_a_rotation_too() {
        let opposite = TURNED.map(|x| -x);
        for other in [TURNED, opposite] {
            let [x, y, _] = blend((&REST, 0.5), [(&other, 0.5)], 1.0);
            let half = 0.5_f32.sqrt();
            assert!(near([x[0], x[1], x[2]], [half, -half, 0.0]), "{x:?}");
            assert!(near([y[0], y[1], y[2]], [half, half, 0.0]), "{y:?}");
        }
    }
}
