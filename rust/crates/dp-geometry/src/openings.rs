//! Finds the openings between the rooms of a map, which its file doesn't contain.
//!
//! A tree of planes divides the map into its leafs. For each plane there is one polygon, which the
//! planes above it cut. On its way down to the leafs, each polygon is split by all planes that it
//! crosses, so that in the end there is one between each two leafs that touch.

use crate::polygon::{Plane, Vec3, clip, split};
use crate::portals::Bounds;

/// The most points of a polygon. Others are dropped.
const MAX_POINTS: usize = 64;
/// Points this close to a plane count as on it.
const EPSILON: f64 = 1.0 / 32.0;
/// How far a polygon goes before it is cut.
const SIZE: f64 = 1024.0 * 1024.0 * 1024.0;

/// A place in the tree, by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Space that a plane divides.
    Node(usize),
    /// A room.
    Leaf(usize),
}

/// Space that a plane divides.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    /// The plane.
    pub plane: Plane<f32>,
    /// What is in front of it, and what is behind it.
    pub children: [Place; 2],
}

/// A polygon between two places.
#[derive(Clone, Debug)]
struct Polygon {
    plane: Plane<f32>,
    places: [Place; 2],
    points: Vec<Vec3<f64>>,
}

/// An opening between two leafs.
#[derive(Clone, Copy, Debug)]
pub struct Opening<'a> {
    /// The plane it is on.
    pub plane: Plane<f32>,
    /// The leaf in front of the plane, and the one behind it.
    pub leafs: [usize; 2],
    /// Its corners, at least three.
    pub points: &'a [Vec3<f64>],
}

/// All openings of a map.
#[derive(Debug)]
pub struct Openings<'a> {
    nodes: &'a [Node],
    /// The nodes that were visited, each before its children.
    order: Vec<usize>,
    polygons: Vec<Polygon>,
    /// Which polygons each node and each leaf has, the newest at the end.
    of_nodes: Vec<Vec<usize>>,
    of_leafs: Vec<Vec<usize>>,
}

impl<'a> Openings<'a> {
    /// Finds the openings below a node. `warn` gets warnings, and an error ends the game.
    pub fn find(
        nodes: &'a [Node],
        leaf_count: usize,
        root: usize,
        mut warn: impl FnMut(&'static str),
    ) -> Result<Self, &'static str> {
        let mut this = Self {
            nodes,
            order: Vec::new(),
            polygons: Vec::new(),
            of_nodes: vec![Vec::new(); nodes.len()],
            of_leafs: vec![Vec::new(); leaf_count],
        };
        let mut visited = vec![false; nodes.len()];
        let mut waiting = vec![Place::Node(root)];
        while let Some(place) = waiting.pop() {
            let Place::Node(number) = place else {
                continue;
            };
            let (Some(node), Some(false)) = (nodes.get(number), visited.get(number)) else {
                return Err("corrupt node hierarchy");
            };
            visited[number] = true;
            this.order.push(number);
            this.divide(number, node, &mut warn)?;
            waiting.extend([node.children[1], node.children[0]]);
        }
        Ok(this)
    }

    fn of(&mut self, place: Place) -> Option<&mut Vec<usize>> {
        match place {
            Place::Node(number) => self.of_nodes.get_mut(number),
            Place::Leaf(number) => self.of_leafs.get_mut(number),
        }
    }

    /// Puts a polygon between two places. They can be the same, because all solid space is one leaf.
    fn connect(&mut self, polygon: usize, places: [Place; 2]) -> Result<(), &'static str> {
        self.polygons[polygon].places = places;
        for (i, place) in places.into_iter().enumerate() {
            if i == 0 || places[0] != place {
                self.of(place)
                    .ok_or("corrupt node hierarchy")?
                    .push(polygon);
            }
        }
        Ok(())
    }

    /// Makes the polygon for a node, and moves the polygons that the node has to its children.
    fn divide(
        &mut self,
        number: usize,
        node: &Node,
        warn: &mut impl FnMut(&'static str),
    ) -> Result<(), &'static str> {
        let [front, back] = node.children;
        if front == back {
            return Err("corrupt node hierarchy");
        }
        let polygons = core::mem::take(&mut self.of_nodes[number]);
        let points = self.cut(number, node, &polygons)?;
        if points.len() < 3 {
            warn("new portal was clipped away");
        } else if points.len() >= MAX_POINTS {
            warn("new portal has too many points");
        }
        let is_valid = (3..MAX_POINTS).contains(&points.len());
        self.polygons.push(Polygon {
            plane: node.plane,
            places: [front, back],
            points: if is_valid { points } else { Vec::new() },
        });
        self.connect(self.polygons.len() - 1, [front, back])?;

        let plane = wide(node.plane);
        for index in polygons.into_iter().rev() {
            let polygon = &mut self.polygons[index];
            let [first, second] = polygon.places;
            if first == second {
                return Err("portal has same node on both sides(2)");
            }
            // Those without points stay where they are.
            if polygon.points.is_empty() {
                continue;
            }
            let is_first = first == Place::Node(number);
            let (mut in_front, mut behind) = (Vec::new(), Vec::new());
            let counts = split(
                &polygon.points,
                &plane,
                EPSILON,
                |i, point| store(&mut in_front, i, point),
                |i, point| store(&mut behind, i, point),
            );
            let other = if is_first { second } else { first };
            if let Some(list) = self.of(other) {
                if let Some(at) = list.iter().rposition(|&i| i == index) {
                    list.remove(at);
                }
            }
            let between = |child| {
                if is_first {
                    [child, other]
                } else {
                    [other, child]
                }
            };
            if counts.front == 0 {
                self.connect(index, between(back))?;
            } else if counts.back == 0 {
                self.connect(index, between(front))?;
            } else {
                self.polygons[index].points = in_front;
                self.polygons.push(Polygon {
                    plane: self.polygons[index].plane,
                    places: between(back),
                    points: behind,
                });
                self.connect(index, between(front))?;
                self.connect(self.polygons.len() - 1, between(back))?;
            }
        }
        Ok(())
    }

    /// The plane of a node, cut by the polygons around its space.
    fn cut(
        &self,
        number: usize,
        node: &Node,
        polygons: &[usize],
    ) -> Result<Vec<Vec3<f64>>, &'static str> {
        let mut points = wide(node.plane).quad(SIZE).to_vec();
        for &index in polygons.iter().rev() {
            let Polygon { plane, places, .. } = self.polygons[index];
            if places[0] == places[1] {
                return Err("portal has same node on both sides(1)");
            }
            let inside = if places[0] == Place::Node(number) {
                plane
            } else {
                plane.flipped()
            };
            let mut left = Vec::new();
            let store = |i, point| store(&mut left, i, point);
            clip(&points, &wide(inside), EPSILON, store);
            points = left;
            if points.is_empty() || points.len() >= MAX_POINTS {
                break;
            }
        }
        Ok(points)
    }

    /// The polygons that are left between two different leafs, in the order in which they were made.
    pub fn iter(&self) -> impl Iterator<Item = Opening<'_>> {
        self.polygons.iter().filter_map(|polygon| {
            let [Place::Leaf(front), Place::Leaf(back)] = polygon.places else {
                return None;
            };
            (polygon.points.len() >= 3 && front != back).then_some(Opening {
                plane: polygon.plane,
                leafs: [front, back],
                points: &polygon.points,
            })
        })
    }

    /// Calculates boxes around all leafs from their openings, and around the nodes from those.
    pub fn set_bounds(&self, nodes: &mut [Bounds], leafs: &mut [Bounds]) {
        leafs.fill(Bounds {
            mins: [2_000_000_000.0; 3],
            maxs: [-2_000_000_000.0; 3],
        });
        for opening in self.iter() {
            for leaf in opening.leafs {
                for (axis, x) in opening
                    .points
                    .iter()
                    .flat_map(|p| p.iter().copied().enumerate())
                {
                    let Bounds { mins, maxs } = &mut leafs[leaf];
                    if f64::from(mins[axis]) > x {
                        mins[axis] = x as f32;
                    }
                    if f64::from(maxs[axis]) < x {
                        maxs[axis] = x as f32;
                    }
                }
            }
        }
        // Children come after their nodes, so they are complete here.
        for &number in self.order.iter().rev() {
            let [a, b] = self.nodes[number].children.map(|child| match child {
                Place::Node(number) => nodes[number],
                Place::Leaf(number) => leafs[number],
            });
            nodes[number] = a.union(&b);
        }
    }
}

/// Keeps a point of a polygon, unless it has too many.
fn store(points: &mut Vec<Vec3<f64>>, i: usize, point: Vec3<f64>) {
    if i < MAX_POINTS {
        points.push(point);
    }
}

fn wide(plane: Plane<f32>) -> Plane<f64> {
    Plane {
        normal: plane.normal.map(f64::from),
        dist: f64::from(plane.dist),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(axis: usize, dist: f32, children: [Place; 2]) -> Node {
        let normal = core::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
        let plane = Plane { normal, dist };
        Node { plane, children }
    }

    /// A box from 0 to 10, divided in the middle of its first axis. Leaf 0 is what is around it.
    fn two_rooms() -> Vec<Node> {
        let mut nodes = Vec::new();
        for axis in 0..3 {
            for (dist, is_far) in [(0.0, false), (10.0, true)] {
                let next = Place::Node(nodes.len() + 1);
                let solid = Place::Leaf(0);
                let children = if is_far { [solid, next] } else { [next, solid] };
                nodes.push(node(axis, dist, children));
            }
        }
        nodes.push(node(0, 5.0, [Place::Leaf(1), Place::Leaf(2)]));
        nodes
    }

    #[test]
    fn finds_the_opening_between_two_rooms() {
        let nodes = two_rooms();
        let found = Openings::find(&nodes, 3, 0, |_| {}).unwrap();
        let mut between = found.iter().filter(|opening| !opening.leafs.contains(&0));
        let opening = between.next().unwrap();
        assert_eq!((opening.leafs, opening.points.len()), ([1, 2], 4));
        for [x, y, z] in opening.points {
            assert_eq!(*x, 5.0);
            assert!([y, z].iter().all(|x| [0.0, 10.0].contains(x)));
        }
        assert!(between.next().is_none());

        let empty = Bounds {
            mins: [0.0; 3],
            maxs: [0.0; 3],
        };
        let (mut in_nodes, mut in_leafs) = ([empty; 7], [empty; 3]);
        found.set_bounds(&mut in_nodes, &mut in_leafs);
        assert_eq!(in_leafs[1].mins, [5.0, 0.0, 0.0]);
        assert_eq!(in_leafs[2].maxs, [5.0, 10.0, 10.0]);
        assert_eq!(in_nodes[6].mins, [0.0; 3]);
        assert_eq!(in_nodes[6].maxs, [10.0; 3]);
    }

    #[test]
    fn trees_must_be_trees() {
        let find = |nodes: &[Node], leafs| {
            Openings::find(nodes, leafs, 0, |_| {})
                .map(|found| found.iter().count())
                .err()
        };
        let mut nodes = two_rooms();
        assert_eq!(find(&nodes, 3), None);
        assert!(find(&nodes, 2).is_some());
        nodes[6].children[1] = Place::Node(3);
        assert!(find(&nodes, 3).is_some());
        nodes[6].children = [Place::Leaf(1); 2];
        assert!(find(&nodes, 3).is_some());
        assert!(find(&[], 3).is_some());
    }
}
