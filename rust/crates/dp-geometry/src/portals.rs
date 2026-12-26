//! What can be seen from a point through the openings of a map.
//!
//! A map is divided into convex rooms, its leafs. The openings between them, the
//! portals, are convex polygons. The search starts in the room of the viewer and
//! goes through each portal that faces the viewer. What is behind a portal can
//! only be seen inside a pyramid, from the viewer through the edges of the portal,
//! so the next portals are cut by its sides, and the search ends where nothing is
//! left.

use core::mem;
use core::ops::Range;

use crate::polygon::{Plane, Scalar, Vec3, clip, cross, dot};

/// The most sides that all pyramids on the way to a room can have together.
pub const MAX_PLANES: usize = 1024;

/// The most points of a polygon after it was cut. Others are dropped.
const MAX_POINTS: usize = 256;

/// Points this close to a plane count as on it.
const EPSILON: f32 = 1.0 / 32.0;

/// An axis aligned box.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    /// The smallest coordinates.
    pub mins: Vec3<f32>,
    /// The largest coordinates.
    pub maxs: Vec3<f32>,
}

impl Bounds {
    /// The box around both.
    pub fn union(&self, other: &Self) -> Self {
        let pick = |a: f32, b: f32, first: bool| if first { a } else { b };
        Self {
            mins: core::array::from_fn(|i| {
                let (a, b) = (self.mins[i], other.mins[i]);
                pick(a, b, a < b)
            }),
            maxs: core::array::from_fn(|i| {
                let (a, b) = (self.maxs[i], other.maxs[i]);
                pick(a, b, a > b)
            }),
        }
    }

    fn overlaps(&self, other: &Self) -> bool {
        (0..3).all(|i| self.mins[i] <= other.maxs[i] && self.maxs[i] >= other.mins[i])
    }

    fn is_inside(&self, other: &Self) -> bool {
        (0..3).all(|i| self.mins[i] >= other.mins[i] && self.maxs[i] <= other.maxs[i])
    }

    /// Whether the box around a triangle has more than its surface in common with
    /// this one.
    fn overlaps_triangle(&self, [a, b, c]: [&Vec3<f32>; 3]) -> bool {
        (0..3).all(|i| {
            a[i].min(b[i].min(c[i])) < self.maxs[i] && a[i].max(b[i].max(c[i])) > self.mins[i]
        })
    }
}

/// A place in the tree that divides the map.
pub enum Node<'a, M: Map + ?Sized> {
    /// Space divided by a plane, into what is in front of it and behind it.
    Split(&'a Plane<f32>, [M::Node; 2]),
    /// A room.
    Leaf(M::Leaf),
    /// Solid, or outside of the map.
    Closed,
}

/// The way out of a room into another one.
pub struct Portal<'a, L> {
    /// The plane it is on. The viewer sees through it from behind.
    pub plane: &'a Plane<f32>,
    /// The axis that the normal points along, if there is one.
    pub axis: Option<usize>,
    /// The corners.
    pub points: &'a [Vec3<f32>],
    /// The room on the other side.
    pub to: L,
}

/// A part of the visible surface of the map.
pub struct Surface {
    /// The space it takes.
    pub bounds: Bounds,
    /// Its triangles.
    pub triangles: Range<usize>,
}

/// A map that can be searched.
pub trait Map {
    /// Refers to a place in the tree.
    type Node: Copy;
    /// Refers to a room.
    type Leaf: Copy;

    /// A place in the tree.
    fn node(&self, node: Self::Node) -> Node<'_, Self>;
    /// The number of a room, from 0.
    fn index(&self, leaf: Self::Leaf) -> usize;
    /// The space that a room takes.
    fn bounds(&self, leaf: Self::Leaf) -> Bounds;
    /// The numbers of the surfaces in a room.
    fn surfaces(&self, leaf: Self::Leaf) -> &[i32];
    /// The ways out of a room.
    fn portals(&self, leaf: Self::Leaf) -> impl Iterator<Item = Portal<'_, Self::Leaf>>;
    /// A surface.
    fn surface(&self, index: usize) -> Surface;
    /// The corners of a triangle.
    fn triangle(&self, index: usize) -> [&Vec3<f32>; 3];
}

/// A set of numbers, one bit for each.
struct Bits<'a>(&'a mut [u8]);

impl Bits<'_> {
    fn contains(&self, index: usize) -> bool {
        self.0[index >> 3] & 1 << (index & 7) != 0
    }

    fn insert(&mut self, index: usize) {
        self.0[index >> 3] |= 1 << (index & 7);
    }

    fn remove(&mut self, index: usize) {
        self.0[index >> 3] &= !(1 << (index & 7));
    }
}

/// Numbers in the order they were found, each only once.
pub struct Found<'a> {
    set: Bits<'a>,
    list: &'a mut [i32],
    count: usize,
}

impl<'a> Found<'a> {
    /// `set` needs a bit for each number, and `list` room for all that aren't in
    /// `set` yet.
    pub fn new(set: &'a mut [u8], list: &'a mut [i32]) -> Self {
        Self {
            set: Bits(set),
            list,
            count: 0,
        }
    }

    /// How many were found.
    pub fn count(&self) -> usize {
        self.count
    }

    fn insert(&mut self, index: usize) {
        if !self.set.contains(index) {
            self.set.insert(index);
            self.list[self.count] = index as i32;
            self.count += 1;
        }
    }
}

/// Where the results of a search go. What is `None` isn't needed.
#[derive(Default)]
pub struct Results<'a> {
    /// The visible rooms.
    pub leafs: Option<Found<'a>>,
    /// The visible surfaces. Without this, triangles aren't looked for either.
    pub surfaces: Option<Found<'a>>,
    /// The visible triangles, one bit for each, in up to two copies.
    pub triangles: [Option<&'a mut [u8]>; 2],
    /// Made smaller where visible rooms go further.
    pub mins: Option<&'a mut Vec3<f32>>,
    /// Made larger where visible rooms go further.
    pub maxs: Option<&'a mut Vec3<f32>>,
}

/// What to look for.
pub struct View<'a> {
    /// Where the viewer is.
    pub eye: Vec3<f32>,
    /// What is outside of these planes can't be seen.
    pub planes: &'a [Plane<f32>],
    /// Only surfaces and rooms in this box count.
    pub bounds: Bounds,
    /// Whether to test each triangle against the portals. Otherwise all of a
    /// visible room can be seen.
    pub exact: bool,
}

/// The search ran out of [`MAX_PLANES`], so something may be missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfPlanes;

/// Finds what can be seen, starting at a node.
///
/// `visiting` needs a zero bit for each room, and is as before in the end.
///
/// # Panics
///
/// If a result or `visiting` is too small.
pub fn search<M: Map>(
    map: &M,
    root: M::Node,
    view: &View<'_>,
    visiting: &mut [u8],
    results: &mut Results<'_>,
) -> Result<(), OutOfPlanes> {
    let mut planes = Vec::with_capacity(MAX_PLANES);
    planes.extend(view.planes.iter().take(MAX_PLANES));
    let mut search = Search {
        map,
        view,
        visiting: Bits(visiting),
        results,
        planes,
        points: Points::new(),
        complete: true,
    };
    search.start(root);
    if search.complete {
        Ok(())
    } else {
        Err(OutOfPlanes)
    }
}

/// Buffers for cutting a polygon.
struct Points([Vec<Vec3<f32>>; 2]);

impl Points {
    fn new() -> Self {
        Self([(); 2].map(|()| Vec::with_capacity(MAX_POINTS)))
    }

    /// Cuts off what is behind the planes.
    fn cut<'a>(&'a mut self, polygon: &'a [Vec3<f32>], planes: &[Plane<f32>]) -> &'a [Vec3<f32>] {
        let polygon = &polygon[..polygon.len().min(MAX_POINTS)];
        let Some((first, others)) = planes.split_first() else {
            return polygon;
        };
        let [points, next] = &mut self.0;
        clip_into(points, polygon, first);
        for plane in others {
            if points.is_empty() {
                break;
            }
            clip_into(next, points, plane);
            mem::swap(points, next);
        }
        points
    }
}

/// Replaces `to` with the part of a polygon in front of a plane.
fn clip_into(to: &mut Vec<Vec3<f32>>, polygon: &[Vec3<f32>], plane: &Plane<f32>) {
    to.clear();
    clip(polygon, plane, EPSILON, |_, point| {
        if to.len() < MAX_POINTS {
            to.push(point);
        }
    });
}

struct Search<'a, 'b, M> {
    map: &'a M,
    view: &'a View<'a>,
    visiting: Bits<'a>,
    results: &'a mut Results<'b>,
    /// The sides of the pyramids on the way here. Only the last one counts, but
    /// the search comes back to the others.
    planes: Vec<Plane<f32>>,
    points: Points,
    complete: bool,
}

impl<M: Map> Search<'_, '_, M> {
    /// Finds the rooms that the viewer is in. Close to a wall, that is both sides.
    fn start(&mut self, node: M::Node) {
        match self.map.node(node) {
            Node::Split(plane, [front, back]) => {
                let distance = f64::from(plane.distance(&self.view.eye));
                if distance > -0.1 {
                    self.start(front);
                }
                if distance < 0.1 {
                    self.start(back);
                }
            }
            Node::Leaf(leaf) => {
                // Those that an earlier start left behind don't count.
                let planes = self.view.planes.len().min(MAX_PLANES);
                self.enter(leaf, 0..planes);
            }
            Node::Closed => {}
        }
    }

    /// Looks around in a room, seen inside of these planes, and in what is behind
    /// it.
    fn enter(&mut self, leaf: M::Leaf, planes: Range<usize>) {
        let (map, eye) = (self.map, &self.view.eye);
        let index = map.index(leaf);
        if self.visiting.contains(index) {
            // Some maps have rooms that lead back to themselves.
            return;
        }
        self.visiting.insert(index);

        let bounds = map.bounds(leaf);
        if let Some(mins) = &mut self.results.mins {
            for (min, new) in mins.iter_mut().zip(bounds.mins) {
                *min = if *min > new { new } else { *min };
            }
        }
        if let Some(maxs) = &mut self.results.maxs {
            for (max, new) in maxs.iter_mut().zip(bounds.maxs) {
                *max = if *max < new { new } else { *max };
            }
        }
        if let Some(leafs) = &mut self.results.leafs {
            leafs.insert(index);
        }
        self.look(map.surfaces(leaf), planes.clone());

        for portal in map.portals(leaf) {
            let along = match portal.axis {
                Some(axis) => eye[axis],
                None => dot(eye, &portal.plane.normal),
            };
            let faces_viewer = along - portal.plane.dist < 0.0;
            if !faces_viewer || !map.bounds(portal.to).overlaps(&self.view.bounds) {
                continue;
            }
            let opening = self.points.cut(portal.points, &self.planes[planes.clone()]);
            if opening.len() < 3 {
                continue;
            }
            self.planes.truncate(planes.end);
            if planes.end + opening.len() > MAX_PLANES {
                self.complete = false;
                continue;
            }
            let next = if add_pyramid(&mut self.planes, eye, opening) {
                planes.end..self.planes.len()
            } else {
                planes.clone()
            };
            self.enter(portal.to, next);
        }
        self.visiting.remove(index);
    }

    /// Finds the visible triangles of these surfaces.
    fn look(&mut self, surfaces: &[i32], planes: Range<usize>) {
        let (map, view) = (self.map, self.view);
        let Some(found) = &mut self.results.surfaces else {
            return;
        };
        for &index in surfaces {
            let index = index as usize;
            let surface = map.surface(index);
            if !surface.bounds.overlaps(&view.bounds) {
                continue;
            }
            let inside = surface.bounds.is_inside(&view.bounds);
            let mut visible = false;
            for i in surface.triangles {
                let triangle = map.triangle(i);
                if is_in_front(&view.eye, triangle)
                    && (inside || view.bounds.overlaps_triangle(triangle))
                    && (!view.exact
                        || !self
                            .points
                            .cut(&triangle.map(|point| *point), &self.planes[planes.clone()])
                            .is_empty())
                {
                    visible = true;
                    for triangles in self.results.triangles.iter_mut().flatten() {
                        Bits(triangles).insert(i);
                    }
                }
            }
            if visible {
                found.insert(index);
            }
        }
    }
}

/// Adds the sides of the pyramid from the viewer through a polygon.
///
/// If the viewer is too close for that, so that the middle of the polygon wouldn't
/// be inside, returns false. The planes are useless then.
fn add_pyramid(planes: &mut Vec<Plane<f32>>, eye: &Vec3<f32>, points: &[Vec3<f32>]) -> bool {
    let sum = points.iter().fold([0.0; 3], |sum: Vec3<f32>, point| {
        core::array::from_fn(|i| sum[i] + point[i])
    });
    let scale = 1.0 / points.len() as f32;
    let middle = sum.map(|sum| sum * scale);

    let mut previous = points[points.len() - 1];
    for point in points {
        let along = core::array::from_fn(|i| previous[i] - point[i]);
        let normal = cross(&along, &core::array::from_fn(|i| eye[i] - point[i]));
        let squared = dot(&normal, &normal);
        let scale = if squared == 0.0 {
            0.0
        } else {
            squared.recip_sqrt()
        };
        let normal = normal.map(|n| n * scale);
        let dist = dot(eye, &normal);
        if dot(&normal, &middle) <= dist {
            return false;
        }
        planes.push(Plane { normal, dist });
        previous = *point;
    }
    true
}

/// Whether a point is on the side of a triangle that can be seen.
fn is_in_front(point: &Vec3<f32>, [a, b, c]: [&Vec3<f32>; 3]) -> bool {
    let normal = cross(
        &core::array::from_fn(|i| a[i] - b[i]),
        &core::array::from_fn(|i| c[i] - b[i]),
    );
    dot(&core::array::from_fn(|i| point[i] - a[i]), &normal) > 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three rooms in a row along the first axis, each 10 units long. The openings
    /// between them are 2 units wide, the second one further to the side.
    struct Row {
        openings: [[Vec3<f32>; 4]; 2],
        planes: [Plane<f32>; 2],
        triangles: [[Vec3<f32>; 3]; 3],
    }

    fn row(offset: f32) -> Row {
        let opening = |x, y| {
            [
                [x, y - 1.0, 1.0],
                [x, y + 1.0, 1.0],
                [x, y + 1.0, -1.0],
                [x, y - 1.0, -1.0],
            ]
        };
        let triangle = |x| [[x, -0.5, 0.0], [x, 0.5, 0.0], [x, 0.0, 0.5]];
        let normal = [1.0, 0.0, 0.0];
        Row {
            openings: [opening(10.0, 0.0), opening(20.0, offset)],
            planes: [10.0, 20.0].map(|dist| Plane { normal, dist }),
            triangles: [9.0, 19.0, 29.0].map(triangle),
        }
    }

    impl Map for Row {
        type Node = usize;
        type Leaf = usize;

        fn node(&self, node: usize) -> Node<'_, Self> {
            Node::Leaf(node)
        }
        fn index(&self, leaf: usize) -> usize {
            leaf
        }
        fn bounds(&self, leaf: usize) -> Bounds {
            let start = leaf as f32 * 10.0;
            Bounds {
                mins: [start, -10.0, -10.0],
                maxs: [start + 10.0, 10.0, 10.0],
            }
        }
        fn surfaces(&self, leaf: usize) -> &[i32] {
            &[0, 1, 2][leaf..=leaf]
        }
        fn portals(&self, leaf: usize) -> impl Iterator<Item = Portal<'_, usize>> {
            self.openings
                .get(leaf)
                .into_iter()
                .map(move |points| Portal {
                    plane: &self.planes[leaf],
                    axis: Some(0),
                    points,
                    to: leaf + 1,
                })
        }
        fn surface(&self, index: usize) -> Surface {
            Surface {
                bounds: self.bounds(index),
                triangles: index..index + 1,
            }
        }
        fn triangle(&self, index: usize) -> [&Vec3<f32>; 3] {
            self.triangles[index].each_ref()
        }
    }

    /// The rooms and triangles that can be seen from the middle of the first room.
    fn visible(map: &Row, exact: bool) -> (Vec<i32>, u8) {
        let view = View {
            eye: [5.0, 0.0, 0.0],
            planes: &[],
            bounds: Bounds {
                mins: [-100.0; 3],
                maxs: [100.0; 3],
            },
            exact,
        };
        let (mut leafs, mut surfaces, mut triangles) = ([0], [0], [0]);
        let (mut leaf_list, mut surface_list) = ([-1; 3], [-1; 3]);
        let mut results = Results {
            leafs: Some(Found::new(&mut leafs, &mut leaf_list)),
            surfaces: Some(Found::new(&mut surfaces, &mut surface_list)),
            triangles: [Some(&mut triangles), None],
            ..Default::default()
        };
        assert_eq!(search(map, 0, &view, &mut [0], &mut results), Ok(()));
        let count = results.leafs.unwrap().count();
        (leaf_list[..count].to_vec(), triangles[0])
    }

    #[test]
    fn openings_limit_the_view() {
        assert_eq!(visible(&row(0.0), true), (vec![0, 1, 2], 0b111));
        // At 20 units, the view through the first opening is 6 units wide.
        assert_eq!(visible(&row(3.0), false), (vec![0, 1, 2], 0b111));
        assert_eq!(visible(&row(3.0), true), (vec![0, 1, 2], 0b011));
        assert_eq!(visible(&row(4.5), true), (vec![0, 1], 0b011));
    }
}
