//! Finds the brushes and triangles that something can run into, with the tree that a
//! model has for them (`dp_geometry::bih`).
//!
//! The order in which they are found matters, because the first of two that are equally
//! close wins.

use dp_geometry::bih::{Contents, Leaf, Node};
use dp_math::vector::Vec3;

use crate::brush::boxes_touch;

/// How many nodes there is space for. If there isn't enough for both children of a node,
/// neither is looked at.
pub const SPACE: usize = 1024;

/// The nodes that wait for their turn. This is a trait, because the space for them is
/// large, and most of it is never used. So whoever has it shouldn't fill it first.
pub trait Stack<T> {
    /// How many there are.
    fn len(&self) -> usize;
    /// Whether there are none.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Adds one. There are never more than [`SPACE`].
    fn push(&mut self, value: T);
    /// Takes the last one.
    fn pop(&mut self) -> Option<T>;
}

/// The tree of a model.
#[derive(Clone, Copy, Debug)]
pub struct Tree<'a> {
    /// All nodes.
    pub nodes: &'a [Node],
    /// What it is for.
    pub leafs: &'a [Leaf],
    /// The node at the top.
    pub root: i32,
}

impl<'a> Tree<'a> {
    #[inline(always)]
    fn node(&self, index: i32) -> Option<&'a Node> {
        self.nodes.get(index as usize)
    }

    /// Passes each leaf of a list that touches a box to `found`.
    #[inline(always)]
    fn touching(&self, list: &[i32], area: (Vec3, Vec3), found: &mut impl FnMut(&'a Leaf)) {
        for &leaf in list {
            if let Some(leaf) = self.leafs.get(leaf as usize) {
                if boxes_touch(area, (leaf.mins, leaf.maxs)) {
                    found(leaf);
                }
            }
        }
    }

    /// Finds everything whose box a point is in.
    #[inline]
    pub fn at_point(
        &self,
        point: Vec3,
        stack: &mut impl Stack<i32>,
        mut found: impl FnMut(&'a Leaf),
    ) {
        let area = (point, point);
        stack.push(self.root);
        while let Some(index) = stack.pop() {
            let Some(node) = self.node(index) else {
                continue;
            };
            if !boxes_touch(area, (node.mins, node.maxs)) {
                continue;
            }
            match node.contents() {
                Contents::Split {
                    axis,
                    front,
                    back,
                    front_min,
                    back_max,
                } => {
                    if stack.len() > SPACE - 2 {
                        continue;
                    }
                    if point[axis] >= front_min {
                        stack.push(front);
                    }
                    if point[axis] <= back_max {
                        stack.push(back);
                    }
                }
                Contents::Leafs(list) => self.touching(list, area, &mut found),
            }
        }
    }

    /// Finds everything whose box is near a movement, as far as this is easy to tell.
    /// `everything` turns that off, except that leafs still have to be near.
    #[inline]
    pub fn near<S: Shape>(
        &self,
        way: Way,
        shape: &S,
        everything: bool,
        stack: &mut impl Stack<(i32, Way)>,
        mut found: impl FnMut(&'a Leaf),
    ) {
        // The next node is only passed on, because writing it down first costs much more.
        let mut next = Some((self.root, way));
        while let Some((index, way)) = next.take().or_else(|| stack.pop()) {
            let Some(node) = self.node(index) else {
                continue;
            };
            if !boxes_touch(way.bounds(shape), (node.mins, node.maxs)) && !everything {
                continue;
            }
            match node.contents() {
                Contents::Split {
                    axis,
                    front,
                    back,
                    front_min,
                    back_max,
                } => {
                    if stack.len() > SPACE - 2 {
                        continue;
                    }
                    let (start, end) = (way.start[axis], way.end[axis]);
                    let scale = 1.0 / (end - start);
                    let (back_max, front_min) = (
                        shape.grow_max(back_max, axis),
                        shape.grow_min(front_min, axis),
                    );
                    // How far both ends are inside of each child.
                    let in_back = [back_max - start, back_max - end];
                    let in_front = [start - front_min, end - front_min];
                    next = way
                        .inside(in_back, in_back[0] * scale, everything)
                        .map(|part| (back, part));
                    if let Some(part) = way.inside(in_front, -in_front[0] * scale, everything) {
                        // The one in front comes first.
                        if let Some(back) = next.replace((front, part)) {
                            stack.push(back);
                        }
                    }
                }
                Contents::Leafs(list) => {
                    let mins = std::array::from_fn(|i| shape.grow_min(node.mins[i], i));
                    let maxs = std::array::from_fn(|i| shape.grow_max(node.maxs[i], i));
                    if let Some(part) = way.clipped(mins, maxs) {
                        self.touching(list, part.bounds(shape), &mut found);
                    }
                }
            }
        }
    }
}

/// How far something reaches around the point that moves.
pub trait Shape {
    /// The lowest place that it reaches if the point is no lower than `x`.
    fn reach_min(&self, x: f32, axis: usize) -> f32;
    /// The highest place that it reaches if the point is no higher than `x`.
    fn reach_max(&self, x: f32, axis: usize) -> f32;
    /// Where the point is if it touches something that begins at `x` from below.
    fn grow_min(&self, x: f32, axis: usize) -> f32;
    /// Where the point is if it touches something that ends at `x` from above.
    fn grow_max(&self, x: f32, axis: usize) -> f32;
}

/// Only the point itself.
#[derive(Clone, Copy, Debug)]
pub struct Point;

impl Shape for Point {
    #[inline(always)]
    fn reach_min(&self, x: f32, _: usize) -> f32 {
        x
    }
    #[inline(always)]
    fn reach_max(&self, x: f32, _: usize) -> f32 {
        x
    }
    #[inline(always)]
    fn grow_min(&self, x: f32, _: usize) -> f32 {
        x
    }
    #[inline(always)]
    fn grow_max(&self, x: f32, _: usize) -> f32 {
        x
    }
}

/// A box around the point.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    /// Its lowest corner, seen from the point.
    pub mins: Vec3,
    /// Its highest corner.
    pub maxs: Vec3,
}

impl Shape for Around {
    #[inline(always)]
    fn reach_min(&self, x: f32, axis: usize) -> f32 {
        x + self.mins[axis]
    }
    #[inline(always)]
    fn reach_max(&self, x: f32, axis: usize) -> f32 {
        x + self.maxs[axis]
    }
    #[inline(always)]
    fn grow_min(&self, x: f32, axis: usize) -> f32 {
        x - self.maxs[axis]
    }
    #[inline(always)]
    fn grow_max(&self, x: f32, axis: usize) -> f32 {
        x - self.mins[axis]
    }
}

/// A movement in a straight line, or a part of it.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    /// Where it starts.
    pub start: Vec3,
    /// Where it ends.
    pub end: Vec3,
}

impl Way {
    #[inline(always)]
    fn at(&self, fraction: f32) -> Vec3 {
        std::array::from_fn(|i| self.start[i] + fraction * (self.end[i] - self.start[i]))
    }

    /// The box around everything that the shape touches on the way, and a bit more.
    #[inline(always)]
    fn bounds(&self, shape: &impl Shape) -> (Vec3, Vec3) {
        let (a, b) = (&self.start, &self.end);
        (
            std::array::from_fn(|i| {
                shape.reach_min(if a[i] < b[i] { a[i] } else { b[i] }, i) - 1.0
            }),
            std::array::from_fn(|i| {
                shape.reach_max(if a[i] > b[i] { a[i] } else { b[i] }, i) + 1.0
            }),
        )
    }

    /// The part on one side of a plane, or `None` if there is none. `depths` says how far
    /// the start and the end are on that side, and `crossing` where it goes through.
    #[inline(always)]
    fn inside(&self, depths: [f32; 2], crossing: f32, everything: bool) -> Option<Self> {
        let [starts_outside, ends_outside] = depths.map(|depth| depth < 0.0);
        if everything {
            return Some(*self);
        }
        match (starts_outside, ends_outside) {
            (false, false) => Some(*self),
            (true, false) => Some(Self {
                start: self.at(crossing),
                end: self.end,
            }),
            (false, true) => Some(Self {
                start: self.start,
                end: self.at(crossing),
            }),
            (true, true) => None,
        }
    }

    /// The part in a box.
    #[inline(always)]
    fn clipped(mut self, mins: Vec3, maxs: Vec3) -> Option<Self> {
        for axis in 0..3 {
            let depths = [self.start, self.end].map(|point| point[axis] - mins[axis]);
            self = self.inside(depths, depths[0] / (depths[0] - depths[1]), false)?;
            let depths = [self.start, self.end].map(|point| maxs[axis] - point[axis]);
            self = self.inside(depths, depths[0] / (depths[0] - depths[1]), false)?;
        }
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dp_geometry::bih::build;

    impl<T> Stack<T> for Vec<T> {
        fn len(&self) -> usize {
            self.len()
        }
        fn push(&mut self, value: T) {
            self.push(value);
        }
        fn pop(&mut self) -> Option<T> {
            self.pop()
        }
    }

    /// Boxes of size 1 along the x axis, with gaps of the same size.
    fn row(count: usize) -> (Vec<Leaf>, Vec<Node>) {
        let leafs: Vec<_> = (0..count)
            .map(|i| Leaf {
                mins: [i as f32 * 2.0, 0.0, 0.0],
                maxs: [i as f32 * 2.0 + 1.0, 1.0, 1.0],
                item: i as i32,
                ..Leaf::default()
            })
            .collect();
        let mut nodes = vec![Node::default(); count];
        let (mut order, mut scratch) = (vec![0; count], vec![0; count]);
        let built = build(&leafs, &mut nodes, &mut order, &mut scratch);
        nodes.truncate(built.nodes);
        (leafs, nodes)
    }

    #[test]
    fn a_point_finds_the_box_it_is_in() {
        let (leafs, nodes) = row(100);
        let tree = Tree {
            nodes: &nodes,
            leafs: &leafs,
            root: 0,
        };
        let find = |point| {
            let mut found = Vec::new();
            tree.at_point(point, &mut Vec::new(), |leaf| found.push(leaf.item));
            found
        };
        assert_eq!(find([40.5, 0.5, 0.5]), [20]);
        assert_eq!(find([41.5, 0.5, 0.5]), []);
        assert_eq!(find([40.5, 1.5, 0.5]), []);
        // The borders belong to the box.
        for i in 0..100 {
            let x = i as f32 * 2.0;
            assert_eq!(find([x, 0.0, 0.0]), [i]);
            assert_eq!(find([x + 1.0, 1.0, 1.0]), [i]);
        }
    }

    #[test]
    fn a_movement_finds_what_is_near_it() {
        let (leafs, nodes) = row(100);
        let tree = Tree {
            nodes: &nodes,
            leafs: &leafs,
            root: 0,
        };
        let way = Way {
            start: [40.5, 0.5, 9.0],
            end: [40.5, 0.5, -9.0],
        };
        let find = |shape: Around, everything| {
            let mut found = Vec::new();
            tree.near(way, &shape, everything, &mut Vec::new(), |leaf| {
                found.push(leaf.item);
            });
            found.sort_unstable();
            found
        };
        let size = |x: f32| Around {
            mins: [-x; 3],
            maxs: [x; 3],
        };
        assert_eq!(find(size(0.0), false), [20]);
        assert_eq!(find(size(3.0), false), [18, 19, 20, 21, 22]);
        let mut found = Vec::new();
        tree.near(way, &Point, false, &mut Vec::new(), |leaf| {
            found.push(leaf.item);
        });
        assert_eq!(found, [20]);
    }
}
