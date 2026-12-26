//! What can be calculated for the triangles of any mesh: directions of its vertices, whether they
//! are valid, and a mesh without duplicate vertices.

use dp_math::vector::{Vec3, cross, dot, normalize_once};

/// The numbers of three vertices.
pub type Triangle = [i32; 3];

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(sum: &mut Vec3, v: Vec3) {
    for (sum, v) in sum.iter_mut().zip(v) {
        *sum += v;
    }
}

fn negate(v: Vec3) -> Vec3 {
    v.map(|x| -x)
}

/// The values of a triangle's vertices. `None` if one of them doesn't exist.
fn corners<T: Copy>(triangle: Triangle, values: &[T]) -> Option<[T; 3]> {
    let [a, b, c] = triangle.map(|vertex| values.get(vertex as usize).copied());
    Some([a?, b?, c?])
}

/// Calculates the normals of the vertices from `first` on: the average of the triangles, where
/// large ones count more if `by_area` is true. Triangles with vertices that don't exist are left out.
pub fn normals(
    first: usize,
    positions: &[Vec3],
    triangles: &[Triangle],
    normals: &mut [Vec3],
    by_area: bool,
) {
    if let Some(normals) = normals.get_mut(first..) {
        normals.fill([0.0; 3]);
    }
    for &triangle in triangles {
        let Some([a, b, c]) = corners(triangle, positions) else {
            continue;
        };
        let mut normal = cross(sub(a, b), sub(c, b));
        if !by_area {
            normal = normalize_once(normal);
        }
        for vertex in triangle {
            if let Some(sum) = normals.get_mut(vertex as usize) {
                add(sum, normal);
            }
        }
    }
    for normal in normals.iter_mut().skip(first) {
        *normal = normalize_once(*normal);
    }
}

/// What [`tangents`] needs to know about the vertices. All have the same length.
#[derive(Clone, Copy, Debug)]
pub struct Shape<'a> {
    /// Where they are.
    pub positions: &'a [Vec3],
    /// Where they are in the texture.
    pub texcoords: &'a [[f32; 2]],
    /// Their normals.
    pub normals: &'a [Vec3],
}

/// Calculates the directions of the texture's axes for the vertices from `first` on, as in
/// [`normals`]. They are perpendicular to the normals.
pub fn tangents(
    first: usize,
    shape: Shape<'_>,
    triangles: &[Triangle],
    [s, t]: [&mut [Vec3]; 2],
    by_area: bool,
) {
    for axis in [&mut *s, &mut *t] {
        if let Some(axis) = axis.get_mut(first..) {
            axis.fill([0.0; 3]);
        }
    }
    // With the same length for all, one test is enough for each vertex.
    let count = s
        .len()
        .min(t.len())
        .min(shape.positions.len())
        .min(shape.texcoords.len());
    let (s, t) = (&mut s[..count], &mut t[..count]);
    let (positions, texcoords) = (&shape.positions[..count], &shape.texcoords[..count]);
    for &triangle in triangles {
        let [a, b, c] = triangle.map(|vertex| vertex as usize);
        if a >= count || b >= count || c >= count {
            continue;
        }
        let [p0, p1, p2] = [positions[a], positions[b], positions[c]];
        let [tc0, tc1, tc2] = [texcoords[a], texcoords[b], texcoords[c]];
        let (edge1, edge2) = (sub(p1, p0), sub(p2, p0));
        let normal = cross(edge2, edge1);
        let along = |axis: usize| {
            let (tc1, tc2) = (tc1[axis] - tc0[axis], tc2[axis] - tc0[axis]);
            [0, 1, 2].map(|i| tc1 * edge2[i] - tc2 * edge1[i])
        };
        let (mut s_axis, mut t_axis) = (along(1), along(0));
        // The texture is mirrored.
        if dot(cross(t_axis, s_axis), normal) < 0.0 {
            (s_axis, t_axis) = (negate(s_axis), negate(t_axis));
        }
        if !by_area {
            (s_axis, t_axis) = (normalize_once(s_axis), normalize_once(t_axis));
        }
        for vertex in [a, b, c] {
            add(&mut s[vertex], s_axis);
            add(&mut t[vertex], t_axis);
        }
    }
    let count = count.min(shape.normals.len());
    let used = first.min(count)..count;
    let vertices = s[used.clone()].iter_mut().zip(&mut t[used.clone()]);
    for ((s, t), &normal) in vertices.zip(&shape.normals[used]) {
        *s = perpendicular(*s, normal);
        *t = perpendicular(*t, normal);
    }
}

/// The direction without the part that goes along the normal, with length 1.
fn perpendicular(direction: Vec3, normal: Vec3) -> Vec3 {
    let distance = -dot(direction, normal);
    let [x, y, z] = direction;
    normalize_once([
        x + distance * normal[0],
        y + distance * normal[1],
        z + distance * normal[2],
    ])
}

/// Rounds numbers down to multiples of `step`.
pub fn snap(values: &mut [f32], step: f32) {
    let inverse = 1.0 / f64::from(step);
    for value in values {
        *value = ((f64::from(*value) * inverse).floor() * f64::from(step)) as f32;
    }
}

/// Whether a triangle has a surface, and vertices that exist.
pub fn has_area(triangle: Triangle, positions: &[Vec3]) -> bool {
    corners(triangle, positions).is_some_and(|[a, b, c]| {
        let normal = cross(sub(b, a), sub(c, a));
        let area = dot(normal, normal);
        area >= 0.001 || area.is_nan()
    })
}

/// How many numbers something doesn't hold for, and the last of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mistakes {
    /// How many there are.
    pub count: usize,
    /// Which one is the last, or 0.
    pub last: usize,
}

impl Mistakes {
    /// Counts for which places this is true.
    pub fn find(wrong: impl Iterator<Item = bool>) -> Self {
        wrong.enumerate().filter(|&(_, is_wrong)| is_wrong).fold(
            Self::default(),
            |found, (last, _)| Self {
                count: found.count + 1,
                last,
            },
        )
    }

    /// Adds those that were found later.
    pub fn and(self, later: Self) -> Self {
        Self {
            count: self.count + later.count,
            last: if later.count > 0 {
                later.last
            } else {
                self.last
            },
        }
    }
}

/// How many starts [`Welder::heads`] has.
pub const HEADS: usize = 1024;

/// Puts a mesh together in which each place has only one vertex.
#[derive(Debug)]
pub struct Welder<'a> {
    /// One more than the number of the last vertex with this hash, or 0.
    pub heads: &'a mut [u32; HEADS],
    /// For each vertex the one before it with the same hash, in the same way.
    pub next: &'a mut [u32],
    /// The places, of which the first `count` are used.
    pub positions: &'a mut [Vec3],
    /// How many there are.
    pub count: usize,
}

impl Welder<'_> {
    /// The number of the vertex at this place, which is a new one if there is none. `None` if there
    /// is no room.
    pub fn vertex(&mut self, position: Vec3) -> Option<i32> {
        let [x, y, z] = position;
        let hash = (x * 2003.0 + y * 4001.0 + z * 7919.0) as i64 as usize % HEADS;
        let mut found = self.heads[hash];
        while let Some(index) = (found as usize).checked_sub(1) {
            if self.positions[index] == position {
                return Some(index as i32);
            }
            found = self.next[index];
        }
        let index = self.count;
        *self.positions.get_mut(index)? = position;
        *self.next.get_mut(index)? = self.heads[hash];
        self.count += 1;
        self.heads[hash] = self.count as u32;
        Some(index as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [Vec3; 4] = [
        [0.0, 0.0, 0.0],
        [2.0, 0.0, 0.0],
        [2.0, 2.0, 0.0],
        [0.0, 2.0, 0.0],
    ];

    #[test]
    fn a_flat_mesh_has_one_direction() {
        let triangles = [[0, 1, 2], [0, 2, 3], [0, 1, 9], [-1, 0, 1]];
        for by_area in [false, true] {
            let mut normals = [[7.0; 3]; 4];
            super::normals(0, &SQUARE, &triangles, &mut normals, by_area);
            assert_eq!(normals, [[0.0, 0.0, -1.0]; 4]);
            let texcoords = SQUARE.map(|[x, y, _]| [x, -y]);
            let shape = Shape {
                positions: &SQUARE,
                texcoords: &texcoords,
                normals: &normals,
            };
            let (mut s, mut t) = ([[7.0; 3]; 4], [[7.0; 3]; 4]);
            tangents(0, shape, &triangles, [&mut s, &mut t], by_area);
            for (s, t) in s.iter().zip(&t) {
                assert_eq!((s[0].abs(), s[1], s[2]), (1.0, 0.0, 0.0));
                assert_eq!((t[0], t[1].abs(), t[2]), (0.0, 1.0, 0.0));
            }
        }
    }

    #[test]
    fn vertices_before_the_first_stay() {
        let mut normals = [[7.0; 3]; 4];
        super::normals(2, &SQUARE, &[], &mut normals, true);
        assert_eq!(normals, [[7.0; 3], [7.0; 3], [0.0; 3], [0.0; 3]]);
    }

    #[test]
    fn thin_triangles_have_no_area() {
        assert!(has_area([0, 1, 2], &SQUARE));
        assert!(!has_area([0, 1, 1], &SQUARE));
        assert!(!has_area([0, 1, 4], &SQUARE));
    }

    #[test]
    fn numbers_are_rounded_down() {
        let mut values = [1.9, -0.1, 3.0];
        snap(&mut values, 1.0);
        assert_eq!(values, [1.0, -1.0, 3.0]);
        let mut values = [0.3, -0.3];
        snap(&mut values, 0.25);
        assert_eq!(values, [0.25, -0.5]);
    }

    #[test]
    fn mistakes_are_counted() {
        let found = Mistakes::find([false, true, true, false].into_iter());
        assert_eq!(found, Mistakes { count: 2, last: 2 });
        assert_eq!(found.and(Mistakes::default()), found);
        let later = Mistakes { count: 1, last: 0 };
        assert_eq!(found.and(later), Mistakes { count: 3, last: 0 });
    }

    #[test]
    fn each_place_has_one_vertex() {
        let (mut heads, mut next, mut positions) = ([0; HEADS], [0; 3], [[0.0; 3]; 3]);
        let mut welder = Welder {
            heads: &mut heads,
            next: &mut next,
            positions: &mut positions,
            count: 0,
        };
        let places = [
            ([0.0, 0.0, 0.0], Some(0)),
            // The same hash.
            ([4001.0, -2003.0, 0.0], Some(1)),
            ([-0.0, 0.0, -0.0], Some(0)),
            ([4001.0, -2003.0, 0.0], Some(1)),
            ([1.0, 2.0, 3.0], Some(2)),
            ([4.0, 5.0, 6.0], None),
            ([1.0, 2.0, 3.0], Some(2)),
        ];
        for (place, number) in places {
            assert_eq!(welder.vertex(place), number);
        }
        assert_eq!(welder.count, 3);
    }
}
