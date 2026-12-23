//! Finds the corners and edges of brushes from maps, which are only given as planes.

use dp_geometry::polygon::{Plane, Vec3 as Point, clip};
use dp_math::vector::{Vec3, bounds, dot, normalize_once};

use crate::brush::{Face, PLANE_TOLERANCE, furthest};

/// A brush can have fewer planes than this, and as many corners and edges.
const MAX: usize = 256;
/// The most numbers of corners that its triangles can list.
const MAX_TRIANGLE_CORNERS: usize = 1024;
/// The most corners of one face.
const MAX_FACE_CORNERS: usize = 64;
/// Points with less than this as the square of their distance are the same.
const SAME_POINT: f32 = 2.0 / 32.0;
/// Edges with at least this cosine of the angle between them are the same.
const SAME_DIRECTION: f32 = 0.999;

const NAME: &str = "Collision_NewBrushFromPlanes:";

/// What was found out about a brush. All of its planes are kept as faces, even if
/// they don't touch it.
#[derive(Clone, Debug, PartialEq)]
pub struct Compiled {
    /// The corners. If there are none, something is wrong with the planes.
    pub points: Vec<Vec3>,
    /// The directions of the edges, without duplicates.
    pub edges: Vec<Vec3>,
    /// The surface, as triangles of points.
    pub triangles: Vec<[i32; 3]>,
    /// Whether it is a box along the axes.
    pub is_box: bool,
    /// The lowest corner of a box that is one unit larger on each side.
    pub mins: Vec3,
    /// Its highest corner.
    pub maxs: Vec3,
}

/// Finds the shape of the volume behind all planes. `None` if there are too many
/// or too few. Anything odd is passed to `note`.
pub fn compile<T>(faces: &[Face<T>], mut note: impl FnMut(String)) -> Option<Compiled> {
    let mut failed = |why: &str| {
        note(format!("{NAME} failed to build collision brush: {why}\n"));
        None
    };
    if faces.len() >= MAX {
        return failed("too many planes for buffer");
    }

    let planes: Vec<_> = faces.iter().map(|face| double(&face.plane)).collect();
    let furthest_plane = planes.iter().fold(0.0, |max, plane| {
        let dist = plane.dist.abs();
        if max > dist { max } else { dist }
    });
    // Large enough to enclose the brush.
    let size = (furthest_plane * (4.0 / 1024.0) + 2.0).floor() * 1024.0;

    let mut points: Vec<Vec3> = Vec::new();
    let mut edges: Vec<Vec3> = Vec::new();
    let mut triangles = Vec::new();
    let mut is_box = true;
    // The face as far as it has been cut, and what the next cut leaves of it.
    let (mut polygon, mut part) = (Vec::new(), Vec::new());
    for (i, plane) in planes.iter().enumerate() {
        // Cut the face out of a large square.
        polygon.clear();
        polygon.extend(plane.quad(size));
        for (k, other) in planes.iter().enumerate() {
            if !(3..=MAX_FACE_CORNERS).contains(&polygon.len()) {
                break;
            }
            if k != i {
                let behind = Plane {
                    normal: other.normal.map(|x| -x),
                    dist: -other.dist,
                };
                part.clear();
                clip(&polygon, &behind, PLANE_TOLERANCE.into(), |_, p| {
                    part.push(p)
                });
                std::mem::swap(&mut polygon, &mut part);
            }
        }
        if polygon.len() < 3 {
            continue;
        }

        let is_corner = |point: &Point<f64>| {
            let touching = planes.iter().filter(|plane| {
                let [x, y, z] = plane.normal;
                let along = point[0] * x + point[1] * y + point[2] * z;
                (along - plane.dist).abs() < f64::from(PLANE_TOLERANCE)
            });
            touching.count() >= 3
        };
        if !polygon.iter().all(is_corner) {
            note(format!(
                "{NAME} warning: polygon point does not lie on at least 3 planes\n"
            ));
        }
        let mut failed = |why: &str| {
            note(format!("{NAME} failed to build collision brush: {why}\n"));
            None
        };
        if polygon.len() > MAX_FACE_CORNERS {
            return failed("too many points for buffer");
        }
        if (triangles.len() + polygon.len() - 2) * 3 > MAX_TRIANGLE_CORNERS {
            return failed("too many triangle elements for buffer");
        }

        let mut corners = Vec::with_capacity(polygon.len());
        for point in &polygon {
            let point = point.map(|x| x as f32);
            let same = |other: &Vec3| {
                let [x, y, z]: Vec3 = std::array::from_fn(|i| point[i] - other[i]);
                x * x + y * y + z * z < SAME_POINT
            };
            let number = points.iter().position(same).unwrap_or(points.len());
            if number == points.len() {
                if points.len() >= MAX {
                    return failed("too many points for buffer");
                }
                points.push(point);
            }
            corners.push(number as i32);
        }
        triangles.extend(corners[1..].windows(2).map(|w| [corners[0], w[0], w[1]]));

        let mut previous = polygon[polygon.len() - 1];
        for &point in &polygon {
            let direction = std::array::from_fn(|i| (point[i] - previous[i]) as f32);
            previous = point;
            let direction = normalize_once(direction);
            let known = |direction| edges.iter().any(|e| dot(direction, *e) >= SAME_DIRECTION);
            let opposite = direction.map(|x| -x);
            if known(direction) || known(opposite) {
                continue;
            }
            if edges.len() >= MAX {
                return failed("too many edgedirs for buffer");
            }
            edges.push(opposite);
        }

        is_box &= plane.normal.iter().filter(|x| **x == 0.0).count() >= 2;
    }

    let sizes = format!(
        "{} triangles, {} planes (input was {} planes), {} vertices\n",
        triangles.len(),
        faces.len(),
        faces.len(),
        points.len()
    );
    if faces.len() < 4 {
        note(format!("{NAME} failed to build collision brush: {sizes}"));
        return None;
    }
    if triangles.len() < 4 || points.len() < 4 {
        note(format!(
            "{NAME} unable to rebuild triangles/points for collision brush: {sizes}"
        ));
    }
    for Face { plane, .. } in faces {
        let dist = furthest(plane.normal, &points);
        if (plane.dist - dist).abs() > PLANE_TOLERANCE {
            let [x, y, z] = plane.normal;
            note(format!(
                "plane {x:.6} {y:.6} {z:.6} {:.6} mismatches dist {dist:.6}\n",
                plane.dist
            ));
        }
    }

    let (mins, maxs) = box_from_faces(faces).unwrap_or_else(|| match &points[..] {
        [first, others @ ..] => bounds(*first, others),
        [] => ([0.0; 3], [0.0; 3]),
    });
    Some(Compiled {
        points,
        edges,
        triangles,
        is_box,
        mins: mins.map(|x| x - 1.0),
        maxs: maxs.map(|x| x + 1.0),
    })
}

fn double(plane: &Plane<f32>) -> Plane<f64> {
    Plane {
        normal: plane.normal.map(f64::from),
        dist: plane.dist.into(),
    }
}

/// Map compilers put the six planes of the box around a brush first.
fn box_from_faces<T>(faces: &[Face<T>]) -> Option<(Vec3, Vec3)> {
    let (mut mins, mut maxs) = ([None; 3], [None; 3]);
    for Face { plane, .. } in &faces[..faces.len().min(6)] {
        // The first element that is 1 or -1 decides.
        let axis = plane.normal.iter().position(|x| x.abs() == 1.0);
        if let Some(axis) = axis {
            if plane.normal[axis] > 0.0 {
                maxs[axis] = Some(plane.dist);
            } else {
                mins[axis] = Some(-plane.dist);
            }
        }
    }
    let all = |[x, y, z]: [Option<f32>; 3]| Some([x?, y?, z?]);
    Some((all(mins)?, all(maxs)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(planes: &[(Vec3, f32)]) -> Vec<Face<()>> {
        let face = |&(normal, dist)| Face {
            texture: (),
            surface_flags: 0,
            plane: Plane { normal, dist },
        };
        planes.iter().map(face).collect()
    }

    const CUBE: [(Vec3, f32); 6] = [
        ([1.0, 0.0, 0.0], 16.0),
        ([-1.0, 0.0, 0.0], 16.0),
        ([0.0, 1.0, 0.0], 16.0),
        ([0.0, -1.0, 0.0], 16.0),
        ([0.0, 0.0, 1.0], 16.0),
        ([0.0, 0.0, -1.0], 16.0),
    ];

    #[test]
    fn a_cube_has_eight_corners_and_three_edges() {
        let cube = compile(&faces(&CUBE), |note| panic!("{note}")).unwrap();
        assert_eq!((cube.points.len(), cube.edges.len()), (8, 3));
        assert_eq!((cube.triangles.len(), cube.is_box), (12, true));
        assert_eq!((cube.mins, cube.maxs), ([-17.0; 3], [17.0; 3]));
    }

    #[test]
    fn a_cut_corner_makes_it_no_box() {
        let mut planes = CUBE.to_vec();
        planes.push(([0.6, 0.8, 0.0], 16.0));
        let brush = compile(&faces(&planes), |_| {}).unwrap();
        assert!(!brush.is_box);
        assert_eq!(brush.points.len(), 10);
    }

    #[test]
    fn too_few_planes_are_no_brush() {
        let mut notes = Vec::new();
        let brush = compile(&faces(&CUBE[..3]), |note| notes.push(note));
        assert_eq!(brush, None);
        assert!(notes[0].contains("3 planes"));
    }
}
