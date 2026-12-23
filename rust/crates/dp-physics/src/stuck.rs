//! Getting things out of walls that they are stuck in.

use dp_math::vector::Vec3;

use crate::whole;

/// What a trace has found.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    /// The part of the way until it hit something, or 1.
    pub fraction: f64,
    /// Where it ended.
    pub end: [f64; 3],
    /// Whether it started in something solid.
    pub start_solid: bool,
    /// Whether that was the world.
    pub world: bool,
    /// Whether that was a part of the map that can move, such as a door.
    pub model: bool,
    /// Whether the contents at the start are some that stop this thing.
    pub start_blocked: bool,
    /// How deep it was in there, as a negative number.
    pub depth: f64,
    /// The direction to get out.
    pub out: [f64; 3],
}

/// What can stop a trace. Other players and monsters never do here.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Obstacles {
    /// Everything that is part of the map.
    Map,
    /// The same without the parts that can move.
    World,
}

/// Something in the world.
pub trait Body {
    /// Where it is.
    fn origin(&self) -> Vec3;
    /// Puts it somewhere else.
    fn set_origin(&mut self, origin: Vec3);
    /// The lowest and highest corner of its box, seen from its origin.
    fn bounds(&self) -> [Vec3; 2];
    /// Whether only the world stops it.
    fn ignores_models(&self) -> bool;
    /// Moves a box. With `sent_models`, clients also look at the parts of the map that
    /// the server has told them about.
    fn trace(
        &mut self,
        start: Vec3,
        bounds: [Vec3; 2],
        end: Vec3,
        obstacles: Obstacles,
        sent_models: bool,
    ) -> Hit;
    /// Whether what is at a point stops it.
    fn is_blocked(&mut self, point: Vec3) -> bool;
    /// Whether the map only knows a few sizes of boxes, so that others are tested
    /// against a wrong one.
    fn has_clip_nodes(&self) -> bool;
    /// Called when a trace ended in something solid, which shouldn't happen.
    fn report_bad_end(&mut self);
}

/// How an attempt to get something out ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    /// It is still stuck.
    Stuck,
    /// It wasn't stuck.
    Free,
    /// It is free now.
    Freed,
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Whether it would be stuck at some distance from its place. If it wouldn't, it moves
/// to where it gets on the way back from there.
pub fn is_stuck<B: Body>(body: &mut B, offset: Vec3) -> bool {
    let old = body.origin();
    let bounds = body.bounds();
    let place = add(old, offset);
    let obstacles = if body.ignores_models() {
        Obstacles::World
    } else {
        Obstacles::Map
    };
    let hit = body.trace(place, bounds, old, obstacles, true);
    if hit.start_blocked {
        return true;
    }
    if body.has_clip_nodes() && bounds[0] != bounds[1] {
        // Look at the corners of the real box, which is a bit smaller here.
        const MARGIN: f32 = 1.0 / 32.0;
        let [mut low, mut high] = bounds.map(|corner| add(place, corner));
        for (low, high) in low.iter_mut().zip(&mut high) {
            if *high - *low >= MARGIN * 2.0 {
                *low += MARGIN;
                *high -= MARGIN;
            }
        }
        let corner = |i: usize| [0, 1, 2].map(|axis| [low, high][i >> axis & 1][axis]);
        if (0..8).any(|i| body.is_blocked(corner(i))) {
            return true;
        }
    }

    let distance: f64 = (0..3)
        .map(|i| (hit.end[i] - f64::from(old[i])).powi(2))
        .fold(0.0, |sum, square| sum + square);
    if distance >= 0.0001 {
        // The end can be in something solid after all.
        let end = hit.end.map(|x| x as f32);
        if body
            .trace(end, bounds, end, Obstacles::Map, true)
            .start_solid
        {
            body.report_bad_end();
        } else {
            body.set_origin(end);
        }
    }
    false
}

/// Tries places nearby, further and further up and down, until it isn't stuck. Also
/// returns the last distance it tried, if any.
pub fn search<B: Body>(body: &mut B) -> (Outcome, Option<Vec3>) {
    if !is_stuck(body, [0.0; 3]) {
        return (Outcome::Free, None);
    }
    // Up and down first, because that looks best.
    let near = [
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 1.0],
        [-1.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ];
    for offset in near {
        if !is_stuck(body, offset) {
            return (Outcome::Freed, Some(offset));
        }
    }
    let [mins, maxs] = body.bounds();
    let farthest = whole(f64::from(maxs[2] - mins[2]) * 0.36);
    let mut last = None;
    for distance in 2..=farthest {
        for offset in [-distance, distance].map(|z| [0.0, 0.0, z as f32]) {
            last = Some(offset);
            if !is_stuck(body, offset) {
                return (Outcome::Freed, last);
            }
        }
    }
    (Outcome::Stuck, last)
}

/// Pushes it out along the surfaces that it is stuck in, until there is some space
/// around it. If that doesn't work, it at least gets out of the world.
pub fn nudge<B: Body>(body: &mut B, space: f32) -> Outcome {
    let [mins, maxs] = body.bounds();
    let bounds = [mins.map(|x| x - space), maxs.map(|x| x + space)];
    for obstacles in [Obstacles::Map, Obstacles::World] {
        let map = obstacles == Obstacles::Map;
        let mut place = body.origin();
        for attempt in 0..10 {
            let hit = body.trace(place, bounds, place, obstacles, map);
            let free = if map {
                !hit.model && !hit.world
            } else {
                !hit.world
            };
            if free || -hit.depth <= f64::from(space) {
                body.set_origin(place);
                return if attempt == 0 && map {
                    Outcome::Free
                } else {
                    Outcome::Freed
                };
            }
            // Something may be in the way, for example the end of the world.
            let target = [0, 1, 2].map(|i| (f64::from(place[i]) - hit.depth * hit.out[i]) as f32);
            let hit = body.trace(place, bounds, target, obstacles, map);
            if hit.fraction == 0.0 {
                break;
            }
            place = hit.end.map(|x| x as f32);
        }
    }
    Outcome::Stuck
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Above a floor at 0. A door reaches up to `door`.
    struct Box {
        origin: Vec3,
        door: f64,
        clip_nodes: bool,
        ceiling: f64,
    }

    impl Body for Box {
        fn origin(&self) -> Vec3 {
            self.origin
        }
        fn set_origin(&mut self, origin: Vec3) {
            self.origin = origin;
        }
        fn bounds(&self) -> [Vec3; 2] {
            [[-8.0; 3], [8.0; 3]]
        }
        fn ignores_models(&self) -> bool {
            false
        }
        fn trace(&mut self, start: Vec3, b: [Vec3; 2], end: Vec3, o: Obstacles, _: bool) -> Hit {
            let floor = if o == Obstacles::Map { self.door } else { 0.0 };
            let height = |z: f32| f64::from(z + b[0][2]);
            let stuck = height(start[2]) < floor;
            let top = f64::from(end[2]).min(self.ceiling);
            let moved = top > f64::from(start[2]) || end == start;
            Hit {
                fraction: if moved { 1.0 } else { 0.0 },
                end: [f64::from(end[0]), f64::from(end[1]), top],
                start_solid: stuck,
                world: height(start[2]) < 0.0,
                model: stuck,
                start_blocked: stuck,
                depth: (height(start[2]) - floor).min(0.0),
                out: [0.0, 0.0, 1.0],
            }
        }
        fn is_blocked(&mut self, point: Vec3) -> bool {
            point[0] > 100.0
        }
        fn has_clip_nodes(&self) -> bool {
            self.clip_nodes
        }
        fn report_bad_end(&mut self) {}
    }

    fn at(z: f32) -> Box {
        Box {
            origin: [0.0, 0.0, z],
            door: 0.0,
            clip_nodes: false,
            ceiling: 1000.0,
        }
    }

    #[test]
    fn gets_out_of_the_floor() {
        let mut body = at(3.0);
        assert_eq!(nudge(&mut body, 0.5), Outcome::Freed);
        assert_eq!(body.origin, [0.0, 0.0, 8.5]);
        assert_eq!(nudge(&mut body, 0.5), Outcome::Free);
        let mut body = at(3.0);
        assert_eq!(search(&mut body), (Outcome::Freed, Some([0.0, 0.0, 5.0])));
    }

    #[test]
    fn gets_at_least_out_of_the_world() {
        // The door goes up to the ceiling.
        let mut body = Box {
            door: 90.0,
            ceiling: 20.0,
            ..at(20.0)
        };
        assert_eq!(nudge(&mut body, 0.5), Outcome::Freed);
        assert_eq!(body.origin[2], 20.0);
        assert_eq!(search(&mut body), (Outcome::Stuck, Some([0.0, 0.0, 5.0])));
    }

    #[test]
    fn looks_at_the_corners_of_other_boxes() {
        let mut body = at(20.0);
        body.origin[0] = 93.0;
        assert!(!is_stuck(&mut body, [0.0; 3]));
        body.clip_nodes = true;
        assert!(is_stuck(&mut body, [0.0; 3]));
        // Not for the margin.
        body.origin[0] = 92.0;
        assert!(!is_stuck(&mut body, [0.0; 3]));
    }
}
