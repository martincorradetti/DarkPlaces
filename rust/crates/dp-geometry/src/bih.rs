//! A bounding interval hierarchy: a tree for finding the boxes in a region.
//!
//! Derived from `bih.c` by Ashley Rose Hale (LadyHavoc), who placed it in the
//! public domain. It is based on the boxtree of
//! <http://zach.in.tu-clausthal.de/papers/vrst02.html>.
//!
//! The engine keeps the brushes and triangles of a model in one, for collision
//! and for rendering. C code still walks the nodes, so their layout is fixed.

use crate::polygon::Vec3;

/// How many leafs a node without children can have.
pub const MAX_LEAFS: usize = 8;

/// A box around something, which the caller describes with the other fields.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leaf {
    /// What it is.
    pub kind: i32,
    /// Lower corner.
    pub mins: Vec3<f32>,
    /// Upper corner.
    pub maxs: Vec3<f32>,
    /// Texture of a triangle or brush.
    pub texture: i32,
    /// Surface of a triangle.
    pub surface: i32,
    /// Index of the triangle or brush.
    pub item: i32,
}

impl Leaf {
    /// The box around a triangle, with some space.
    pub fn around(corners: [&Vec3<f32>; 3]) -> Self {
        let edge = |pick: fn(f32, f32) -> f32, more: f32| {
            let [a, b, c] = corners;
            core::array::from_fn(|axis| pick(a[axis], pick(b[axis], c[axis])) + more)
        };
        // Unlike `f32::min`, these take the second one if one of them isn't a number.
        Self {
            mins: edge(|a, b| if a < b { a } else { b }, -1.0),
            maxs: edge(|a, b| if a > b { a } else { b }, 1.0),
            ..Self::default()
        }
    }
}

/// A box around some leafs, and either two children or a list of the leafs.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Node {
    /// The axis that separates the children, or [`Node::LIST`].
    pub kind: i32,
    /// Lower corner.
    pub mins: Vec3<f32>,
    /// Upper corner.
    pub maxs: Vec3<f32>,
    /// A union in C. Read it with [`Node::contents`].
    pub data: [i32; MAX_LEAFS],
}

/// The meaning of [`Node::data`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contents<'a> {
    /// The leafs in this node.
    Leafs(&'a [i32]),
    /// The leafs are in two groups along an axis, which can overlap.
    Split {
        /// 0 to 2 for x to z.
        axis: usize,
        /// The node with the group further along the axis.
        front: i32,
        /// The node with the other group.
        back: i32,
        /// Where the front group begins.
        front_min: f32,
        /// Where the back group ends.
        back_max: f32,
    },
}

impl Node {
    /// The kind of a node with a list of leafs.
    pub const LIST: i32 = 3;

    /// The children or leafs.
    #[inline(always)]
    pub fn contents(&self) -> Contents<'_> {
        let [front, back, front_min, back_max, ..] = self.data;
        match self.kind {
            axis @ 0..=2 => Contents::Split {
                axis: axis as usize,
                front,
                back,
                front_min: f32::from_bits(front_min as u32),
                back_max: f32::from_bits(back_max as u32),
            },
            _ => {
                // Unused places at the end are negative.
                let len = self.data.iter().take_while(|&&leaf| leaf >= 0).count();
                Contents::Leafs(&self.data[..len])
            }
        }
    }
}

/// What [`build`] made.
#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    /// The first one is the root.
    pub nodes: Vec<Node>,
    /// Lower corner of the box around everything.
    pub mins: Vec3<f32>,
    /// Upper corner of the box around everything.
    pub maxs: Vec3<f32>,
    /// False if there are too few nodes. Then the tree isn't usable.
    pub complete: bool,
}

/// Builds the tree with at most `limit` nodes. As many as there are leafs are always enough, except
/// that no leafs need one, too.
pub fn build(leafs: &[Leaf], limit: usize) -> Built {
    let mut order: Vec<i32> = (0..leafs.len() as i32).collect();
    let mut builder = Builder {
        leafs,
        nodes: Vec::new(),
        limit,
        complete: true,
        scratch: vec![0; leafs.len()],
    };
    let (_, [mins, maxs]) = builder.add(&mut order);
    Built {
        nodes: builder.nodes,
        mins,
        maxs,
        complete: builder.complete,
    }
}

struct Builder<'a> {
    leafs: &'a [Leaf],
    nodes: Vec<Node>,
    limit: usize,
    complete: bool,
    scratch: Vec<i32>,
}

impl Builder<'_> {
    /// Adds a node for these leafs, and all nodes below it. Returns its index
    /// and bounds.
    fn add(&mut self, order: &mut [i32]) -> (i32, [Vec3<f32>; 2]) {
        let [mins, maxs] = self.bounds(order);
        let index = self.nodes.len();
        if index == self.limit {
            self.complete = false;
            return (0, [mins, maxs]);
        }
        self.nodes.push(Node::default());

        // Parents have a lower index than their children, so fill in what is
        // known and come back for the rest.
        let mut data = [-1; MAX_LEAFS];
        if order.len() <= MAX_LEAFS {
            data[..order.len()].copy_from_slice(order);
            self.nodes[index] = Node {
                kind: Node::LIST,
                mins,
                maxs,
                data,
            };
            return (index as i32, [mins, maxs]);
        }

        let (axis, middle) = self.partition(order, &mins, &maxs);
        let (front, back) = order.split_at_mut(middle);
        let (front, [front_mins, _]) = self.add(front);
        let (back, [_, back_maxs]) = self.add(back);
        data[0] = front;
        data[1] = back;
        data[2] = front_mins[axis].to_bits() as i32;
        data[3] = back_maxs[axis].to_bits() as i32;
        self.nodes[index] = Node {
            kind: axis as i32,
            mins,
            maxs,
            data,
        };
        (index as i32, [mins, maxs])
    }

    fn bounds(&self, order: &[i32]) -> [Vec3<f32>; 2] {
        let mut leafs = order.iter().map(|&leaf| &self.leafs[leaf as usize]);
        let Some(first) = leafs.next() else {
            return [[0.0; 3]; 2];
        };
        let (mut mins, mut maxs) = (first.mins, first.maxs);
        for leaf in leafs {
            for axis in 0..3 {
                if mins[axis] > leaf.mins[axis] {
                    mins[axis] = leaf.mins[axis];
                }
                if maxs[axis] < leaf.maxs[axis] {
                    maxs[axis] = leaf.maxs[axis];
                }
            }
        }
        [mins, maxs]
    }

    /// Moves the leafs in the front half of the box to the start of the list,
    /// and returns the axis and how many those are.
    fn partition(
        &mut self,
        order: &mut [i32],
        mins: &Vec3<f32>,
        maxs: &Vec3<f32>,
    ) -> (usize, usize) {
        let size: Vec3<f32> = core::array::from_fn(|axis| maxs[axis] - mins[axis]);
        let mut longest = usize::from(size[0] < size[1]);
        if size[longest] < size[2] {
            longest = 2;
        }
        for axis in (longest..longest + 3).map(|axis| axis % 3) {
            let middle = (mins[axis] + maxs[axis]) * 0.5;
            let (mut front, mut back) = (0, 0);
            for i in 0..order.len() {
                let index = order[i];
                let leaf = &self.leafs[index as usize];
                if (leaf.mins[axis] + leaf.maxs[axis]) * 0.5 < middle {
                    self.scratch[back] = index;
                    back += 1;
                } else {
                    order[front] = index;
                    front += 1;
                }
            }
            order[front..].copy_from_slice(&self.scratch[..back]);
            if front > 0 && back > 0 {
                return (axis, front);
            }
        }
        // All leafs are centred on the same point, so any halves will do.
        (0, order.len() - order.len() / 2)
    }
}

/// Passes every leaf that touches a box to `found`, starting from node `root`.
pub fn leafs_in_box<'a>(
    nodes: &[Node],
    leafs: &'a [Leaf],
    mut root: usize,
    [mins, maxs]: [&Vec3<f32>; 2],
    found: &mut impl FnMut(&'a Leaf),
) {
    while let Some(node) = nodes.get(root) {
        // Children come after their parent. In a tree that ran out of nodes
        // they might not, and following those would never end.
        let child = |index: i32| usize::try_from(index).ok().filter(|&index| index > root);
        let next = match node.contents() {
            Contents::Leafs(list) => {
                for leaf in list.iter().filter_map(|&leaf| leafs.get(leaf as usize)) {
                    let outside =
                        |axis: usize| mins[axis] > leaf.maxs[axis] || maxs[axis] < leaf.mins[axis];
                    if !(outside(0) || outside(1) || outside(2)) {
                        found(leaf);
                    }
                }
                None
            }
            Contents::Split {
                axis,
                front,
                back,
                front_min,
                back_max,
            } => {
                let in_front = maxs[axis] > front_min;
                if mins[axis] < back_max {
                    if let (true, Some(front)) = (in_front, child(front)) {
                        leafs_in_box(nodes, leafs, front, [mins, maxs], found);
                    }
                    child(back)
                } else if in_front {
                    child(front)
                } else {
                    None
                }
            }
        };
        match next {
            Some(next) => root = next,
            None => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(count: usize) -> Vec<Leaf> {
        (0..count)
            .map(|i| Leaf {
                mins: [i as f32, 0.0, 0.0],
                maxs: [i as f32 + 0.5, 1.0, 1.0],
                item: i as i32,
                ..Leaf::default()
            })
            .collect()
    }

    fn items(leafs: &[Leaf], space: usize, mins: Vec3<f32>, maxs: Vec3<f32>) -> (Built, Vec<i32>) {
        let built = build(leafs, space);
        let mut items = Vec::new();
        leafs_in_box(&built.nodes, leafs, 0, [&mins, &maxs], &mut |leaf| {
            items.push(leaf.item)
        });
        items.sort_unstable();
        (built, items)
    }

    #[test]
    fn a_box_finds_exactly_the_leafs_it_touches() {
        let leafs = row(100);
        let (built, found) = items(&leafs, 100, [10.7, 0.2, 0.2], [20.0, 0.3, 0.3]);
        assert!(built.complete);
        assert_eq!((built.mins, built.maxs), ([0.0; 3], [99.5, 1.0, 1.0]));
        assert_eq!(found, (11..=20).collect::<Vec<_>>());
        let (_, found) = items(&leafs, 100, [10.6, 0.2, 0.2], [10.9, 0.3, 0.3]);
        assert_eq!(found, []);
    }

    #[test]
    fn identical_and_missing_leafs_still_make_a_tree() {
        let (built, found) = items(&[row(1)[0]; 50], 50, [0.0; 3], [1.0; 3]);
        assert!(built.complete);
        assert_eq!(found.len(), 50);
        let (built, found) = items(&[], 1, [0.0; 3], [1.0; 3]);
        assert_eq!(
            (built.nodes.len(), built.complete, found.len()),
            (1, true, 0)
        );
    }

    #[test]
    fn running_out_of_nodes_is_reported_and_searches_still_end() {
        let (built, _) = items(&row(100), 3, [0.0; 3], [100.0; 3]);
        assert!(!built.complete);
        assert_eq!(built.nodes.len(), 3);
    }
}
