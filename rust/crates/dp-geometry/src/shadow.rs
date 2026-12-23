//! A BSP tree of shadow volumes, for finding what a light can't reach.
//!
//! Derived from `svbsp.c` by Ashley Rose Hale (LadyHavoc), who placed it in the
//! public domain.
//!
//! Every occluder adds a plane through the light for each of its sides, and its
//! own plane. The space behind all of them is in shadow. Later polygons are cut
//! by the planes they cross, and the parts that end up in shadow are dropped.

use core::hint::black_box;

use crate::polygon::{Plane, Vec3, cross, dot};

/// The most points a polygon can have, before and after it is cut.
pub const MAX_POINTS: usize = 64;

/// Polygons with up to this many points take less space on the stack.
const SMALL: usize = 8;

/// Points this close to a plane count as on it.
const EPSILON: f32 = 1.0 / 1024.0;

/// A plane that splits space in two.
///
/// Children and parents are numbers rather than an enum because C code owns and
/// reads the nodes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    /// The node that this one is a child of, or -1 for the root.
    pub parent: i32,
    /// What is in front of the plane and behind it: a node, [`EMPTY`] or
    /// [`SHADOW`].
    pub children: [i32; 2],
    /// Unused.
    pub padding: i32,
    /// The normal and distance of the plane.
    pub plane: [f32; 4],
}

/// A child that is lit space.
pub const EMPTY: i32 = -1;
/// A child that is in shadow.
pub const SHADOW: i32 = -2;

const FRONT: usize = 0;
const BACK: usize = 1;

/// Counts of polygons, and of the fragments they were cut into.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Completely in shadow.
    pub rejected: i32,
    /// At least partly lit.
    pub accepted: i32,
    /// Fragments in shadow.
    pub fragments_rejected: i32,
    /// Lit fragments.
    pub fragments_accepted: i32,
}

/// What [`ShadowTree::add`] does with the lit parts of a polygon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Nothing.
    Query,
    /// Adds their shadows to the tree.
    Occlude,
}

/// Which parts of a polygon exist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    /// Some of it is in shadow.
    pub shadowed: bool,
    /// Some of it is lit.
    pub lit: bool,
}

impl Visibility {
    const SHADOWED: Self = Self {
        shadowed: true,
        lit: false,
    };
    const LIT: Self = Self {
        shadowed: false,
        lit: true,
    };

    fn or(self, other: Self) -> Self {
        Self {
            shadowed: self.shadowed || other.shadowed,
            lit: self.lit || other.lit,
        }
    }
}

/// The tree. It lives in a caller's array of nodes and never allocates.
#[derive(Debug)]
pub struct ShadowTree<'a> {
    /// The position of the light.
    pub origin: Vec3<f32>,
    /// Space for nodes.
    pub nodes: &'a mut [Node],
    /// How many nodes are in use.
    pub len: usize,
    /// Whether an occluder was left out because there were too few nodes.
    pub ran_out_of_nodes: bool,
    /// Statistics on occluders.
    pub occluders: Counts,
    /// Statistics on queries.
    pub queries: Counts,
}

/// A place in the tree: one side of a node.
#[derive(Clone, Copy)]
struct Place {
    node: usize,
    side: usize,
}

impl<'a> ShadowTree<'a> {
    /// How many nodes an empty tree has.
    pub const MIN_NODES: usize = 3;

    /// An empty tree. Returns `None` if there is space for fewer than
    /// [`Self::MIN_NODES`] nodes.
    pub fn new(origin: Vec3<f32>, nodes: &'a mut [Node]) -> Option<Self> {
        // Two perpendicular planes through the light. Without them the plane
        // through a side would also affect the opposite side of the light.
        let node = |parent, children, normal: Vec3<f32>, dist| Node {
            parent,
            children,
            padding: 0,
            plane: [normal[0], normal[1], normal[2], dist],
        };
        let y_split = node(0, [EMPTY; 2], [0.0, 1.0, 0.0], origin[1]);
        let first = [
            node(-1, [1, 2], [1.0, 0.0, 0.0], origin[0]),
            y_split,
            y_split,
        ];
        nodes.get_mut(..Self::MIN_NODES)?.copy_from_slice(&first);
        Some(Self {
            origin,
            nodes,
            len: Self::MIN_NODES,
            ran_out_of_nodes: false,
            occluders: Counts::default(),
            queries: Counts::default(),
        })
    }

    /// Finds which parts of a convex polygon are lit, and passes those to
    /// `lit_fragment`. A polygon can also be a line or a single point.
    ///
    /// Returns `None`, and does nothing, if there are no points or more than
    /// [`MAX_POINTS`].
    pub fn add(
        &mut self,
        points: &[Vec3<f32>],
        purpose: Purpose,
        mut lit_fragment: impl FnMut(&[Vec3<f32>]),
    ) -> Option<Visibility> {
        if points.is_empty() || points.len() > MAX_POINTS {
            return None;
        }
        let visibility = self.add_from(0, points, purpose, &mut lit_fragment);
        let counts = self.counts(purpose);
        if visibility.lit {
            counts.accepted += 1;
        } else {
            counts.rejected += 1;
        }
        Some(visibility)
    }

    fn counts(&mut self, purpose: Purpose) -> &mut Counts {
        match purpose {
            Purpose::Query => &mut self.queries,
            Purpose::Occlude => &mut self.occluders,
        }
    }

    fn child(&self, place: Place) -> i32 {
        self.nodes[place.node].children[place.side]
    }

    /// Handles a polygon somewhere below a node, or crossing it.
    fn add_from(
        &mut self,
        node: usize,
        points: &[Vec3<f32>],
        purpose: Purpose,
        lit_fragment: &mut impl FnMut(&[Vec3<f32>]),
    ) -> Visibility {
        // Nearly all polygons are small. Clearing space for the largest ones at
        // every cut would take longer than all the other work.
        if points.len() <= SMALL {
            self.add_below::<{ 2 * SMALL }>(node, points, purpose, lit_fragment)
        } else {
            self.add_below::<MAX_POINTS>(node, points, purpose, lit_fragment)
        }
    }

    /// Follows the polygon down from a node, and cuts it where it crosses one.
    /// `SPACE` is enough for each point to become two.
    fn add_below<const SPACE: usize>(
        &mut self,
        mut node: usize,
        points: &[Vec3<f32>],
        purpose: Purpose,
        lit_fragment: &mut impl FnMut(&[Vec3<f32>]),
    ) -> Visibility {
        let mut distances = [0.0; SPACE];
        let distances = &mut distances[..points.len()];
        loop {
            let plane = plane_of(&self.nodes[node]);
            let (mut in_front, mut behind) = (false, false);
            for (distance, point) in distances.iter_mut().zip(points) {
                *distance = plane.distance(point);
                in_front |= *distance > EPSILON;
                behind |= *distance < -EPSILON;
            }
            let side = match (in_front, behind) {
                (true, true) => {
                    let (mut front, mut back) =
                        (Fragment::<SPACE>::new(), Fragment::<SPACE>::new());
                    split(points, distances, &mut front, &mut back);
                    let front = self.add_to(node, FRONT, front.points(), purpose, lit_fragment);
                    let back = self.add_to(node, BACK, back.points(), purpose, lit_fragment);
                    return front.or(back);
                }
                (true, false) => FRONT,
                // Hidden from the optimizer to keep this a branch. It would pick
                // the child without one, and then the processor can't start on
                // the next node before the distances to this one are known.
                (false, true) => black_box(BACK),
                // On the plane. An occluder there has been added already, but a
                // query is probably the polygon that made this node.
                (false, false) if purpose == Purpose::Occlude => return Visibility::SHADOWED,
                (false, false) => FRONT,
            };
            match usize::try_from(self.child(Place { node, side })) {
                Ok(child) => node = child,
                Err(_) => return self.add_to(node, side, points, purpose, lit_fragment),
            }
        }
    }

    fn add_to(
        &mut self,
        node: usize,
        side: usize,
        points: &[Vec3<f32>],
        purpose: Purpose,
        lit_fragment: &mut impl FnMut(&[Vec3<f32>]),
    ) -> Visibility {
        let place = Place { node, side };
        if points.is_empty() {
            return Visibility::default();
        }
        match self.child(place) {
            EMPTY => {
                self.counts(purpose).fragments_accepted += 1;
                if purpose == Purpose::Occlude {
                    self.insert(place, points);
                }
                lit_fragment(points);
                Visibility::LIT
            }
            child if child >= 0 => self.add_from(child as usize, points, purpose, lit_fragment),
            _ => {
                self.counts(purpose).fragments_rejected += 1;
                Visibility::SHADOWED
            }
        }
    }

    /// Puts the shadow of a polygon in an empty place.
    fn insert(&mut self, mut place: Place, points: &[Vec3<f32>]) {
        if points.len() < 3 {
            return; // a point or a line has no shadow
        }
        // One node for each side and one for the polygon itself.
        if self.len + points.len() + 1 >= self.nodes.len() {
            self.ran_out_of_nodes = true;
            return;
        }

        let mut previous = points[points.len() - 1];
        for &point in points {
            let side = [previous, point, self.origin];
            previous = point;
            // The polygon was cut by the planes above it, so one of those may
            // already bound this side.
            if self.any_plane_through(place.node, &side) {
                continue;
            }
            // In front of this plane is outside the shadow. The winding order
            // isn't known, so look at where the other points are.
            let mut plane = plane_through(&self.origin, &side[0], &side[1]);
            let distances = points.iter().map(|point| plane.distance(point));
            if distances.into_iter().find(|d| d.abs() > EPSILON) > Some(0.0) {
                plane = flipped(plane);
            }
            place = Place {
                node: self.push(place, plane, EMPTY),
                side: BACK,
            };
        }

        // Finally the polygon itself, facing the light: only what is behind it
        // is in shadow.
        let mut plane = plane_through(&points[0], &points[1], &points[2]);
        if plane.distance(&self.origin) < -EPSILON {
            plane = flipped(plane);
        }
        self.push(place, plane, SHADOW);
    }

    /// Whether all points are on the plane of `node` or a node above it.
    fn any_plane_through(&self, node: usize, points: &[Vec3<f32>; 3]) -> bool {
        let mut next = Some(node);
        while let Some(node) = next.map(|index| &self.nodes[index]) {
            let plane = plane_of(node);
            if points.iter().all(|p| plane.distance(p).abs() < EPSILON) {
                return true;
            }
            next = usize::try_from(node.parent).ok();
        }
        false
    }

    /// Adds a node with empty space in front of it, and returns its index.
    fn push(&mut self, place: Place, plane: Plane<f32>, behind: i32) -> usize {
        let index = self.len;
        let [x, y, z] = plane.normal;
        self.nodes[index] = Node {
            parent: place.node as i32,
            children: [EMPTY, behind],
            padding: 0,
            plane: [x, y, z, plane.dist],
        };
        self.nodes[place.node].children[place.side] = index as i32;
        self.len += 1;
        index
    }
}

fn plane_of(node: &Node) -> Plane<f32> {
    let [x, y, z, dist] = node.plane;
    Plane {
        normal: [x, y, z],
        dist,
    }
}

fn flipped(plane: Plane<f32>) -> Plane<f32> {
    Plane {
        normal: plane.normal.map(|v| -v),
        dist: -plane.dist,
    }
}

fn plane_through(a: &Vec3<f32>, b: &Vec3<f32>, c: &Vec3<f32>) -> Plane<f32> {
    let sub = |p: &Vec3<f32>| core::array::from_fn(|i| p[i] - b[i]);
    let normal = cross(&sub(a), &sub(c));
    let dist = dot(&normal, a);
    let length = dot(&normal, &normal).sqrt();
    // All zero if the points are on a line.
    let scale = if length == 0.0 { length } else { 1.0 / length };
    Plane {
        normal: normal.map(|v| v * scale),
        dist: dist * scale,
    }
}

struct Fragment<const SPACE: usize> {
    points: [Vec3<f32>; SPACE],
    len: usize,
}

impl<const SPACE: usize> Fragment<SPACE> {
    const fn new() -> Self {
        Self {
            points: [[0.0; 3]; SPACE],
            len: 0,
        }
    }

    fn push(&mut self, point: Vec3<f32>) {
        self.points[self.len] = point;
        self.len += 1;
    }

    fn points(&self) -> &[Vec3<f32>] {
        &self.points[..self.len]
    }
}

/// Cuts a polygon by the plane that its points have these distances to.
///
/// Not the same as [`crate::polygon::split`]: that one rounds differently.
fn split<const SPACE: usize>(
    points: &[Vec3<f32>],
    distances: &[f32],
    front: &mut Fragment<SPACE>,
    back: &mut Fragment<SPACE>,
) {
    for (i, (&point, &distance)) in points.iter().zip(distances).enumerate() {
        let next = if i + 1 < points.len() { i + 1 } else { 0 };
        let next_distance = distances[next];
        let is_front = distance > EPSILON;
        let is_back = distance < -EPSILON;
        if !is_back {
            front.push(point);
        }
        if !is_front {
            back.push(point);
        }
        let crosses = is_front && next_distance < -EPSILON || is_back && next_distance > EPSILON;
        // Leave a corner uncut if the remaining points might not fit then.
        let remaining = points.len() - i;
        if crosses && front.len.max(back.len) + remaining < MAX_POINTS {
            let along = distance / (distance - next_distance);
            let before = 1.0 - along;
            let cut =
                core::array::from_fn(|axis| point[axis] * before + along * points[next][axis]);
            front.push(cut);
            back.push(cut);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WALL: [Vec3<f32>; 4] = [
        [10.0, -5.0, -5.0],
        [10.0, 5.0, -5.0],
        [10.0, 5.0, 5.0],
        [10.0, -5.0, 5.0],
    ];

    /// The wall seen from the light, scaled about it.
    fn wall_at(scale: f32) -> [Vec3<f32>; 4] {
        WALL.map(|point| point.map(|v| v * scale))
    }

    #[test]
    fn a_wall_hides_what_is_behind_it() {
        let mut nodes = [Node::default(); 64];
        let mut tree = ShadowTree::new([0.0; 3], &mut nodes).unwrap();
        let mut add = |points: &[Vec3<f32>], purpose| tree.add(points, purpose, |_| ()).unwrap();
        assert_eq!(add(&WALL, Purpose::Occlude), Visibility::LIT);
        assert_eq!(
            add(&[[20.0, 1.0, 1.0]], Purpose::Query),
            Visibility::SHADOWED
        );
        assert_eq!(add(&[[5.0, 1.0, 1.0]], Purpose::Query), Visibility::LIT);
        assert_eq!(add(&[[-20.0, 1.0, 1.0]], Purpose::Query), Visibility::LIT);
        assert!(!add(&wall_at(2.0).map(|p| p.map(|v| v * 0.9)), Purpose::Query).lit);
        // Twice as large as the shadow at that distance.
        let large = WALL.map(|[x, y, z]| [2.0 * x, 4.0 * y, 4.0 * z]);
        let partly = Visibility {
            shadowed: true,
            lit: true,
        };
        assert_eq!(add(&large, Purpose::Query), partly);
        assert_eq!(tree.queries.accepted, 3);
        assert_eq!(tree.queries.rejected, 2);
    }

    #[test]
    fn full_trees_and_bad_polygons_are_left_alone() {
        assert!(ShadowTree::new([0.0; 3], &mut [Node::default(); 2]).is_none());
        let mut nodes = [Node::default(); 6];
        let mut tree = ShadowTree::new([0.0; 3], &mut nodes).unwrap();
        assert_eq!(tree.add(&[], Purpose::Query, |_| ()), None);
        assert_eq!(tree.add(&[[1.0; 3]; 65], Purpose::Query, |_| ()), None);
        tree.add(&WALL, Purpose::Occlude, |_| ());
        assert!(tree.ran_out_of_nodes);
        assert_eq!(tree.len, 3);
    }
}
