//! How monsters walk, swim and fly: in small steps, over stairs but not over edges, and
//! around obstacles by trying other directions.

use core::f64::consts::PI;
use core::ops::ControlFlow::{self, Break, Continue};

use dp_math::vector::Vec3;

/// Bits of the flags of an entity that matter here.
pub mod flag {
    /// It flies.
    pub const FLY: i32 = 1;
    /// It swims, and doesn't leave the water.
    pub const SWIM: i32 = 2;
    /// It stands on something.
    pub const ON_GROUND: i32 = 512;
    /// Not all of its corners have to be on the ground.
    pub const PARTIAL_GROUND: i32 = 1024;
}

/// What a trace has found.
#[derive(Clone, Copy, Debug)]
pub struct Hit<E> {
    /// The part of the way until it hit something, or 1.
    pub fraction: f64,
    /// Where it ended.
    pub end: [f64; 3],
    /// Whether it started in something solid.
    pub start_solid: bool,
    /// How steep the surface is: 1 for a floor, 0 for a wall.
    pub normal_z: f32,
    /// What it hit.
    pub entity: E,
}

impl<E> Hit<E> {
    fn is_nothing(&self) -> bool {
        self.fraction == 1.0
    }

    fn end(&self) -> Vec3 {
        self.end.map(|x| x as f32)
    }
}

/// A monster in its world. Nothing is remembered between calls, because each call of
/// [`link`](Self::link) can run code of the game that changes everything.
pub trait Monster {
    /// Something that can be hit.
    type Entity;

    /// Where it is.
    fn origin(&self) -> Vec3;
    /// Puts it somewhere else, without telling the others.
    fn set_origin(&mut self, origin: Vec3);
    /// The lowest and highest corner of its box, seen from its origin.
    fn bounds(&self) -> [Vec3; 2];
    /// See [`flag`].
    fn flags(&self) -> i32;
    /// Changes the flags.
    fn set_flags(&mut self, flags: i32);
    /// Where its enemy is, if it has one.
    fn enemy_origin(&mut self) -> Option<Vec3>;
    /// Remembers what it stands on.
    fn set_ground(&mut self, ground: Self::Entity);
    /// Puts it into the world at its place, and lets it touch what is there.
    fn link(&mut self);
    /// Follows a line past other monsters.
    fn trace_line(&mut self, start: Vec3, end: Vec3) -> Hit<Self::Entity>;
    /// Moves a box, which all kinds of things stop.
    fn trace_box(&mut self, start: Vec3, bounds: [Vec3; 2], end: Vec3) -> Hit<Self::Entity>;
    /// Whether there is something solid at a point.
    fn is_solid(&mut self, point: Vec3) -> bool;
    /// Whether there is a liquid at a point.
    fn is_liquid(&mut self, point: Vec3) -> bool;
    /// The highest step that it can go up.
    fn step_height(&self) -> f32;
    /// Whether it can't walk on steep slopes.
    fn avoids_slopes(&self) -> bool;
    /// The direction in which it looks, in degrees.
    fn yaw(&self) -> f32;
    /// The direction in which it wants to look.
    fn ideal_yaw(&self) -> f32;
    /// Changes that.
    fn set_ideal_yaw(&mut self, yaw: f32);
    /// Turns towards that, as fast as it can.
    fn turn(&mut self);
    /// The next number of the C library's random sequence.
    fn random(&mut self) -> i32;
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// The four corners of a box, seen from above.
fn corners([mins, maxs]: [Vec3; 2]) -> [[f32; 2]; 4] {
    [
        [mins[0], mins[1]],
        [mins[0], maxs[1]],
        [maxs[0], mins[1]],
        [maxs[0], maxs[1]],
    ]
}

/// Whether it stands on the ground with all corners, or on stairs.
pub fn is_supported<M: Monster>(monster: &mut M) -> bool {
    let origin = monster.origin();
    let [mins, maxs] = monster.bounds().map(|corner| add(origin, corner));
    let corners = corners([mins, maxs]);

    if corners
        .iter()
        .all(|&[x, y]| monster.is_solid([x, y, mins[2] - 1.0]))
    {
        return true;
    }

    // Nothing may be further below the middle than a step.
    let mut ground = |[x, y]: [f32; 2]| {
        let bottom = mins[2] - 2.0 * monster.step_height();
        let hit = monster.trace_line([x, y, mins[2]], [x, y, bottom]);
        (!hit.is_nothing()).then_some((hit.end[2], monster.step_height()))
    };
    let middle = [0, 1].map(|i| (f64::from(mins[i] + maxs[i]) * 0.5) as f32);
    let Some((middle, _)) = ground(middle) else {
        return false;
    };
    let middle = f64::from(middle as f32);
    corners.into_iter().all(|corner| {
        ground(corner).is_some_and(|(height, step)| {
            // Not `<=`, which is different for something that isn't a number.
            #[allow(clippy::neg_cmp_op_on_partial_ord)]
            !(middle - height > f64::from(step))
        })
    })
}

/// Moves by a small distance, and up or down as the ground does. Without `chase`, flying
/// and swimming monsters don't try to get to the height of their enemy. With `link`, the
/// others are told. Returns whether it moved. If it can't, it stays where it is.
pub fn step<M: Monster>(monster: &mut M, distance: Vec3, link: bool, chase: bool) -> bool {
    let old = monster.origin();
    let bounds = monster.bounds();
    if monster.flags() & (flag::SWIM | flag::FLY) != 0 {
        return float(monster, distance, bounds, link, chase);
    }

    // Down from one step above the place.
    let height = monster.step_height();
    let mut start = add(old, distance);
    start[2] += height;
    let mut end = start;
    end[2] -= height * 2.0;
    let mut hit = monster.trace_box(start, bounds, end);
    if hit.start_solid {
        start[2] -= monster.step_height();
        hit = monster.trace_box(start, bounds, end);
        if hit.start_solid {
            return false;
        }
    }
    if hit.is_nothing() {
        // The ground is gone. It only falls if it stood on an edge already.
        if monster.flags() & flag::PARTIAL_GROUND == 0 {
            return false;
        }
        let place = add(monster.origin(), distance);
        monster.set_origin(place);
        if link {
            monster.link();
        }
        let flags = monster.flags() & !flag::ON_GROUND;
        monster.set_flags(flags);
        return true;
    }

    monster.set_origin(hit.end());
    if !is_supported(monster) {
        if monster.flags() & flag::PARTIAL_GROUND != 0 {
            // It stood on an edge already, so this may be the way back.
            if link {
                monster.link();
            }
            return true;
        }
        monster.set_origin(old);
        return false;
    }
    let flags = monster.flags();
    if flags & flag::PARTIAL_GROUND != 0 {
        monster.set_flags(flags & !flag::PARTIAL_GROUND);
    }
    if monster.avoids_slopes() && hit.normal_z < 0.5 {
        monster.set_origin(old);
        return false;
    }
    monster.set_ground(hit.entity);
    if link {
        monster.link();
    }
    true
}

/// The same for a monster that swims or flies: first a bit up or down, then straight.
fn float<M: Monster>(
    monster: &mut M,
    distance: Vec3,
    bounds: [Vec3; 2],
    link: bool,
    chase: bool,
) -> bool {
    for climb in [true, false] {
        let old = monster.origin();
        let mut place = add(old, distance);
        let enemy = if chase { monster.enemy_origin() } else { None };
        if let (true, Some(enemy)) = (climb, enemy) {
            let above = old[2] - enemy[2];
            if above > 40.0 {
                place[2] -= 8.0;
            }
            if above < 30.0 {
                place[2] += 8.0;
            }
        }
        let hit = monster.trace_box(old, bounds, place);
        if hit.is_nothing() {
            let end = hit.end();
            if monster.flags() & flag::SWIM != 0 && !monster.is_liquid(end) {
                return false;
            }
            monster.set_origin(end);
            if link {
                monster.link();
            }
            return true;
        }
        if enemy.is_none() {
            break;
        }
    }
    false
}

/// Turns to a direction and walks there. If it has to turn far, it doesn't walk yet, but
/// that counts too. Returns whether there was a way.
fn walk<M: Monster>(monster: &mut M, yaw: f32, distance: f32) -> bool {
    monster.set_ideal_yaw(yaw);
    monster.turn();
    let angle = f64::from((f64::from(yaw) * PI * 2.0 / 360.0) as f32);
    let distance = f64::from(distance);
    let forward = [
        (angle.cos() * distance) as f32,
        (angle.sin() * distance) as f32,
        0.0,
    ];
    let old = monster.origin();
    let moved = step(monster, forward, false, true);
    if moved {
        let left = monster.yaw() - monster.ideal_yaw();
        if left > 45.0 && left < 315.0 {
            monster.set_origin(old);
        }
    }
    monster.link();
    moved
}

/// The same angle between 0 and 360.
fn normalize(angle: f64) -> f32 {
    (angle - 360.0 * (angle / 360.0).floor()) as f32
}

/// Converts a number to an integer. What doesn't fit becomes the smallest, as with C on
/// x86. C leaves that undefined.
pub fn whole(x: f32) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        x as i32
    } else {
        i32::MIN
    }
}

/// Looks for a new direction to get to a place, and walks there. Turning around is the
/// last thing it tries.
fn find_way<M: Monster>(monster: &mut M, goal: Vec3, distance: f32) {
    let old = normalize(whole(monster.ideal_yaw() / 45.0).wrapping_mul(45).into());
    let back = normalize((old - 180.0).into());
    let origin = monster.origin();
    let [dx, dy] = [0, 1].map(|i| goal[i] - origin[i]);
    // Breaks when a way is found.
    let attempt = |monster: &mut M, yaw: f32| -> ControlFlow<()> {
        if yaw != back && walk(monster, yaw, distance) {
            Break(())
        } else {
            Continue(())
        }
    };
    let mut search = || -> ControlFlow<()> {
        let towards = |d: f32, plus, minus| match d {
            _ if d > 10.0 => Some(plus),
            _ if d < -10.0 => Some(minus),
            _ => None,
        };
        let mut ways = [towards(dx, 0.0, 180.0), towards(dy, 90.0, 270.0)];
        if let [Some(x), Some(y)] = ways {
            let diagonal = match (x == 0.0, y == 90.0) {
                (true, true) => 45.0,
                (true, false) => 315.0,
                (false, true) => 135.0,
                // It should be 225 (see `KNOWN_BUGS.md`).
                (false, false) => 215.0,
            };
            attempt(monster, diagonal)?;
        }
        if monster.random() & 1 != 0 || dy.abs() > dx.abs() {
            ways.reverse();
        }
        for yaw in ways.into_iter().flatten() {
            attempt(monster, yaw)?;
        }
        // There is no direct way.
        if walk(monster, old, distance) {
            return Break(());
        }
        let all = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];
        if monster.random() & 1 != 0 {
            all.into_iter().try_for_each(|yaw| attempt(monster, yaw))?;
        } else {
            all.into_iter()
                .rev()
                .try_for_each(|yaw| attempt(monster, yaw))?;
        }
        if walk(monster, back, distance) {
            return Break(());
        }
        Continue(())
    };
    if search().is_break() {
        return;
    }
    monster.set_ideal_yaw(old);
    // The ground may have been pulled away, so that there is no good place at all.
    if !is_supported(monster) {
        let flags = monster.flags() | flag::PARTIAL_GROUND;
        monster.set_flags(flags);
    }
}

/// Walks on in the same direction, or looks for a new one if that isn't possible, and
/// sometimes without a reason.
pub fn walk_to<M: Monster>(monster: &mut M, goal: impl FnOnce(&M) -> Vec3, distance: f32) {
    if monster.random() & 3 != 1 {
        let yaw = monster.ideal_yaw();
        if walk(monster, yaw, distance) {
            return;
        }
    }
    let goal = goal(monster);
    find_way(monster, goal, distance);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a floor that ends at x = 100, with a step of 10 at x = 50.
    struct Walker {
        origin: Vec3,
        flags: i32,
        yaw: f32,
        ideal: f32,
        links: usize,
    }

    fn floor([x, _, _]: Vec3) -> f32 {
        match x {
            _ if x < 50.0 => 0.0,
            _ if x < 100.0 => 10.0,
            _ => -1000.0,
        }
    }

    impl Walker {
        fn new(x: f32) -> Self {
            Self {
                origin: [x, 0.0, floor([x, 0.0, 0.0])],
                flags: 0,
                yaw: 0.0,
                ideal: 0.0,
                links: 0,
            }
        }

        fn fall(&self, start: Vec3, end: Vec3, floor: f32) -> Hit<()> {
            let height = floor.max(end[2]);
            Hit {
                fraction: ((start[2] - height) / (start[2] - end[2])).into(),
                end: [end[0], end[1], height].map(f64::from),
                start_solid: start[2] < floor,
                normal_z: 1.0,
                entity: (),
            }
        }
    }

    impl Monster for Walker {
        type Entity = ();
        fn origin(&self) -> Vec3 {
            self.origin
        }
        fn set_origin(&mut self, origin: Vec3) {
            self.origin = origin;
        }
        fn bounds(&self) -> [Vec3; 2] {
            [[-16.0, -16.0, 0.0], [16.0, 16.0, 50.0]]
        }
        fn flags(&self) -> i32 {
            self.flags
        }
        fn set_flags(&mut self, flags: i32) {
            self.flags = flags;
        }
        fn enemy_origin(&mut self) -> Option<Vec3> {
            Some([0.0, 0.0, 100.0])
        }
        fn set_ground(&mut self, (): ()) {}
        fn link(&mut self) {
            self.links += 1;
        }
        fn trace_line(&mut self, start: Vec3, end: Vec3) -> Hit<()> {
            self.fall(start, end, floor(start))
        }
        fn trace_box(&mut self, start: Vec3, _: [Vec3; 2], end: Vec3) -> Hit<()> {
            if self.flags & flag::FLY != 0 {
                return self.fall([0.0, 0.0, end[2] + 1.0], end, -1000.0);
            }
            let sides = [-16.0, 16.0].map(|x| floor([start[0] + x, 0.0, 0.0]));
            self.fall(start, end, sides[0].max(sides[1]))
        }
        fn is_solid(&mut self, point: Vec3) -> bool {
            point[2] < floor(point)
        }
        fn is_liquid(&mut self, _: Vec3) -> bool {
            false
        }
        fn step_height(&self) -> f32 {
            18.0
        }
        fn avoids_slopes(&self) -> bool {
            false
        }
        fn yaw(&self) -> f32 {
            self.yaw
        }
        fn ideal_yaw(&self) -> f32 {
            self.ideal
        }
        fn set_ideal_yaw(&mut self, yaw: f32) {
            self.ideal = yaw;
        }
        fn turn(&mut self) {
            self.yaw = self.ideal;
        }
        fn random(&mut self) -> i32 {
            0
        }
    }

    #[test]
    fn goes_up_steps_but_not_over_edges() {
        let mut walker = Walker::new(30.0);
        assert!(step(&mut walker, [8.0, 0.0, 0.0], true, true));
        assert_eq!((walker.origin, walker.links), ([38.0, 0.0, 10.0], 1));
        let mut walker = Walker::new(80.0);
        assert!(!step(&mut walker, [8.0, 0.0, 0.0], true, true));
        assert_eq!((walker.origin, walker.links), ([80.0, 0.0, 10.0], 0));
        // Unless it stood on the edge already.
        walker.flags = flag::PARTIAL_GROUND;
        assert!(step(&mut walker, [8.0, 0.0, 0.0], true, true));
        assert_eq!(walker.flags, flag::PARTIAL_GROUND);
    }

    #[test]
    fn flies_to_the_height_of_its_enemy() {
        let mut walker = Walker::new(0.0);
        walker.flags = flag::FLY;
        assert!(step(&mut walker, [5.0, 0.0, 0.0], false, true));
        assert_eq!(walker.origin, [5.0, 0.0, 8.0]);
        assert!(step(&mut walker, [5.0, 0.0, 0.0], false, false));
        assert_eq!(walker.origin, [10.0, 0.0, 8.0]);
    }

    #[test]
    fn finds_another_way_at_an_edge() {
        let mut walker = Walker::new(80.0);
        walk_to(&mut walker, |_| [500.0, 0.0, 0.0], 8.0);
        // Diagonally, a corner would still be over the edge.
        assert_eq!(walker.yaw, 270.0);
        assert_eq!(walker.origin[1], -8.0);
    }

    #[test]
    fn numbers_that_do_not_fit() {
        assert_eq!([1e10, -1e10, f32::NAN, -5.9].map(whole)[3], -5);
        assert_eq!([1e10, -1e10, f32::NAN].map(whole), [i32::MIN; 3]);
    }
}
