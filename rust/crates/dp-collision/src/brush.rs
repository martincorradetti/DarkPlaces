//! Convex brushes, the volumes that things collide with.

use dp_geometry::polygon::Plane;
use dp_math::matrix::Matrix;
use dp_math::vector::{Vec3, cross, dot, normalize_once};

/// How far points can be from a plane that they belong to.
pub const PLANE_TOLERANCE: f32 = 2.0 / 32.0;

/// A plane that bounds a brush (`colplanef_t`). `T` says which texture is on it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Face<T> {
    /// The texture that things hit here.
    pub texture: T,
    /// Properties of the surface, in the numbering of Quake 3.
    pub surface_flags: i32,
    /// The front is outside of the brush.
    pub plane: Plane<f32>,
}

/// A convex volume. All its data belongs to somebody else.
#[derive(Clone, Copy, Debug)]
pub struct Brush<'a, T> {
    /// The corners.
    pub points: &'a [Vec3],
    /// The directions of the edges, where opposite ones count as the same.
    pub edges: &'a [Vec3],
    /// The planes around it.
    pub faces: &'a [Face<T>],
    /// Whether it is a box along the axes.
    pub is_box: bool,
    /// Whether its faces are enough to collide with such boxes.
    pub has_box_faces: bool,
    /// The texture where it is hit at an edge.
    pub texture: T,
    /// The same for the properties of the surface.
    pub surface_flags: i32,
}

/// The corners, edges and faces of a box, or of a single point.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct BoxShape<T> {
    /// A point only uses the first one. The others are zero.
    pub points: [Vec3; 8],
    /// Only the first three are used, or none for a point.
    pub edges: [Vec3; 6],
    /// Not used for a point.
    pub faces: [Face<T>; 6],
}

impl<T: Copy> BoxShape<T> {
    /// Whether the box from `mins` to `maxs` is only a point.
    pub fn is_point(mins: Vec3, maxs: Vec3) -> bool {
        mins == maxs
    }

    /// The box from `mins` to `maxs`.
    pub fn new(mins: Vec3, maxs: Vec3, texture: T, surface_flags: i32) -> Self {
        let face = |normal, dist| Face {
            texture,
            surface_flags,
            plane: Plane { normal, dist },
        };
        let mut shape = Self {
            points: [[0.0; 3]; 8],
            edges: [[0.0; 3]; 6],
            faces: [face([0.0; 3], 0.0); 6],
        };
        if Self::is_point(mins, maxs) {
            shape.points[0] = mins;
            return shape;
        }
        let corner = |i: usize, axis: usize| [mins, maxs][i >> axis & 1][axis];
        shape.points = std::array::from_fn(|i| [corner(i, 0), corner(i, 1), corner(i, 2)]);
        for axis in 0..3 {
            shape.edges[axis][axis] = 1.0;
            let mut normal = [0.0; 3];
            normal[axis] = -1.0;
            shape.faces[axis * 2] = face(normal, -mins[axis]);
            normal[axis] = 1.0;
            shape.faces[axis * 2 + 1] = face(normal, maxs[axis]);
        }
        shape
    }
}

/// Moves corners and faces.
pub fn translate<T>(offset: Vec3, points: &mut [Vec3], faces: &mut [Face<T>]) {
    for face in faces {
        face.plane.dist += dot(offset, face.plane.normal);
    }
    for point in points {
        *point = add(*point, offset);
    }
}

/// Transforms corners, edges and faces, and returns the smallest box around the
/// corners. The edges are moved as well, not only turned, as in the original.
pub fn transform<T>(
    matrix: &Matrix,
    points: &mut [Vec3],
    edges: &mut [Vec3],
    faces: &mut [Face<T>],
) -> (Vec3, Vec3) {
    for Face { plane, .. } in faces {
        let [x, y, z, dist] = matrix.positive_plane(plane.normal, plane.dist);
        *plane = Plane {
            normal: [x, y, z],
            dist,
        };
    }
    for point in edges.iter_mut().chain(&mut *points) {
        *point = matrix.point(*point);
    }
    let Some((&first, others)) = points.split_first() else {
        return ([0.0; 3], [0.0; 3]);
    };
    let (mut mins, mut maxs) = (first, first);
    for point in others {
        for axis in 0..3 {
            if point[axis] < mins[axis] {
                mins[axis] = point[axis];
            }
            if point[axis] > maxs[axis] {
                maxs[axis] = point[axis];
            }
        }
    }
    (mins, maxs)
}

/// In which direction the planes at the edges of a triangle face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sides {
    /// Half to the side and half to the front, so that things that got into the
    /// triangle a bit slide out of it.
    Sloped,
    /// Along the plane of two axes that is closest to the triangle.
    Axial,
    /// Along the triangle.
    Perpendicular,
}

/// A triangle as a brush without thickness.
#[derive(Clone, Copy, Debug)]
pub struct TriangleBrush<T> {
    points: [Vec3; 3],
    edges: [Vec3; 3],
    faces: [Face<T>; 5],
    degenerate: bool,
}

impl<T: Copy> TriangleBrush<T> {
    /// Makes a brush of a triangle after moving its corners to the next multiple of
    /// 1/32.
    pub fn new(points: [Vec3; 3], sides: Sides, texture: T, surface_flags: i32) -> Self {
        let points = points.map(|p| p.map(snap));
        let [a, b, c] = points;
        let face = |normal, dist| Face {
            texture,
            surface_flags,
            plane: Plane { normal, dist },
        };

        let normal = cross(sub(a, b), sub(c, b));
        if dot(normal, normal) < 0.0001 {
            // Some curved surfaces in maps contain these. The edges still count.
            return Self {
                points,
                edges: [sub(b, a), sub(c, b), sub(a, c)],
                faces: [face([0.0; 3], 0.0); 5],
                degenerate: true,
            };
        }
        let normal = normalize_once(normal);
        let dist = dot(a, normal);
        let edges = [sub(c, a), sub(a, b), sub(b, c)];
        let sides = match sides {
            Sides::Sloped => {
                edges.map(|e| normalize_once(add(normalize_once(cross(e, normal)), normal)))
            }
            Sides::Axial => {
                let mut axis = 0;
                for i in 1..3 {
                    if normal[axis].abs() < normal[i].abs() {
                        axis = i;
                    }
                }
                let mut axial = [0.0; 3];
                axial[axis] = if normal[axis] < 0.0 { -1.0 } else { 1.0 };
                edges.map(|mut e| {
                    e[axis] = 0.0;
                    normalize_once(cross(e, axial))
                })
            }
            Sides::Perpendicular => edges.map(|e| normalize_once(cross(e, normal))),
        };
        Self {
            points,
            edges,
            faces: [
                face(normal, dist),
                face(normal.map(|x| -x), -dist),
                face(sides[0], dot(c, sides[0])),
                face(sides[1], dot(a, sides[1])),
                face(sides[2], dot(b, sides[2])),
            ],
            degenerate: false,
        }
    }

    /// The brush. A triangle without an area has no faces.
    pub fn brush(&self) -> Brush<'_, T> {
        let Face {
            texture,
            surface_flags,
            ..
        } = self.faces[0];
        Brush {
            points: &self.points,
            edges: &self.edges,
            faces: if self.degenerate { &[] } else { &self.faces },
            is_box: false,
            has_box_faces: false,
            texture,
            surface_flags,
        }
    }
}

/// The next multiple of 1/32.
fn snap(x: f32) -> f32 {
    let scaled = x * 32.0 + 0.5;
    // Rounding down through an integer is faster than `floor` where the processor
    // may lack an instruction for it. Larger numbers have no fraction.
    let floor = if scaled.abs() < 8_388_608.0 {
        let whole = scaled as i32 as f32;
        let floor = if whole > scaled { whole - 1.0 } else { whole };
        floor.copysign(scaled)
    } else {
        scaled
    };
    floor * (1.0 / 32.0)
}

pub(crate) fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(crate) fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// How far the closest point is along a direction, or 0 if there are none.
#[inline(always)]
pub(crate) fn nearest(normal: Vec3, points: &[Vec3]) -> f32 {
    let Some((first, others)) = points.split_first() else {
        return 0.0;
    };
    others.iter().fold(dot(*first, normal), |best, point| {
        let dist = dot(*point, normal);
        if best < dist { best } else { dist }
    })
}

/// How far the furthest point is along a direction, or 0 if there are none.
#[inline(always)]
pub(crate) fn furthest(normal: Vec3, points: &[Vec3]) -> f32 {
    let Some((first, others)) = points.split_first() else {
        return 0.0;
    };
    others.iter().fold(dot(*first, normal), |best, point| {
        let dist = dot(*point, normal);
        if best > dist { best } else { dist }
    })
}

/// Whether two boxes touch, each given as its lowest and highest corner.
#[inline(always)]
pub fn boxes_touch(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    (0..3).all(|i| a.0[i] <= b.1[i] && a.1[i] >= b.0[i])
}

/// Whether the box around a triangle overlaps another one.
pub fn triangle_overlaps([a, b, c]: [Vec3; 3], (mins, maxs): (Vec3, Vec3)) -> bool {
    let min = |a: f32, b: f32| if a < b { a } else { b };
    let max = |a: f32, b: f32| if a > b { a } else { b };
    (0..3).all(|i| min(a[i], min(b[i], c[i])) < maxs[i] && max(a[i], max(b[i], c[i])) > mins[i])
}

impl<T> Brush<'_, T> {
    /// Looks for signs that the brush is broken, and describes each. Those that
    /// make it unusable are followed by a description of the whole brush in the
    /// format of the program `qhull`.
    pub fn problems(&self) -> Vec<String> {
        const NAME: &str = "Collision_ValidateBrush:";
        let show = |Plane { normal, dist }: &Plane<f32>| {
            let [x, y, z] = normal;
            format!("{x:.6} {y:.6} {z:.6} {dist:.6}")
        };
        let mut problems = Vec::new();
        let mut broken = false;
        if self.points.is_empty() {
            problems.push(format!("{NAME} brush with no points!\n"));
            broken = true;
        }
        if !self.faces.is_empty() {
            for (i, Face { plane, .. }) in self.faces.iter().enumerate() {
                if dot(plane.normal, plane.normal) < 0.0001 {
                    let plane = show(plane);
                    problems.push(format!("{NAME} plane #{i} ({plane}) is degenerate\n"));
                }
            }
            let (mut off_planes, mut loose) = (0, false);
            for (i, point) in self.points.iter().enumerate() {
                let mut on = 0;
                for (k, Face { plane, .. }) in self.faces.iter().enumerate() {
                    let distance = dot(*point, plane.normal) - plane.dist;
                    if distance > PLANE_TOLERANCE {
                        let ([x, y, z], plane) = (point, show(plane));
                        problems.push(format!(
                            "{NAME} point #{i} ({x:.6} {y:.6} {z:.6}) infront of plane #{k} ({plane})\n"
                        ));
                        broken = true;
                    }
                    if distance.abs() > PLANE_TOLERANCE {
                        off_planes += 1;
                    } else {
                        on += 1;
                    }
                }
                loose |= on < 3;
            }
            if loose {
                problems.push(format!(
                    "{NAME} some points have insufficient planes, every point must be on at least 3 planes to form a corner.\n"
                ));
                broken = true;
            }
            if off_planes == 0 {
                problems.push(format!(
                    "{NAME} all points lie on all planes (degenerate, no brush volume!)\n"
                ));
                broken = true;
            }
        }
        if broken {
            problems.push(format!("3 unnamed\n{}\n", self.points.len()));
            for [x, y, z] in self.points {
                problems.push(format!("{x:.6} {y:.6} {z:.6}\n"));
            }
            problems.push(format!("4\n{}\n", self.faces.len()));
            for face in self.faces {
                problems.push(show(&face.plane) + "\n");
            }
        }
        problems
    }

    /// The faces that have a corner in front of them.
    pub fn wrong_faces(&self) -> impl Iterator<Item = usize> {
        self.faces.iter().enumerate().flat_map(|(i, face)| {
            let Plane { normal, dist } = face.plane;
            self.points
                .iter()
                .filter(move |p| dot(**p, normal) > dist + PLANE_TOLERANCE)
                .map(move |_| i)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_snapped_like_with_floor() {
        for x in [
            0.0,
            -0.0,
            0.01,
            -0.01,
            1.5,
            -7.99,
            1e9,
            -1e9,
            -0.015625,
            f32::MAX,
        ] {
            let expected = (x * 32.0_f32 + 0.5).floor() * (1.0 / 32.0);
            assert_eq!(snap(x).to_bits(), expected.to_bits(), "{x}");
        }
    }

    #[test]
    fn a_box_has_no_problems_and_a_flat_one_does() {
        let shape = BoxShape::new([-1.0; 3], [2.0, 3.0, 4.0], (), 0);
        let brush = |points| Brush {
            points,
            edges: &[],
            faces: &shape.faces,
            is_box: true,
            has_box_faces: true,
            texture: (),
            surface_flags: 0,
        };
        assert!(brush(&shape.points).problems().is_empty());
        let outside = brush(&[[9.0, 0.0, 0.0]]);
        assert!(outside.problems()[0].contains("infront of plane #1 (1.000000 0.000000"));
        assert_eq!(outside.wrong_faces().collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn a_triangle_is_inside_of_its_faces() {
        let points = [[0.0, 0.0, 0.0], [0.0, 8.0, 1.0], [8.0, 0.0, 2.0]];
        for sides in [Sides::Sloped, Sides::Axial, Sides::Perpendicular] {
            let triangle = TriangleBrush::new(points, sides, (), 0);
            assert_eq!(triangle.brush().wrong_faces().count(), 0);
            assert_eq!(triangle.brush().faces.len(), 5);
        }
        let flat = TriangleBrush::new([points[0], points[1], points[1]], Sides::Axial, (), 0);
        assert!(flat.brush().faces.is_empty());
    }
}
