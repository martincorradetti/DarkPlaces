//! Transforms with four rows and columns.

use std::f64::consts::PI;

use crate::angles::{Axes, from_directions};
use crate::vector::{Vec3, dot, normalize};

/// Four numbers: a row of a matrix, a plane or a rotation.
pub type Vec4 = [f32; 4];

/// A transform (`matrix4x4_t`), by rows. The first three columns are the
/// directions of the axes, the last one is the origin.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [Vec4; 4]);

const LAST_ROW: Vec4 = [0.0, 0.0, 0.0, 1.0];

/// A position, and a rotation as a quaternion, packed into 16 bits each. The
/// fourth part of the rotation is never positive.
pub type BonePose = [i16; 7];

/// Conversion to 16 bits as on x86, where numbers out of range become 0. The ones
/// that fit in 32 bits lose their upper bits.
pub fn pack(x: f32) -> i16 {
    match x as i32 {
        // Too large: no `f32` is this number.
        i32::MAX => 0,
        x => x as i16,
    }
}

impl Matrix {
    /// Changes nothing.
    pub const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        LAST_ROW,
    ]);

    /// A transform from three rows.
    pub fn from_rows([x, y, z]: [Vec4; 3]) -> Self {
        Self([x, y, z, LAST_ROW])
    }

    /// A transform from the directions of its axes and its origin.
    pub fn from_axes([x, y, z]: [Vec3; 3], origin: Vec3) -> Self {
        Self::from_rows(std::array::from_fn(|i| [x[i], y[i], z[i], origin[i]]))
    }

    /// The same with more precise numbers.
    fn from_wide(axes: [[f64; 3]; 3], origin: [f64; 3]) -> Self {
        Self::from_axes(
            axes.map(|axis| axis.map(|x| x as f32)),
            origin.map(|x| x as f32),
        )
    }

    /// The first three elements of a column: the direction of an axis or, for the
    /// last one, the origin.
    pub fn column(&self, column: usize) -> Vec3 {
        std::array::from_fn(|row| self.0[row][column])
    }

    /// The first three elements of a row.
    fn row(&self, row: usize) -> Vec3 {
        let [x, y, z, _] = self.0[row];
        [x, y, z]
    }

    /// Changes the origin.
    pub fn set_origin(&mut self, origin: [f64; 3]) {
        for (row, x) in self.0.iter_mut().zip(origin) {
            row[3] = x as f32;
        }
    }

    /// Moves the origin.
    pub fn move_origin(&mut self, offset: [f64; 3]) {
        for (row, x) in self.0.iter_mut().zip(offset) {
            row[3] = (f64::from(row[3]) + x) as f32;
        }
    }

    /// The columns as rows. OpenGL stores matrices like this.
    pub fn transposed(&self) -> Self {
        Self(std::array::from_fn(|i| self.0.map(|row| row[i])))
    }

    /// The transform that applies `inner` first and then this one.
    pub fn concat(&self, inner: &Self) -> Self {
        let [x, y, z, w] = inner.0;
        Self(self.0.map(|row| {
            std::array::from_fn(|i| row[0] * x[i] + row[1] * y[i] + row[2] * z[i] + row[3] * w[i])
        }))
    }

    /// The opposite of any transform. If there is none, that's reported, and the
    /// matrix has no particular meaning.
    pub fn inverse(&self) -> (Self, bool) {
        let m = &self.0;
        // The order of the terms is the one that rounds as the C code does.
        let determinant = |a: Vec3, b: Vec3, c: Vec3| {
            a[0] * (b[1] * c[2] - b[2] * c[1]) - b[0] * (a[1] * c[2] - a[2] * c[1])
                + c[0] * (a[1] * b[2] - a[2] * b[1])
        };
        // For the rows without one of the columns: the determinants of what is left
        // without each row, with alternating signs.
        let cofactors = |[a, b, c, d]: [Vec3; 4]| {
            [
                determinant(b, c, d),
                -determinant(a, c, d),
                determinant(a, b, d),
                -determinant(a, b, c),
            ]
        };
        let mut out = Self([
            cofactors(m.map(|[_, y, z, w]| [y, z, w])),
            cofactors(m.map(|[x, _, z, w]| [x, z, w])).map(|x| -x),
            cofactors(m.map(|[x, y, _, w]| [x, y, w])),
            cofactors(m.map(|[x, y, z, _]| [x, y, z])).map(|x| -x),
        ]);
        let [x, y, z, w] = out.0[0];
        let whole = m[0][0] * x + m[1][0] * y + m[2][0] * z + m[3][0] * w;
        if whole == 0.0 {
            return (out, false);
        }
        let scale = 1.0 / whole;
        out.0 = out.0.map(|row| row.map(|x| x * scale));
        (out, true)
    }

    /// The opposite of a transform that only moves, rotates and scales, by the
    /// same factor in all directions.
    pub fn simple_inverse(&self) -> Self {
        let x = self.row(0);
        let scale = 1.0 / f64::from(dot(x, x));
        let origin = self.column(3);
        Self::from_rows(std::array::from_fn(|i| {
            let [x, y, z] = self.column(i).map(|x| (f64::from(x) * scale) as f32);
            [x, y, z, -dot(origin, [x, y, z])]
        }))
    }

    /// Changes each element.
    fn combine(&self, other: &Self, f: impl Fn(f32, f32) -> f64) -> Self {
        Self(std::array::from_fn(|i| {
            std::array::from_fn(|j| f(self.0[i][j], other.0[i][j]) as f32)
        }))
    }

    /// Part of the way to another matrix.
    pub fn interpolate(&self, other: &Self, part: f64) -> Self {
        self.combine(other, |a, b| f64::from(a) + part * f64::from(b - a))
    }

    /// Adds another matrix that counts for more or less.
    pub fn add_weighted(&self, other: &Self, weight: f64) -> Self {
        self.combine(other, |a, b| f64::from(a) + f64::from(b) * weight)
    }

    /// The factor by which distances grow, if it is the same in all directions.
    pub fn scale(&self) -> f64 {
        let x = self.row(0);
        f64::from(dot(x, x)).sqrt()
    }

    /// Scales the axes and the origin by two factors.
    pub fn scaled(&self, axes: f64, origin: f64) -> Self {
        let [x, y, z, last] = self.0;
        let [x, y, z] = [x, y, z].map(|row| {
            let factors = [axes, axes, axes, origin];
            std::array::from_fn(|i| (f64::from(row[i]) * factors[i]) as f32)
        });
        Self([x, y, z, last])
    }

    /// Without its scale, if that is the same in all directions.
    pub fn normalized(&self) -> Self {
        self.scaled(1.0 / self.scale(), 1.0)
    }

    /// With axes of length 1. An axis without a length stays as it is.
    pub fn normalized_axes(&self) -> Self {
        let mut out = *self;
        for i in 0..3 {
            let axis = self.column(i);
            let mut scale = f64::from(dot(axis, axis)).sqrt();
            if scale != 0.0 {
                scale = 1.0 / scale;
            }
            for row in &mut out.0[..3] {
                row[i] = (f64::from(row[i]) * scale) as f32;
            }
        }
        out
    }

    /// Mirrors it at a plane, if `scale` is -2. Other factors move it to a
    /// different distance from the plane.
    pub fn reflected(&self, normal: [f64; 3], dist: f64, scale: f64) -> Self {
        let [x, y, z] = normal;
        let mut out = *self;
        for i in 0..4 {
            let [a, b, c, d] = self.0.map(|row| f64::from(row[i]));
            let distance = a * x + b * y + c * z + d * -dist;
            for (row, normal) in out.0.iter_mut().zip(normal) {
                row[i] = (f64::from(row[i]) + normal * scale * distance) as f32;
            }
        }
        out
    }

    /// Moves by an offset.
    pub fn translation(offset: [f64; 3]) -> Self {
        let mut out = Self::IDENTITY;
        out.set_origin(offset);
        out
    }

    /// Turns by an angle in degrees around an axis of any length.
    pub fn rotation(angle: f64, axis: [f64; 3]) -> Self {
        let [x, y, z] = axis;
        let mut scale = x * x + y * y + z * z;
        if scale != 0.0 {
            scale = 1.0 / scale.sqrt();
        }
        let [x, y, z] = axis.map(|x| x * scale);
        let angle = angle * (-PI / 180.0);
        let (c, s) = (angle.cos(), angle.sin());
        let [xy, yz, zx] = [x * y, y * z, z * x].map(|product| product * (1.0 - c));
        Self::from_wide(
            [
                [x * x + c * (1.0 - x * x), xy - z * s, zx + y * s],
                [xy + z * s, y * y + c * (1.0 - y * y), yz - x * s],
                [zx - y * s, yz + x * s, z * z + c * (1.0 - z * z)],
            ],
            [0.0; 3],
        )
    }

    /// Scales each axis.
    pub fn scaling([x, y, z]: [f64; 3]) -> Self {
        Self::from_wide([[x, 0.0, 0.0], [0.0, y, 0.0], [0.0, 0.0, z]], [0.0; 3])
    }

    /// How an entity with this position, direction and size is placed. The angles
    /// are pitch, yaw and roll in degrees.
    pub fn entity(origin: [f64; 3], [pitch, yaw, roll]: [f64; 3], scale: f64) -> Self {
        let sin_cos = |degrees: f64| {
            let angle = degrees * (PI * 2.0 / 360.0);
            (angle.sin(), angle.cos())
        };
        // Fewer steps for the usual cases, which also round differently.
        let axes = if roll != 0.0 {
            let [(sp, cp), (sy, cy), (sr, cr)] = [pitch, yaw, roll].map(sin_cos);
            [
                [cp * cy, cp * sy, -sp],
                [sr * sp * cy + cr * -sy, sr * sp * sy + cr * cy, sr * cp],
                [cr * sp * cy + -sr * -sy, cr * sp * sy + -sr * cy, cr * cp],
            ]
            .map(|axis| axis.map(|x| x * scale))
        } else if pitch != 0.0 {
            let [(sp, cp), (sy, cy)] = [pitch, yaw].map(sin_cos);
            [
                [cp * cy * scale, cp * sy * scale, -sp * scale],
                [-sy * scale, cy * scale, 0.0],
                [sp * cy * scale, sp * sy * scale, cp * scale],
            ]
        } else if yaw != 0.0 {
            let (sy, cy) = sin_cos(yaw);
            [
                [cy * scale, sy * scale, 0.0],
                [-sy * scale, cy * scale, 0.0],
                [0.0, 0.0, scale],
            ]
        } else {
            [[scale, 0.0, 0.0], [0.0, scale, 0.0], [0.0, 0.0, scale]]
        };
        Self::from_wide(axes, origin)
    }

    /// The same view, but looking up and down shears the picture instead of
    /// turning it, up to a pitch of `max` degrees. See [`Axes::sheared`].
    pub fn sheared(&self, max: f64) -> Self {
        let [forward, left, up] = [0, 1, 2].map(|i| normalize(self.column(i)));
        let angles = from_directions(forward.0, Some(up.0), false);
        let axes = Axes::sheared(angles, max);
        let scaled = |axis: Vec3, scale: f32| axis.map(|x| x * scale);
        let [x, y, z] = [
            scaled(axes.forward, forward.1),
            scaled(axes.left, left.1),
            scaled(axes.up, up.1),
        ];
        let mut out = *self;
        for i in 0..3 {
            out.0[i] = [x[i], y[i], z[i], self.0[i][3]];
        }
        out
    }

    /// A position, and a rotation as a quaternion with length 1.
    pub fn from_quaternion(origin: [f64; 3], [x, y, z, w]: [f64; 4]) -> Self {
        Self::from_wide(
            [
                [
                    1.0 - 2.0 * (y * y + z * z),
                    2.0 * (x * y + z * w),
                    2.0 * (x * z - y * w),
                ],
                [
                    2.0 * (x * y - z * w),
                    1.0 - 2.0 * (x * x + z * z),
                    2.0 * (y * z + x * w),
                ],
                [
                    2.0 * (x * z + y * w),
                    2.0 * (y * z - x * w),
                    1.0 - 2.0 * (x * x + y * y),
                ],
            ],
            origin,
        )
    }

    /// The same without the fourth part, which is negative, as in the models of
    /// Doom 3.
    pub fn from_short_quaternion(origin: [f64; 3], [x, y, z]: [f64; 3]) -> Self {
        let square = 1.0 - (x * x + y * y + z * z);
        let w = if square > 0.0 { -square.sqrt() } else { 0.0 };
        Self::from_quaternion(origin, [x, y, z, w])
    }

    /// The rotation as a quaternion. The matrix must not scale.
    fn quaternion(&self) -> Vec4 {
        let m = &self.0;
        let trace = m[0][0] + m[1][1] + m[2][2];
        if trace > 0.0 {
            let r = (1.0 + trace).sqrt();
            let inv = 0.5 / r;
            return [
                (m[2][1] - m[1][2]) * inv,
                (m[0][2] - m[2][0]) * inv,
                (m[1][0] - m[0][1]) * inv,
                0.5 * r,
            ];
        }
        // Start from the largest part, which is the most precise.
        if m[0][0] > m[1][1] && m[0][0] > m[2][2] {
            self.quaternion_from::<0, 1, 2>()
        } else if m[1][1] > m[2][2] {
            self.quaternion_from::<1, 2, 0>()
        } else {
            self.quaternion_from::<2, 0, 1>()
        }
    }

    /// The same if the part for axis `A` is the largest. `B` and `C` are the axes
    /// that follow it.
    fn quaternion_from<const A: usize, const B: usize, const C: usize>(&self) -> Vec4 {
        let m = &self.0;
        let (low, high) = (B.min(C), B.max(C));
        let r = (1.0 + m[A][A] - m[low][low] - m[high][high]).sqrt();
        let inv = 0.5 / r;
        let mut out = [0.0; 4];
        out[A] = 0.5 * r;
        out[B] = (m[B][A] + m[A][B]) * inv;
        out[C] = (m[C][A] + m[A][C]) * inv;
        out[3] = (m[C][B] - m[B][C]) * inv;
        out
    }

    /// Unpacks the pose of a bone. Positions are multiples of `scale`.
    pub fn from_bone_pose(pose: BonePose, scale: f32) -> Self {
        let [x, y, z, a, b, c, d] = pose.map(f32::from);
        let unit = if d > 0.0 {
            -1.0 / 32767.0
        } else {
            1.0 / 32767.0_f32
        };
        Self::from_quaternion(
            [x, y, z].map(|x| f64::from(x * scale)),
            [a, b, c, d].map(|x| f64::from(x * unit)),
        )
    }

    /// The opposite of [`from_bone_pose`](Self::from_bone_pose), with the inverse
    /// of `scale`.
    pub fn to_bone_pose(&self, inverse_scale: f32) -> BonePose {
        let [a, b, c, d] = self.quaternion();
        let mut scale = a * a + b * b + c * c + d * d;
        if scale != 0.0 {
            let unit = if d >= 0.0 { -32767.0 } else { 32767.0 };
            scale = (unit / f64::from(scale).sqrt()) as f32;
        }
        let [x, y, z] = self.column(3).map(|x| x * inverse_scale);
        let [a, b, c, d] = [a, b, c, d].map(|x| x * scale);
        [x, y, z, a, b, c, d].map(pack)
    }

    /// Transforms a direction: without moving it.
    pub fn direction(&self, v: Vec3) -> Vec3 {
        [0, 1, 2].map(|i| dot(v, self.row(i)))
    }

    /// Transforms a point.
    pub fn point(&self, v: Vec3) -> Vec3 {
        [0, 1, 2].map(|i| dot(v, self.row(i)) + self.0[i][3])
    }

    /// Transforms four numbers.
    pub fn apply(&self, v: Vec4) -> Vec4 {
        self.0
            .map(|row| v[0] * row[0] + v[1] * row[1] + v[2] * row[2] + v[3] * row[3])
    }

    /// Transforms the normal of a plane. Returns it with the plane's distance,
    /// scaled, and how far the origin of this transform is along the normal.
    fn plane(&self, normal: Vec3, dist: f32) -> (Vec3, f32, f32) {
        let x = self.row(0);
        let scale = dot(x, x).sqrt();
        let inverse = 1.0 / scale;
        let normal = self.direction(normal).map(|x| x * inverse);
        (normal, dist * scale, dot(normal, self.column(3)))
    }

    /// Transforms a plane whose points have a dot product with the normal that is
    /// its distance.
    pub fn positive_plane(&self, normal: Vec3, dist: f32) -> Vec4 {
        let ([x, y, z], dist, offset) = self.plane(normal, dist);
        [x, y, z, dist + offset]
    }

    /// The same for a plane where the distance is negative.
    pub fn standard_plane(&self, normal: Vec3, dist: f32) -> Vec4 {
        let ([x, y, z], dist, offset) = self.plane(normal, dist);
        [x, y, z, dist - offset]
    }

    /// With axes that only point in positive directions, to transform sizes.
    pub fn absolute_axes(&self) -> Self {
        let mut out = *self;
        for row in &mut out.0[..3] {
            for x in &mut row[..3] {
                *x = x.abs();
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Matrix, b: &Matrix) -> bool {
        let pairs = a.0.iter().flatten().zip(b.0.iter().flatten());
        pairs.into_iter().all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn inverses_undo() {
        let m = Matrix::entity([3.0, -20.0, 7.5], [20.0, 130.0, -45.0], 1.5);
        assert!(close(&m.concat(&m.simple_inverse()), &Matrix::IDENTITY));
        let m = m.concat(&Matrix::scaling([1.0, 2.0, 0.5]));
        let (inverse, exists) = m.inverse();
        assert!(exists && close(&inverse.concat(&m), &Matrix::IDENTITY));
        assert!(!Matrix::scaling([1.0, 0.0, 1.0]).inverse().1);
    }

    #[test]
    fn rotations_are_counterclockwise() {
        let m = Matrix::entity([0.0; 3], [0.0, 90.0, 0.0], 1.0);
        assert!(close(&m, &Matrix::rotation(90.0, [0.0, 0.0, 5.0])));
        let [x, y, _] = m.point([1.0, 0.0, 0.0]);
        assert!(x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn bone_poses_survive() {
        for angles in [
            [0.0; 3],
            [170.0, 0.0, 0.0],
            [0.0, 170.0, 0.0],
            [10.0, 0.0, 170.0],
        ] {
            let m = Matrix::entity([10.0, -20.0, 30.0], angles, 1.0);
            let pose = m.to_bone_pose(64.0);
            assert!(pose[6] <= 0);
            assert!(close(&Matrix::from_bone_pose(pose, 1.0 / 64.0), &m));
        }
    }

    #[test]
    fn a_reflection_twice_changes_nothing() {
        let m = Matrix::entity([3.0, 4.0, 5.0], [10.0, 20.0, 30.0], 1.0);
        let mirror = |m: &Matrix| m.reflected([0.0, 0.6, 0.8], 2.0, -2.0);
        assert!(!close(&mirror(&m), &m) && close(&mirror(&mirror(&m)), &m));
    }
}
