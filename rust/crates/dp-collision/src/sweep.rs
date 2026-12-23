//! Moves points and brushes in a straight line and finds what they run into.
//!
//! Two convex volumes are apart if one of these planes separates them: a face of
//! either, or one along an edge of each. So for each of these planes, this looks at
//! which part of the movement the two overlap along its normal. They collide if
//! something is left that all planes agree on.

use dp_geometry::polygon::Plane;
use dp_math::vector::{Vec3, cross, dot};

use crate::brush::{Brush, Face, add, furthest, nearest, sub};

/// Below this, two edges are too close to parallel to give a plane.
const MIN_CROSS_LENGTH_SQUARED: f32 = 1.0 / 4_194_304.0;

/// What happened when something moved towards a brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contact<T> {
    /// It ran into the brush from outside.
    Hit {
        /// The part of the movement until then, up to a small distance before it.
        fraction: f32,
        /// The plane it hit, facing it.
        normal: Vec3,
        /// The distance of the plane from the origin.
        dist: f32,
        /// The texture there.
        texture: T,
        /// The properties of the surface there.
        surface_flags: i32,
    },
    /// It was in the brush from the start.
    Inside {
        /// Whether it left the brush.
        leaves: bool,
        /// The way out through the closest face.
        exit: Exit<T>,
    },
}

/// The shortest way out of a brush.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Exit<T> {
    /// How deep it is inside, as a negative number. If the brush has no faces, 1.
    pub depth: f32,
    /// The direction to get out.
    pub normal: Vec3,
    /// The texture of that face, if there is one.
    pub texture: Option<T>,
}

impl<T: Copy> Exit<T> {
    fn new(closest: Closest, faces: &[Face<T>]) -> Self {
        let face = faces.get(closest.face);
        Self {
            depth: closest.distance,
            normal: face.map_or([0.0; 3], |face| face.plane.normal),
            texture: face.map(|face| face.texture),
        }
    }
}

/// The face that something inside is closest to.
struct Closest {
    distance: f32,
    face: usize,
}

impl Closest {
    const NONE: Self = Self {
        distance: 1.0,
        face: usize::MAX,
    };

    #[inline(always)]
    fn consider(&mut self, distance: f32, face: usize) {
        if self.distance < distance || self.distance == 1.0 {
            *self = Self { distance, face };
        }
    }
}

/// When a movement counts.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// How far from the surface to stop.
    pub nudge: f32,
    /// Something was already hit after this part of the movement, so what comes
    /// later doesn't matter.
    pub fraction: f64,
}

/// The part of the movement in which nothing separates the two so far.
struct Overlap {
    enter: f32,
    leave: f32,
    /// `enter`, but a bit before the surface.
    fraction: f32,
    limits: Limits,
}

enum Step {
    /// They don't meet.
    Apart,
    /// The movement now enters at this plane.
    Enters,
    Continues,
}

impl Overlap {
    fn new(limits: Limits) -> Self {
        Self {
            enter: -1.0,
            leave: 1.0,
            fraction: -1.0,
            limits,
        }
    }

    /// Takes one plane into account, with the distance from it at the start and the
    /// end. `TOUCHING` says whether something that starts exactly at the plane is
    /// outside.
    #[inline(always)]
    fn step<const TOUCHING: bool>(&mut self, start: f32, end: f32) -> Step {
        let outside = if TOUCHING { start >= 0.0 } else { start > 0.0 };
        if start > end {
            if end > 0.0 {
                return Step::Apart;
            }
            if outside {
                let scale = 1.0 / (start - end);
                let fraction = start * scale;
                if self.enter < fraction {
                    self.enter = fraction;
                    self.fraction = (start - self.limits.nudge) * scale;
                    if self.enter > self.leave || f64::from(self.fraction) >= self.limits.fraction {
                        return Step::Apart;
                    }
                    return Step::Enters;
                }
            }
        } else {
            if outside {
                return Step::Apart;
            }
            if end > 0.0 {
                let fraction = start / (start - end);
                if self.leave > fraction {
                    self.leave = fraction;
                    if self.enter > self.leave {
                        return Step::Apart;
                    }
                }
            }
        }
        Step::Continues
    }

    /// It enters at the plane that is `start` at the start and `end` at the end.
    fn hit<T>(
        &self,
        start: &Plane<f32>,
        end: &Plane<f32>,
        texture: T,
        surface_flags: i32,
    ) -> Contact<T> {
        let before = 1.0 - self.enter;
        let mix = |a: f32, b: f32| a * before + b * self.enter;
        let fraction = if self.fraction >= 0.0 {
            if self.fraction < 1.0 {
                self.fraction
            } else {
                1.0
            }
        } else {
            0.0
        };
        Contact::Hit {
            fraction,
            normal: std::array::from_fn(|i| mix(start.normal[i], end.normal[i])),
            dist: mix(start.dist, end.dist),
            texture,
            surface_flags,
        }
    }

    /// It never enters, so it was inside from the start.
    fn inside<T: Copy>(&self, closest: Closest, faces: &[Face<T>]) -> Contact<T> {
        Contact::Inside {
            leaves: self.leave < 1.0,
            exit: Exit::new(closest, faces),
        }
    }
}

/// A brush that moves, or another that it moves towards, at the start and at the
/// end. Both must have the same numbers of corners, edges and faces.
#[derive(Clone, Copy, Debug)]
pub struct Moving<'a, T> {
    /// At the start.
    pub start: Brush<'a, T>,
    /// At the end.
    pub end: Brush<'a, T>,
}

/// Whether two lists of directions are the same, including the signs of zeros.
fn same(a: &[Vec3], b: &[Vec3]) -> bool {
    let bits = |v: &Vec3| v.map(f32::to_bits);
    a.iter().map(bits).eq(b.iter().map(bits))
}

/// Moves one brush towards another. `None` if they don't touch, or not before the
/// limit.
#[inline]
pub fn brush<T: Copy>(moving: &Moving<T>, other: &Moving<T>, limits: Limits) -> Option<Contact<T>> {
    // Usually the other one doesn't move.
    let still = std::ptr::eq(other.start.points, other.end.points)
        && std::ptr::eq(other.start.faces, other.end.faces);

    let mut overlap = Overlap::new(limits);
    let mut closest = Closest::NONE;
    // The last plane where it entered, and what is there.
    let mut hit = None;

    // Compares them along two normals. If these are always the same, and the other
    // brush is still, so is the plane that touches it.
    let compare = |overlap: &mut Overlap, start: Vec3, end: Vec3, turns: bool| {
        let start = Plane {
            normal: start,
            dist: furthest(start, other.start.points),
        };
        let end = if turns {
            Plane {
                normal: end,
                dist: furthest(end, other.end.points),
            }
        } else {
            start
        };
        let start_distance = nearest(start.normal, moving.start.points) - start.dist;
        let end_distance = nearest(end.normal, moving.end.points) - end.dist;
        let step = overlap.step::<true>(start_distance, end_distance);
        (step, start_distance, [start, end])
    };

    for (i, (a, b)) in other.start.faces.iter().zip(other.end.faces).enumerate() {
        let (step, start_distance, planes) =
            compare(&mut overlap, a.plane.normal, b.plane.normal, !still);
        if start_distance <= 0.0 {
            closest.consider(start_distance, i);
        }
        match step {
            Step::Apart => return None,
            Step::Enters => hit = Some((planes, a.texture, a.surface_flags)),
            Step::Continues => {}
        }
    }

    // Brushes from maps have extra faces for collisions with boxes.
    if !(moving.start.is_box && other.start.has_box_faces) {
        for (a, b) in moving.start.faces.iter().zip(moving.end.faces) {
            let (a_normal, b_normal) = (a.plane.normal, b.plane.normal);
            let turns = !still || !same(&[a_normal], &[b_normal]);
            let (step, _, planes) = compare(&mut overlap, a_normal, b_normal, turns);
            match step {
                Step::Apart => return None,
                Step::Enters => hit = Some((planes, a.texture, a.surface_flags)),
                Step::Continues => {}
            }
        }

        let turns = !still || !same(moving.start.edges, moving.end.edges);
        for (other_start, other_end) in other.start.edges.iter().zip(other.end.edges) {
            for (start, end) in moving.start.edges.iter().zip(moving.end.edges) {
                // Both directions have the same length.
                let start_scale = match length_scale(cross(*other_start, *start)) {
                    Some(scale) => scale,
                    None => continue,
                };
                let end_scale = if turns {
                    match length_scale(cross(*other_end, *end)) {
                        Some(scale) => scale,
                        None => continue,
                    }
                } else {
                    start_scale
                };
                for flipped in [false, true] {
                    // Not only negated, because zeros would have a different sign.
                    let across = |a: Vec3, b: Vec3, scale: f32| {
                        let normal = if flipped { cross(b, a) } else { cross(a, b) };
                        normal.map(|x| x * scale)
                    };
                    let start = across(*other_start, *start, start_scale);
                    let end = if turns {
                        across(*other_end, *end, end_scale)
                    } else {
                        start
                    };
                    let (step, _, planes) = compare(&mut overlap, start, end, turns);
                    match step {
                        Step::Apart => return None,
                        Step::Enters => {
                            hit = Some((planes, other.start.texture, other.start.surface_flags));
                        }
                        Step::Continues => {}
                    }
                }
            }
        }
    }
    Some(match hit {
        Some(([start, end], texture, flags)) => overlap.hit(&start, &end, texture, flags),
        None => overlap.inside(closest, other.start.faces),
    })
}

/// What to multiply a vector with to make its length 1. `None` if it is too short.
fn length_scale(v: Vec3) -> Option<f32> {
    let length_squared = dot(v, v);
    if length_squared < MIN_CROSS_LENGTH_SQUARED {
        return None;
    }
    Some((1.0 / f64::from(length_squared).sqrt()) as f32)
}

/// Moves a point towards a brush, given as its faces at the start and at the end.
#[inline]
pub fn point<T: Copy>(
    start: Vec3,
    end: Vec3,
    faces: &[Face<T>],
    faces_at_end: &[Face<T>],
    limits: Limits,
) -> Option<Contact<T>> {
    let mut overlap = Overlap::new(limits);
    let mut closest = Closest::NONE;
    let mut hit = None;
    for (i, (a, b)) in faces.iter().zip(faces_at_end).enumerate() {
        let start_distance = dot(start, a.plane.normal) - a.plane.dist;
        let end_distance = dot(end, b.plane.normal) - b.plane.dist;
        if start_distance <= 0.0 {
            closest.consider(start_distance, i);
        }
        match overlap.step::<false>(start_distance, end_distance) {
            Step::Apart => return None,
            Step::Enters => hit = Some((a, b)),
            Step::Continues => {}
        }
    }
    Some(match hit {
        Some((a, b)) => overlap.hit(&a.plane, &b.plane, a.texture, a.surface_flags),
        None => overlap.inside(closest, faces),
    })
}

/// The way out of a brush for a point that is inside.
pub fn inside<T: Copy>(point: Vec3, faces: &[Face<T>]) -> Option<Exit<T>> {
    let mut closest = Closest::NONE;
    for (i, face) in faces.iter().enumerate() {
        let distance = dot(point, face.plane.normal) - face.plane.dist;
        if distance > 0.0 {
            return None;
        }
        closest.consider(distance, i);
    }
    Some(Exit::new(closest, faces))
}

/// Moves a point towards the front of a triangle with clockwise corners. Returns the
/// part of the movement until it hits, up to a small distance before that, and the
/// plane of the triangle.
#[inline]
pub fn triangle(
    start: Vec3,
    end: Vec3,
    [a, b, c]: [&Vec3; 3],
    limits: Limits,
) -> Option<(f32, Plane<f32>)> {
    let (a, b, c) = (*a, *b, *c);
    let (ab, cb) = (sub(a, b), sub(c, b));
    // Not normalized before it is needed.
    let normal = cross(ab, cb);
    let length_squared = dot(normal, normal);
    if length_squared < 0.0001 {
        return None;
    }
    let dist = dot(a, normal);
    let start_dist = dot(normal, start);
    if start_dist <= dist {
        return None;
    }
    let end_dist = dot(normal, end);
    if end_dist >= dist {
        return None;
    }

    let scale = 1.0 / (start_dist - end_dist);
    let fraction = (start_dist - dist) * scale;
    let nudged = fraction - limits.nudge * scale;
    if f64::from(nudged) >= limits.fraction {
        return None;
    }

    let impact = add(start, sub(end, start).map(|x| fraction * x));
    let outside = |edge_normal, corner| dot(impact, edge_normal) > dot(corner, edge_normal);
    if outside(cross(ab, normal), b)
        || outside(cross(normal, cb), c)
        || outside(cross(normal, sub(a, c)), a)
    {
        return None;
    }

    let scale = (1.0 / f64::from(length_squared).sqrt()) as f32;
    Some((
        nudged,
        Plane {
            normal: normal.map(|x| x * scale),
            dist: dist * scale,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush::BoxShape;

    const LIMITS: Limits = Limits {
        nudge: 0.03125,
        fraction: 1.0,
    };

    fn view<'a>(shape: &'a BoxShape<char>) -> Brush<'a, char> {
        Brush {
            points: &shape.points,
            edges: &shape.edges[..3],
            faces: &shape.faces,
            is_box: true,
            has_box_faces: false,
            texture: 'e',
            surface_flags: 0,
        }
    }

    #[test]
    fn a_box_stops_before_another() {
        let shape = |x: f32| BoxShape::new([x - 1.0, -1.0, -1.0], [x + 1.0, 1.0, 1.0], 'x', 7);
        let (wall, from, to) = (shape(0.0), shape(-10.0), shape(10.0));
        let other = Moving {
            start: view(&wall),
            end: view(&wall),
        };
        let trace = |from: &BoxShape<char>, to: &BoxShape<char>| {
            let moving = Moving {
                start: view(from),
                end: view(to),
            };
            brush(&moving, &other, LIMITS)
        };
        let Some(Contact::Hit {
            fraction, normal, ..
        }) = trace(&from, &to)
        else {
            panic!("it should hit");
        };
        assert_eq!(fraction, (8.0 - 0.03125) / 20.0);
        assert_eq!(normal, [-1.0, 0.0, 0.0]);
        assert_eq!(trace(&to, &shape(20.0)), None);
        let Some(Contact::Inside { leaves: true, exit }) = trace(&shape(1.5), &to) else {
            panic!("it should start inside");
        };
        assert_eq!((exit.depth, exit.normal), (-0.5, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn a_point_hits_a_box_or_is_inside() {
        let wall = BoxShape::new([-1.0; 3], [1.0; 3], 'x', 7);
        let trace = |from, to| point(from, to, &wall.faces, &wall.faces, LIMITS);
        assert!(matches!(
            trace([0.0, 0.0, 9.0], [0.0; 3]),
            Some(Contact::Hit {
                texture: 'x',
                surface_flags: 7,
                ..
            })
        ));
        assert_eq!(trace([0.0, 0.0, 9.0], [0.0, 0.0, 2.0]), None);
        assert_eq!(inside([0.0, 0.5, 0.0], &wall.faces).unwrap().depth, -0.5);
        assert_eq!(inside([0.0, 1.5, 0.0], &wall.faces), None);
    }

    #[test]
    fn triangles_are_only_hit_from_the_front() {
        let corners = [[0.0, 0.0, 0.0], [0.0, 8.0, 0.0], [8.0, 0.0, 0.0]];
        let [above, below] = [[1.0, 1.0, 4.0], [1.0, 1.0, -4.0]];
        let hits = |from, to| triangle(from, to, corners.each_ref(), LIMITS).is_some();
        assert!(hits(above, below) != hits(below, above));
        assert!(!hits([9.0, 9.0, 4.0], [9.0, 9.0, -4.0]));
        assert!(!hits([9.0, 9.0, -4.0], [9.0, 9.0, 4.0]));
    }
}
