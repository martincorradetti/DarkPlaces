//! Lines through the maps of Quake 1.
//!
//! These maps have a tree of planes for each size that things can have, already made larger by that
//! size. So a box is only a line through the tree for its size. Its leafs only have numbers for what
//! is there, and the textures come from another tree, the one that is drawn.

use dp_math::plane::Plane;
use dp_math::vector::{Vec3, cross, dot};

use crate::bsp::{Map, Place};
use crate::trace::Trace;

/// What is somewhere, with the bits that all formats share.
pub mod contents {
    /// `SUPERCONTENTS_SOLID`
    pub const SOLID: i32 = 0x1;
    /// `SUPERCONTENTS_WATER`
    pub const WATER: i32 = 0x2;
    /// `SUPERCONTENTS_SLIME`
    pub const SLIME: i32 = 0x4;
    /// `SUPERCONTENTS_LAVA`
    pub const LAVA: i32 = 0x8;
    /// `SUPERCONTENTS_SKY`
    pub const SKY: i32 = 0x10;
    /// `SUPERCONTENTS_BODY`
    pub const BODY: i32 = 0x20;
    /// `SUPERCONTENTS_NODROP`
    pub const NO_DROP: i32 = 0x80;
    /// `SUPERCONTENTS_OPAQUE`
    pub const OPAQUE: i32 = 0x1000;
    /// `SUPERCONTENTS_LIQUIDSMASK`
    pub const LIQUIDS: i32 = WATER | SLIME | LAVA;
}
use contents::{BODY, LAVA, LIQUIDS, NO_DROP, OPAQUE, SKY, SLIME, SOLID, WATER};

/// Converts what is in a leaf of Quake 1.
pub fn from_native(number: i32) -> i32 {
    match number {
        -2 => SOLID | OPAQUE,
        -3 => WATER,
        -4 => SLIME,
        -5 => LAVA | NO_DROP,
        // As in maps of Quake 3, nobody can look through it.
        -6 => SKY | NO_DROP | OPAQUE,
        _ => 0,
    }
}

/// The other way around. Only the first that fits counts.
pub fn to_native(contents: i32) -> i32 {
    let found = |bits| contents & bits != 0;
    if found(SOLID | BODY) {
        -2
    } else if found(SKY) {
        -6
    } else if found(LAVA) {
        -5
    } else if found(SLIME) {
        -4
    } else if found(WATER) {
        -3
    } else {
        -1
    }
}

/// A node of a tree for one size (`mclipnode_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ClipNode {
    /// The number of its plane.
    pub plane: i32,
    /// What is in front of the plane and behind it: another node, or a negative number for what is
    /// there.
    pub children: [i32; 2],
}

/// A tree for one size.
#[derive(Clone, Copy, Debug)]
pub struct Hull<'a> {
    /// All nodes of the map.
    pub nodes: &'a [ClipNode],
    /// All planes of the map.
    pub planes: &'a [Plane],
    /// The node at the top, or what is everywhere.
    pub first: i32,
}

/// Which tree is used for a box of this size: an exact one for points, and those for players, for larger
/// monsters, and in Half-Life for players that duck. What is as wide as a player is at most `widest`.
pub fn choose(size: [f64; 3], cutoff: f32, widest: impl Fn(f64) -> bool, half_life: bool) -> usize {
    if size[0] < f64::from(cutoff) {
        0
    } else if !widest(size[0]) {
        2
    } else if half_life && size[2] < 54.0 {
        3
    } else {
        1
    }
}

/// What a trace of these maps can hit in a leaf, which has no texture.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// Walls.
    Solid,
    /// The sky.
    Sky,
    /// Lava.
    Lava,
    /// Slime.
    Slime,
    /// Water, and also air.
    Water,
}

/// A texture and its properties.
#[derive(Clone, Copy, Debug)]
pub struct Material<T> {
    /// The texture.
    pub texture: T,
    /// `Q3SURFACEFLAG_` bits.
    pub surface_flags: i32,
}

/// Settings for traces.
#[derive(Clone, Copy, Debug)]
pub struct Rules {
    /// How far from a surface things stop.
    pub nudge: f32,
    /// Whether what starts in something solid can leave it.
    pub leaves_solid: bool,
}

/// How often a line can be divided before the rest is left out. No real map comes near this.
const MAX_DEPTH: u32 = 4096;
/// How many nodes a line meets before the rest is left out, unless the map has more. A line meets each
/// node only once, unless trees share a part.
const MAX_STEPS: usize = 1 << 20;

/// What was found on a part of the way.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Found {
    Open,
    Solid,
    /// The place where open space ends is known.
    Done,
}

/// How far two points are in front of a plane.
#[inline(always)]
fn distances(plane: &Plane, a: &[f64; 3], b: &[f64; 3]) -> (f64, f64) {
    let dist = f64::from(plane.dist);
    let axis = plane.axis as usize;
    if axis < 3 {
        (a[axis] - dist, b[axis] - dist)
    } else {
        let [x, y, z] = plane.normal.map(f64::from);
        let along = |point: &[f64; 3]| x * point[0] + y * point[1] + z * point[2] - dist;
        (along(a), along(b))
    }
}

/// `value`, but not below `least` or above `most`. If it isn't a number, `least`.
#[inline(always)]
fn limited(least: f64, value: f64, most: f64) -> f64 {
    if value >= least {
        if value < most { value } else { most }
    } else {
        least
    }
}

impl Hull<'_> {
    /// What is at a point, as the number that the map has for it.
    pub fn contents(&self, point: Vec3) -> i32 {
        let mut number = self.first;
        let mut left = self.nodes.len() + 1;
        while left > 0 {
            left -= 1;
            let Ok(index) = usize::try_from(number) else {
                return number;
            };
            let Some((node, plane)) = self.node(index) else {
                break;
            };
            let along = match point.get(plane.axis as usize) {
                Some(&x) => x,
                None => dot(plane.normal, point),
            };
            number = node.children[usize::from(along < plane.dist)];
        }
        // This isn't a tree.
        -1
    }

    #[inline(always)]
    fn node(&self, index: usize) -> Option<(&ClipNode, &Plane)> {
        let node = self.nodes.get(index)?;
        Some((node, self.planes.get(node.plane as usize)?))
    }

    /// Finds out what is at a point, which is all that a trace of it knows.
    pub fn trace_point<T: Copy, E>(&self, point: Vec3, trace: &mut Trace<T, E>) {
        let contents = from_native(self.contents(point));
        trace.start_contents |= contents;
        trace.in_water |= contents & LIQUIDS != 0;
        trace.in_open |= contents == 0;
        let is_solid = contents & trace.solid_contents != 0;
        (trace.all_solid, trace.start_solid) = (is_solid, is_solid);
    }

    /// Follows a line to the first thing that stops it. `trace` must say that everything is solid.
    pub fn trace_line<T: Copy, E>(
        &self,
        [start, end]: [[f64; 3]; 2],
        materials: impl Fn(Kind) -> Material<T>,
        rules: Rules,
        trace: &mut Trace<T, E>,
    ) {
        let delta = [0, 1, 2].map(|i| end[i] - start[i]);
        if delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2] == 0.0 {
            return self.trace_point(start.map(|x| x as f32), trace);
        }
        let mut walk = Walk {
            hull: self,
            line: Line { start, end, delta },
            materials,
            rules,
            trace,
            left: self.nodes.len().max(MAX_STEPS),
        };
        walk.follow(self.first, (0.0, 1.0), (&start, &end), 0);
    }
}

/// The whole way.
#[derive(Clone, Copy, Debug)]
struct Line {
    start: [f64; 3],
    end: [f64; 3],
    /// From the start to the end.
    delta: [f64; 3],
}

impl Line {
    /// How far both ends are in front of a plane.
    #[inline(always)]
    fn distances(&self, plane: &Plane) -> (f64, f64) {
        distances(plane, &self.start, &self.end)
    }

    #[inline(always)]
    fn point(&self, fraction: f64) -> [f64; 3] {
        [0, 1, 2].map(|i| self.start[i] + fraction * self.delta[i])
    }
}

struct Walk<'a, T, E, M> {
    hull: &'a Hull<'a>,
    line: Line,
    materials: M,
    rules: Rules,
    trace: &'a mut Trace<T, E>,
    /// How many nodes it can still meet.
    left: usize,
}

impl<T: Copy, E, M: Fn(Kind) -> Material<T>> Walk<'_, T, E, M> {
    /// Follows a part of the line, which is from `fractions.0` to `fractions.1` of all, through what is
    /// below a node.
    fn follow(
        &mut self,
        mut number: i32,
        fractions: (f64, f64),
        (from, to): (&[f64; 3], &[f64; 3]),
        depth: u32,
    ) -> Found {
        let hull = self.hull;
        while let Ok(index) = usize::try_from(number) {
            let Some((node, plane)) = hull
                .node(index)
                .filter(|_| self.left > 0 && depth < MAX_DEPTH)
            else {
                return Found::Open;
            };
            self.left -= 1;
            let (before, after) = distances(plane, from, to);
            let near = usize::from(before < 0.0);
            if near == usize::from(after < 0.0) {
                number = node.children[near];
                continue;
            }

            // The whole line is used, because that is more exact.
            let (before, after) = self.line.distances(plane);
            let middle = limited(fractions.0, before / (before - after), fractions.1);
            let point = self.line.point(middle);

            let parts = ((fractions.0, middle), (from, &point));
            let found = self.follow(node.children[near], parts.0, parts.1, depth + 1);
            if found != Found::Open && !(self.trace.all_solid && self.rules.leaves_solid) {
                return found;
            }
            let parts = ((middle, fractions.1), (&point, to));
            let found = self.follow(node.children[1 - near], parts.0, parts.1, depth + 1);
            if found != Found::Solid {
                return found;
            }

            // This is where something solid begins.
            let trace = &mut *self.trace;
            trace.plane.normal = plane.normal;
            trace.plane.dist = plane.dist;
            if near == 1 {
                trace.plane.normal = plane.normal.map(|x| -x);
                trace.plane.dist = -plane.dist;
            }
            // Without the axis, because the plane can be the other way around now.
            let normal = trace.plane.normal.map(f64::from);
            let distance = |point: &[f64; 3]| {
                normal[0] * point[0] + normal[1] * point[1] + normal[2] * point[2]
                    - f64::from(trace.plane.dist)
            };
            let (before, after) = (distance(&self.line.start), distance(&self.line.end));
            let fraction = (before - f64::from(self.rules.nudge)) / (before - after);
            trace.fraction = limited(0.0, fraction, 1.0);
            return Found::Done;
        }
        self.leaf(from_native(number))
    }

    /// Notes what is in a leaf.
    fn leaf(&mut self, contents: i32) -> Found {
        let kind = if contents & SOLID != 0 {
            Kind::Solid
        } else if contents & SKY != 0 {
            Kind::Sky
        } else if contents & LAVA != 0 {
            Kind::Lava
        } else if contents & SLIME != 0 {
            Kind::Slime
        } else {
            Kind::Water
        };
        let material = (self.materials)(kind);
        self.trace.hit_texture = material.texture;
        self.trace.hit_surface_flags = material.surface_flags;
        self.trace.hit_contents = contents;
        enter(self.trace, contents)
    }
}

/// Notes that a trace goes through a leaf with these contents.
fn enter<T, E>(trace: &mut Trace<T, E>, contents: i32) -> Found {
    if !trace.start_found {
        trace.start_found = true;
        trace.start_contents |= contents;
    }
    trace.in_water |= contents & LIQUIDS != 0;
    trace.in_open |= contents == 0;
    if contents & trace.solid_contents != 0 {
        trace.start_solid |= trace.all_solid;
        Found::Solid
    } else {
        trace.all_solid = false;
        Found::Open
    }
}

/// A flat surface with a texture.
#[derive(Clone, Copy, Debug)]
pub struct Polygon<'a, T> {
    /// Its corners.
    pub corners: &'a [Vec3],
    /// The direction it faces.
    pub normal: Vec3,
    /// The texture that is shown now.
    pub shown: Material<T>,
    /// What that is made of.
    pub shown_contents: i32,
}

impl<T> Polygon<'_, T> {
    /// Whether a point on its plane is inside.
    fn contains(&self, point: Vec3) -> bool {
        let Some(mut before) = self.corners.last() else {
            return true;
        };
        self.corners.iter().all(|corner| {
            let edge = [0, 1, 2].map(|i| before[i] - corner[i]);
            let outwards = cross(edge, self.normal);
            let is_outside = dot(outwards, point) > dot(outwards, *before);
            before = corner;
            !is_outside
        })
    }
}

/// A map whose surfaces are at the nodes with their planes.
pub trait Surfaces: Map {
    /// The texture of a surface.
    type Texture: Copy;

    /// The surfaces at a node whose contents and material (`MATERIALFLAG_` bits) are `wanted`.
    fn polygons(
        &self,
        node: Self::Node,
        wanted: impl Fn(i32, i32) -> bool,
    ) -> impl Iterator<Item = Polygon<'_, Self::Texture>>;

    /// What a leaf has inside, as the number that the map has for it.
    fn native_contents(leaf: Self::Leaf) -> i32;
}

/// Follows a line to the first surface that stops it. `trace` must say that everything is solid.
pub fn trace_surfaces<M: Surfaces, E>(
    map: &M,
    root: Option<M::Node>,
    [start, end]: [[f64; 3]; 2],
    nudge: f32,
    trace: &mut Trace<M::Texture, E>,
) {
    let delta = [0, 1, 2].map(|i| end[i] - start[i]);
    let line = Line { start, end, delta };
    if let Some(root) = root {
        let mut search = Search {
            map,
            line: &line,
            nudge,
            trace,
            left: MAX_STEPS,
        };
        search.follow(root, (&start, &end), 0);
    }
    trace.end = line.point(trace.fraction);
}

/// The way to a surface.
struct Search<'a, M: Surfaces, E> {
    map: &'a M,
    line: &'a Line,
    nudge: f32,
    trace: &'a mut Trace<M::Texture, E>,
    /// How many planes it can still meet.
    left: usize,
}

impl<M: Surfaces, E> Search<'_, M, E> {
    /// Follows a part of the line through what is below a node.
    fn follow(
        &mut self,
        mut node: M::Node,
        (mut from, to): (&[f64; 3], &[f64; 3]),
        mut depth: u32,
    ) -> Found {
        // Where the part that is left starts, if that isn't the start.
        let mut middle;
        loop {
            let (plane, [front, back]) = match self.map.place(node) {
                Place::Split(plane, children) => (plane, children),
                Place::Leaf(leaf) => {
                    return enter(self.trace, from_native(M::native_contents(leaf)));
                }
                Place::Nothing => return Found::Open,
            };
            let (before, after) = distances(plane, from, to);
            // An end that isn't a number is always on the other side.
            let (near, far) = if before < 0.0 {
                if after < 0.0 {
                    node = back;
                    continue;
                }
                (back, front)
            } else {
                if after >= 0.0 {
                    node = front;
                    continue;
                }
                (front, back)
            };
            if depth >= MAX_DEPTH || self.left == 0 {
                return Found::Open;
            }
            self.left -= 1;

            let (before, after) = self.line.distances(plane);
            let point = self.line.point(before / (before - after));
            depth += 1;
            if self.follow(near, (from, &point), depth) == Found::Done || self.hit(node, point) {
                return Found::Done;
            }
            middle = point;
            (node, from) = (far, &middle);
        }
    }

    /// Looks for a surface at a node that has this point. Returns whether there is one.
    #[inline]
    fn hit(&mut self, node: M::Node, point: [f64; 3]) -> bool {
        let point = point.map(|x| x as f32);
        let along = |normal: Vec3, point: &[f64; 3]| {
            let [x, y, z] = normal.map(f64::from);
            point[0] * x + point[1] * y + point[2] * z
        };
        let (solid, skipped, materials) = (
            self.trace.solid_contents,
            self.trace.skipped_contents,
            self.trace.skipped_materials,
        );
        let wanted = |contents, material| {
            contents & solid != 0 && contents & skipped == 0 && material & materials == 0
        };
        let polygon = self.map.polygons(node, wanted).find(|polygon| {
            let is_back = along(polygon.normal, &self.line.delta) > 0.0;
            !is_back && polygon.contains(point)
        });
        let Some(polygon) = polygon else { return false };
        let normal = polygon.normal;
        let dist = dot(normal, point);
        let [before, after] = [&self.line.start, &self.line.end]
            .map(|end| (along(normal, end) - f64::from(dist)) as f32);
        let fraction = (before - self.nudge) / (before - after);
        let trace = &mut *self.trace;
        trace.fraction = limited(0.0, fraction.into(), 1.0);
        trace.plane.normal = normal;
        trace.plane.dist = dist;
        trace.hit_texture = polygon.shown.texture;
        trace.hit_surface_flags = polygon.shown.surface_flags;
        trace.hit_contents = polygon.shown_contents;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Solid below 0, water below 10, and air above.
    fn floor() -> ([ClipNode; 2], [Plane; 2]) {
        let node = |plane, front, back| ClipNode {
            plane,
            children: [front, back],
        };
        let plane = |dist| Plane {
            normal: [0.0, 0.0, 1.0],
            dist,
            axis: 2,
            signs: 0,
        };
        ([node(0, -1, 1), node(1, -3, -2)], [plane(10.0), plane(0.0)])
    }

    fn trace(hull: &Hull<'_>, from: f64, to: f64) -> Trace<u8, u8> {
        let mut trace = Trace {
            solid_contents: contents::SOLID,
            all_solid: true,
            ..Trace::new()
        };
        let material = |kind| Material {
            texture: kind as u8,
            surface_flags: 7,
        };
        let rules = Rules {
            nudge: 1.0,
            leaves_solid: true,
        };
        let ends = [[0.0, 0.0, from], [0.0, 0.0, to]];
        hull.trace_line(ends, material, rules, &mut trace);
        trace
    }

    #[test]
    fn lines_stop_at_the_floor() {
        let (nodes, planes) = floor();
        let hull = Hull {
            nodes: &nodes,
            planes: &planes,
            first: 0,
        };
        let hit = trace(&hull, 20.0, -20.0);
        assert_eq!(hit.fraction, 19.0 / 40.0);
        assert_eq!(hit.plane.normal, [0.0, 0.0, 1.0]);
        assert_eq!(hit.hit_texture, Kind::Solid as u8);
        assert!(hit.in_open && hit.in_water && !hit.start_solid);
        // Out of the floor.
        let out = trace(&hull, -20.0, 20.0);
        assert!(out.start_solid && !out.all_solid && out.fraction == 1.0);
        assert!(trace(&hull, -20.0, -10.0).all_solid);
        assert_eq!(hull.contents([0.0, 0.0, 5.0]), -3);
    }
}
