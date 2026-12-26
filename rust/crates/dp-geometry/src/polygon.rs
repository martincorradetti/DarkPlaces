//! Convex polygon construction and splitting.
//!
//! Derived from `polygon.c` by Ashley Rose Hale (LadyHavoc), who placed it in
//! the public domain. The original has a `float` and a `double` copy of every
//! function; here [`Scalar`] covers both.

use core::ops::{Add, Div, Mul, Neg, Sub};

/// `f32` or `f64`.
pub trait Scalar:
    Copy
    + PartialOrd
    + Add<Output = Self>
    + Sub<Output = Self>
    + Mul<Output = Self>
    + Div<Output = Self>
    + Neg<Output = Self>
{
    /// 0
    const ZERO: Self;
    /// 1
    const ONE: Self;
    /// Absolute value.
    fn abs(self) -> Self;
    /// `1 / sqrt(self)`, computed in double precision for both types.
    fn recip_sqrt(self) -> Self;
}

impl Scalar for f32 {
    const ZERO: Self = 0.0;
    const ONE: Self = 1.0;
    fn abs(self) -> Self {
        self.abs()
    }
    fn recip_sqrt(self) -> Self {
        (1.0 / f64::from(self).sqrt()) as f32
    }
}

impl Scalar for f64 {
    const ZERO: Self = 0.0;
    const ONE: Self = 1.0;
    fn abs(self) -> Self {
        self.abs()
    }
    fn recip_sqrt(self) -> Self {
        1.0 / self.sqrt()
    }
}

/// A point or direction.
pub type Vec3<T> = [T; 3];

/// The points where `dot(point, normal) == dist`. The front is the side that
/// `normal` points to.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plane<T> {
    /// Unit length normal.
    pub normal: Vec3<T>,
    /// Distance from the origin along the normal.
    pub dist: T,
}

impl<T: Scalar> Plane<T> {
    pub(crate) fn distance(&self, point: &Vec3<T>) -> T {
        dot(point, &self.normal) - self.dist
    }

    /// The same plane, seen from behind.
    #[must_use]
    pub fn flipped(&self) -> Self {
        Self {
            normal: self.normal.map(|x| -x),
            dist: -self.dist,
        }
    }

    /// A square on the plane, with corners `size` away from its centre along
    /// both of its axes. Clipping it by other planes gives the face of a brush.
    pub fn quad(&self, size: T) -> [Vec3<T>; 4] {
        let Self { normal, dist } = *self;
        let [x, y, z] = normal.map(T::abs);

        // Start from the axis that isn't close to the normal and remove the
        // part of it along the normal.
        let mut up = if z > x && z > y {
            [T::ONE, T::ZERO, T::ZERO]
        } else {
            [T::ZERO, T::ZERO, T::ONE]
        };
        let along = -dot(&up, &normal);
        up = core::array::from_fn(|i| up[i] + along * normal[i]);
        let scale = dot(&up, &up).recip_sqrt();
        up = up.map(|v| v * scale);
        let right = cross(&up, &normal);

        let centre = normal.map(|n| dist * n);
        [
            core::array::from_fn(|i| centre[i] - size * right[i] + size * up[i]),
            core::array::from_fn(|i| centre[i] + size * right[i] + size * up[i]),
            core::array::from_fn(|i| centre[i] + size * right[i] - size * up[i]),
            core::array::from_fn(|i| centre[i] - size * right[i] - size * up[i]),
        ]
    }
}

pub(crate) fn dot<T: Scalar>(a: &Vec3<T>, b: &Vec3<T>) -> T {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross<T: Scalar>(a: &Vec3<T>, b: &Vec3<T>) -> Vec3<T> {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// What [`split`] found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SplitCounts {
    /// Points in the part in front of the plane.
    pub front: usize,
    /// Points in the part behind the plane.
    pub back: usize,
    /// Points on the plane, which belong to both parts.
    pub on: usize,
}

/// Splits a convex polygon by a plane.
///
/// Passes the points of the front part to `front` and those of the back part
/// to `back`, both in winding order. Points within `epsilon` of the plane go to
/// both. A part with fewer than three points is not a polygon.
#[inline]
pub fn split<T: Scalar>(
    points: &[Vec3<T>],
    plane: &Plane<T>,
    epsilon: T,
    mut front: impl FnMut(usize, Vec3<T>),
    mut back: impl FnMut(usize, Vec3<T>),
) -> SplitCounts {
    let mut counts = SplitCounts::default();
    let Some(&first) = points.first() else {
        return counts;
    };

    let first_distance = plane.distance(&first);
    let (mut point, mut distance) = (first, first_distance);
    for i in 0..points.len() {
        let (next, next_distance) = match points.get(i + 1) {
            Some(next) => (*next, plane.distance(next)),
            None => (first, first_distance),
        };

        if distance >= -epsilon {
            if distance <= epsilon {
                counts.on += 1;
            }
            front(counts.front, point);
            counts.front += 1;
        }
        if distance <= epsilon {
            back(counts.back, point);
            counts.back += 1;
        }
        if (distance > epsilon && next_distance < -epsilon)
            || (distance < -epsilon && next_distance > epsilon)
        {
            // The edge to the next point crosses the plane.
            let fraction = distance / (distance - next_distance);
            let crossing = core::array::from_fn(|i| point[i] + fraction * (next[i] - point[i]));
            front(counts.front, crossing);
            back(counts.back, crossing);
            counts.front += 1;
            counts.back += 1;
            counts.on += 1;
        }

        (point, distance) = (next, next_distance);
    }
    counts
}

/// Like [`split`], but keeps only the part in front of the plane. Returns how
/// many points it has.
#[inline]
pub fn clip<T: Scalar>(
    points: &[Vec3<T>],
    plane: &Plane<T>,
    epsilon: T,
    front: impl FnMut(usize, Vec3<T>),
) -> usize {
    split(points, plane, epsilon, front, |_, _| {}).front
}

#[cfg(test)]
mod tests {
    use super::*;

    const X: Plane<f64> = Plane {
        normal: [1.0, 0.0, 0.0],
        dist: 0.0,
    };
    const SQUARE: [Vec3<f64>; 4] = [
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
    ];

    #[test]
    fn quad_lies_on_its_plane() {
        let normal = [0.36, 0.48, 0.8];
        let plane = Plane { normal, dist: 12.0 };
        for point in plane.quad(100.0) {
            assert!(plane.distance(&point).abs() < 1e-12);
        }
    }

    #[test]
    fn split_through_the_middle() {
        let (mut front, mut back) = (Vec::new(), Vec::new());
        let counts = split(&SQUARE, &X, 0.01, |_, p| front.push(p), |_, p| back.push(p));
        assert_eq!(
            counts,
            SplitCounts {
                front: 4,
                back: 4,
                on: 2
            }
        );
        assert_eq!(
            front,
            [
                [0.0, -1.0, 0.0],
                [1.0, -1.0, 0.0],
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0]
            ]
        );
        assert!(back.iter().all(|p| p[0] <= 0.0));
    }

    #[test]
    fn plane_that_misses_the_polygon() {
        let plane = Plane { dist: -5.0, ..X };
        assert_eq!(clip(&SQUARE, &plane, 0.01, |_, _| {}), 4);
        let plane = Plane { dist: 5.0, ..X };
        assert_eq!(clip(&SQUARE, &plane, 0.01, |_, _| {}), 0);
    }

    #[test]
    fn empty_polygon() {
        let counts = split::<f32>(
            &[],
            &Plane {
                normal: [0.0, 0.0, 1.0],
                dist: 0.0,
            },
            0.1,
            |_, _| unreachable!(),
            |_, _| unreachable!(),
        );
        assert_eq!(counts, SplitCounts::default());
    }
}
