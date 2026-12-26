//! The tree of planes that divides a map into convex rooms, its leafs, and how to find
//! places in it.

use core::ops::ControlFlow;

use dp_math::plane::Plane;
use dp_math::vector::{Vec3, cross, dot, normalize_once};

use crate::tree::{SPACE, Stack};

/// A place in the tree.
#[derive(Clone, Copy, Debug)]
pub enum Place<'a, N, L> {
    /// Space divided by a plane, into what is in front of it and behind it.
    Split(&'a Plane, [N; 2]),
    /// A room, or something solid.
    Leaf(L),
    /// Not a part of the map.
    Nothing,
}

/// A map that is divided like this.
pub trait Map {
    /// Refers to a place in the tree.
    type Node: Copy;
    /// Refers to a leaf.
    type Leaf: Copy;

    /// What is at a place in the tree.
    fn place(&self, node: Self::Node) -> Place<'_, Self::Node, Self::Leaf>;
}

/// How far a point is along the normal of a plane.
#[inline(always)]
fn along(plane: &Plane, point: &Vec3) -> f32 {
    match point.get(plane.axis as usize) {
        Some(&x) => x,
        None => dot(*point, plane.normal),
    }
}

/// The leaf that a point is in.
#[inline]
pub fn leaf_at<M: Map>(map: &M, mut node: M::Node, point: Vec3) -> Option<M::Leaf> {
    loop {
        match map.place(node) {
            Place::Split(plane, children) => {
                node = children[usize::from(along(plane, &point) < plane.dist)];
            }
            Place::Leaf(leaf) => return Some(leaf),
            Place::Nothing => return None,
        }
    }
}

/// How many planes a line down can meet inside of each other. No real map comes near this.
const MAX_DEPTH: u32 = 4096;
/// How many it can meet at all.
const MAX_STEPS: u32 = 1 << 20;

/// Goes straight down through a map, from one height to another, until `visit` returns true for a
/// node with a plane on the way and the height there. Returns whether that happened.
pub fn fall<M: Map>(
    map: &M,
    node: M::Node,
    [x, y]: [f32; 2],
    (from, to): (f32, f32),
    visit: &mut impl FnMut(M::Node, f32) -> bool,
) -> bool {
    fall_through(map, node, [x, y], (from, to), visit, 0, &mut { MAX_STEPS })
}

fn fall_through<M: Map>(
    map: &M,
    mut node: M::Node,
    [x, y]: [f32; 2],
    (mut from, to): (f32, f32),
    visit: &mut impl FnMut(M::Node, f32) -> bool,
    mut depth: u32,
    left: &mut u32,
) -> bool {
    while let Place::Split(plane, children) = map.place(node) {
        // How far the ends are along the normal.
        let (start, end) = match plane.axis {
            0 => (x, x),
            1 => (y, y),
            2 => (from, to),
            _ => {
                let [a, b, c] = plane.normal;
                let flat = x * a + y * b;
                (flat + from * c, flat + to * c)
            }
        };
        let near = usize::from(start < plane.dist);
        if usize::from(end < plane.dist) == near {
            node = children[near];
            continue;
        }
        if depth >= MAX_DEPTH || *left == 0 {
            return false;
        }
        *left -= 1;
        depth += 1;
        let height = if plane.axis == 2 {
            plane.dist
        } else {
            from + (to - from) * (start - plane.dist) / (start - end)
        };
        let part = (from, height);
        if fall_through(map, children[near], [x, y], part, visit, depth, left)
            || visit(node, height)
        {
            return true;
        }
        (node, from) = (children[1 - near], height);
    }
    false
}

/// Passes each leaf that a box touches to `visit`, which can end the search. What is behind
/// a plane comes first. Without enough space for the nodes that wait for their turn, some
/// are left out.
///
/// Returns whether `visit` ended it, or `None` if the box isn't one, because its corners
/// aren't numbers.
#[inline]
pub fn leafs_in_box<M: Map>(
    map: &M,
    mut node: M::Node,
    (mins, maxs): (Vec3, Vec3),
    stack: &mut impl Stack<M::Node>,
    mut visit: impl FnMut(M::Leaf) -> ControlFlow<()>,
) -> Option<bool> {
    loop {
        match map.place(node) {
            Place::Split(plane, [front, back]) => {
                node = match plane.box_sides(mins, maxs) {
                    0 => return None,
                    1 => front,
                    2 => back,
                    _ => {
                        if stack.len() < SPACE {
                            stack.push(front);
                        }
                        back
                    }
                };
                continue;
            }
            Place::Leaf(leaf) => {
                if visit(leaf).is_break() {
                    return Some(true);
                }
            }
            Place::Nothing => {}
        }
        match stack.pop() {
            Some(next) => node = next,
            None => return Some(false),
        }
    }
}

/// Passes each leaf near a point to `visit`.
pub fn leafs_near<M: Map>(
    map: &M,
    mut node: M::Node,
    point: Vec3,
    radius: f32,
    visit: &mut impl FnMut(M::Leaf),
) {
    loop {
        match map.place(node) {
            Place::Split(plane, [front, back]) => {
                let distance = along(plane, &point) - plane.dist;
                node = if distance > radius {
                    front
                } else if distance < -radius {
                    back
                } else {
                    leafs_near(map, front, point, radius, visit);
                    back
                };
            }
            Place::Leaf(leaf) => return visit(leaf),
            Place::Nothing => return,
        }
    }
}

/// What a line goes through.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sight {
    /// Only open space.
    Open,
    /// It starts in something solid.
    Solid,
    /// It goes from open space into something solid here.
    Blocked([f64; 3]),
}

/// Looks along a line. `is_solid` tells which leafs block the view.
pub fn look<M: Map>(
    map: &M,
    node: M::Node,
    start: [f64; 3],
    end: [f64; 3],
    is_solid: &impl Fn(M::Leaf) -> bool,
) -> Sight {
    let mut place = end;
    match find_solid(map, node, &start, &end, is_solid, &mut place) {
        Found::Open => Sight::Open,
        Found::Solid => Sight::Solid,
        Found::Blocked => Sight::Blocked(place),
    }
}

/// The same as [`Sight`], but the place is somewhere else, because returning it from each
/// node takes too long.
#[derive(Clone, Copy, PartialEq)]
enum Found {
    Open,
    Solid,
    Blocked,
}

fn find_solid<M: Map>(
    map: &M,
    mut node: M::Node,
    start: &[f64; 3],
    end: &[f64; 3],
    is_solid: &impl Fn(M::Leaf) -> bool,
    blocked: &mut [f64; 3],
) -> Found {
    loop {
        let (plane, [front, back]) = match map.place(node) {
            Place::Split(plane, children) => (plane, children),
            Place::Leaf(leaf) if is_solid(leaf) => return Found::Solid,
            Place::Leaf(_) | Place::Nothing => return Found::Open,
        };
        let distance = |point: &[f64; 3]| {
            let along = match point.get(plane.axis as usize) {
                Some(&x) => x,
                None => {
                    let [x, y, z] = plane.normal.map(f64::from);
                    x * point[0] + y * point[1] + z * point[2]
                }
            };
            along - f64::from(plane.dist)
        };
        let (from, to) = (distance(start), distance(end));
        let (near, far) = if from < 0.0 {
            if to < 0.0 {
                node = back;
                continue;
            }
            (back, front)
        } else {
            if to >= 0.0 {
                node = front;
                continue;
            }
            (front, back)
        };
        let part = from / (from - to);
        let middle = core::array::from_fn(|i| start[i] + part * (end[i] - start[i]));
        let found = find_solid(map, near, start, &middle, is_solid, blocked);
        if found != Found::Open {
            return found;
        }
        let found = find_solid(map, far, &middle, end, is_solid, blocked);
        if found != Found::Solid {
            return found;
        }
        *blocked = middle;
        return Found::Blocked;
    }
}

/// Finds the triangle that is closest to the center of a ball, and how to move the ball so
/// that it only touches this one.
#[derive(Clone, Copy, Debug)]
pub struct Closest {
    center: Vec3,
    radius: f32,
    distance: f32,
    way: Vec3,
}

impl Closest {
    /// Nothing is closer than the radius yet.
    pub fn new(center: Vec3, radius: f32) -> Self {
        Self {
            center,
            radius,
            distance: radius,
            way: [0.0; 3],
        }
    }

    /// The way out, if something is in the ball.
    pub fn way(&self) -> Option<Vec3> {
        (self.distance < self.radius).then_some(self.way)
    }

    /// Takes this way away from a point, if it is shorter.
    fn point(&mut self, way: Vec3) {
        let distance = dot(way, way).sqrt();
        if self.distance > distance {
            self.distance = distance;
            self.way = way.map(|x| x * (self.radius / distance));
        }
    }

    /// Looks at a triangle.
    pub fn triangle(&mut self, corners: [&Vec3; 3]) {
        let sub = |a: &Vec3, b: &Vec3| -> Vec3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] };
        let [a, b, c] = corners;
        let edges = [sub(b, a), sub(c, b)];
        let normal = cross(edges[1], edges[0]);
        if normal == [0.0; 3] {
            return;
        }
        let normal = normalize_once(normal);
        let center = self.center;
        let height = dot(center, normal) - dot(*a, normal);
        // Not a number is too far away.
        if !(height <= self.distance && height >= -self.distance) {
            return;
        }
        let edges = [edges[0], edges[1], sub(a, c)].map(normalize_once);
        let inside = (0..3).all(|i| {
            let out = cross(normal, edges[i]);
            dot(center, out) < dot(*corners[i], out)
        });
        if inside {
            // Always to the front, also if the center is behind it.
            let distance = height.abs();
            if self.distance > distance {
                self.distance = distance;
                self.way = normal.map(|x| x * (self.radius - height));
            }
            return;
        }
        let mut i = 0;
        while i < 3 {
            let edge = edges[i];
            let along = dot(center, edge);
            // As in C, all three edges are compared with the corners of the first one, and
            // the place on the edge isn't relative to the center.
            if along >= dot(*a, edge) && along <= dot(*b, edge) {
                self.point(core::array::from_fn(|i| center[i] + -along * edge[i]));
                i += 1;
            } else {
                self.point(sub(&center, corners[i]));
            }
            i += 1;
        }
    }
}

/// Finds the leafs with triangles that a ball could touch. It gets smaller on the way,
/// because `visit` looks at these triangles.
pub fn leafs_around<M: Map>(
    map: &M,
    node: M::Node,
    closest: &mut Closest,
    visit: &mut impl FnMut(M::Leaf, &mut Closest),
) {
    match map.place(node) {
        Place::Split(plane, [front, back]) => {
            let distance = along(plane, &closest.center) - plane.dist;
            if distance >= -closest.distance {
                leafs_around(map, front, closest, visit);
            }
            if distance <= closest.distance {
                leafs_around(map, back, closest, visit);
            }
        }
        Place::Leaf(leaf) => visit(leaf, closest),
        Place::Nothing => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rooms along the x axis, 10 units wide. Every third one is solid.
    struct Rooms(Vec<Plane>);

    impl Rooms {
        fn new(count: usize) -> Self {
            Self(
                (1..count)
                    .map(|i| {
                        let mut plane = Plane {
                            normal: [1.0, 0.0, 0.0],
                            dist: i as f32 * 10.0,
                            ..Default::default()
                        };
                        plane.classify();
                        plane
                    })
                    .collect(),
            )
        }
    }

    impl Map for Rooms {
        type Node = (usize, usize);
        type Leaf = usize;

        fn place(&self, (first, count): (usize, usize)) -> Place<'_, (usize, usize), usize> {
            if count == 1 {
                return Place::Leaf(first);
            }
            let half = count / 2;
            Place::Split(
                &self.0[first + half - 1],
                [(first + half, count - half), (first, half)],
            )
        }
    }

    #[test]
    fn rooms_are_found() {
        let (rooms, all) = (Rooms::new(9), (0, 9));
        assert_eq!(leaf_at(&rooms, all, [35.0, 0.0, 0.0]), Some(3));
        let mut found = Vec::new();
        let area = ([25.0, -1.0, -1.0], [51.0, 1.0, 1.0]);
        let ended = leafs_in_box(&rooms, all, area, &mut Vec::new(), |leaf| {
            found.push(leaf);
            ControlFlow::Continue(())
        });
        assert_eq!((ended, found), (Some(false), vec![2, 3, 4, 5]));
        let area = ([f32::NAN; 3], [f32::NAN; 3]);
        let ended = leafs_in_box(&rooms, all, area, &mut Vec::new(), |_| {
            ControlFlow::Continue(())
        });
        assert_eq!(ended, None);
        let mut found = Vec::new();
        leafs_near(&rooms, all, [35.0, 0.0, 0.0], 6.0, &mut |leaf| {
            found.push(leaf);
        });
        found.sort_unstable();
        assert_eq!(found, [2, 3, 4]);
    }

    #[test]
    fn solid_rooms_block_the_view() {
        let (rooms, all) = (Rooms::new(9), (0, 9));
        let look = |from: f64, to: f64| {
            let point = |x| [x, 1.0, 2.0];
            look(&rooms, all, point(from), point(to), &|leaf| leaf % 3 == 2)
        };
        assert_eq!(look(5.0, 15.0), Sight::Open);
        assert_eq!(look(5.0, 45.0), Sight::Blocked([20.0, 1.0, 2.0]));
        assert_eq!(look(21.0, 22.0), Sight::Solid);
        // Out of something solid.
        assert_eq!(look(25.0, 45.0), Sight::Solid);
    }

    #[test]
    fn balls_are_moved_out_of_floors() {
        let floor = [[0.0, 0.0, 0.0], [0.0, 100.0, 0.0], [100.0, 0.0, 0.0]];
        let mut closest = Closest::new([20.0, 20.0, 5.0], 8.0);
        closest.triangle(floor.each_ref());
        assert_eq!(closest.way(), Some([0.0, 0.0, 3.0]));
        let mut closest = Closest::new([20.0, 20.0, -5.0], 8.0);
        closest.triangle(floor.each_ref());
        assert_eq!(closest.way(), Some([0.0, 0.0, 13.0]));
        let mut closest = Closest::new([20.0, 20.0, 9.0], 8.0);
        closest.triangle(floor.each_ref());
        assert_eq!(closest.way(), None);
    }
}
