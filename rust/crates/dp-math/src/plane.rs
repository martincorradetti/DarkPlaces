//! Planes that are prepared for fast comparisons with boxes.

use crate::vector::{Vec3, dot};

/// A plane, as the engine stores it (`mplane_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plane {
    /// The direction the front faces.
    pub normal: Vec3,
    /// The distance from the origin along the normal.
    pub dist: f32,
    /// The axis that the normal points along, or 3 if there is none.
    pub axis: i32,
    /// Bit `n` is set if element `n` of the normal is negative.
    pub signs: i32,
}

impl Plane {
    /// Sets [`axis`](Self::axis) and [`signs`](Self::signs) from the normal.
    pub fn classify(&mut self) {
        self.axis = self.normal.iter().position(|&x| x == 1.0).unwrap_or(3) as i32;
        self.signs = (0..3)
            .map(|i| i32::from(self.normal[i] < 0.0) << i)
            .sum::<i32>();
    }

    /// Which sides of the plane a box touches: 1 is the front, 2 the back.
    pub fn box_sides(&self, mins: Vec3, maxs: Vec3) -> i32 {
        let sides = |front: f32, back: f32| {
            i32::from(front >= self.dist) | i32::from(back < self.dist) << 1
        };
        if let Some(axis) = usize::try_from(self.axis).ok().filter(|&axis| axis < 3) {
            return sides(maxs[axis], mins[axis]);
        }
        // The corners furthest in front of the plane and furthest behind it.
        let negative = |i: usize| self.signs >> i & 1 != 0;
        let pick = |i: usize| {
            if negative(i) {
                (mins[i], maxs[i])
            } else {
                (maxs[i], mins[i])
            }
        };
        let [x, y, z] = [pick(0), pick(1), pick(2)];
        sides(
            dot(self.normal, [x.0, y.0, z.0]),
            dot(self.normal, [x.1, y.1, z.1]),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_are_in_front_behind_or_both() {
        for normal in [[1.0, 0.0, 0.0], [-0.6, 0.0, 0.8]] {
            let mut plane = Plane {
                normal,
                dist: 5.0,
                ..Default::default()
            };
            plane.classify();
            let around = |distance: f32| {
                let centre = normal.map(|x| x * distance);
                plane.box_sides(centre.map(|x| x - 1.0), centre.map(|x| x + 1.0))
            };
            assert_eq!((around(8.0), around(5.0), around(1.0)), (1, 3, 2));
        }
    }
}
