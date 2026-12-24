//! Which things get in the way of something that moves through a game. How exactly they
//! do is up to [`sweep`](crate::sweep) and the models.
//!
//! Derived from `cl_collision.c`.

use dp_math::vector::Vec3;

/// `MOVE_`: what a trace looks for.
#[allow(missing_docs, reason = "see world.h")]
pub mod kind {
    /// Only parts of the map.
    pub const NO_MONSTERS: i32 = 1;
    /// Monsters are larger.
    pub const MISSILE: i32 = 2;
    /// Only the part of the map that never moves.
    pub const WORLD_ONLY: i32 = 3;
    /// The models of things instead of their boxes.
    pub const HIT_MODEL: i32 = 4;
}

/// `SOLID_`: how others collide with an entity.
pub mod solid {
    /// Only tells when it is touched.
    pub const TRIGGER: f32 = 1.0;
    /// This one and those above stop others.
    pub const BOX: f32 = 2.0;
    /// Something that moves by itself.
    pub const SLIDE_BOX: f32 = 3.0;
    /// Its model, which is a part of the map.
    pub const MODEL: f32 = 4.0;
    /// Something dead, which stops fewer things.
    pub const CORPSE: f32 = 5.0;
}

/// `SUPERCONTENTS_`: what is at a place.
pub mod contents {
    /// A wall.
    pub const SOLID: i32 = 0x1;
    /// Somebody.
    pub const BODY: i32 = 0x20;
    /// Somebody dead.
    pub const CORPSE: i32 = 0x40;
    /// What only stops players.
    pub const PLAYER_CLIP: i32 = 0x100;
    /// What only stops monsters.
    pub const MONSTER_CLIP: i32 = 0x200;
}

/// The lowest and the highest corner of a box.
pub type Area = (Vec3, Vec3);

/// An area that has everything in it.
pub const EVERYWHERE: Area = ([-999_999_999.0; 3], [999_999_999.0; 3]);

/// How much larger monsters are for missiles, in each direction.
pub const MISSILE_MARGIN: f32 = 15.0;

/// Which contents stop something, unless the game chose others. `solid` is `None` for
/// something that isn't an entity.
pub fn stopped_by(solid: Option<f32>, is_monster: impl FnOnce() -> bool) -> i32 {
    const USUAL: i32 = contents::SOLID | contents::BODY;
    match solid {
        Some(solid::SLIDE_BOX) if is_monster() => USUAL | contents::MONSTER_CLIP,
        Some(solid::SLIDE_BOX) => USUAL | contents::PLAYER_CLIP,
        Some(solid::CORPSE | solid::TRIGGER) => USUAL,
        _ => USUAL | contents::CORPSE,
    }
}

/// What an entity is made of, as long as it has no model.
pub fn body(solid: f32) -> i32 {
    if solid == solid::CORPSE {
        contents::CORPSE
    } else {
        contents::BODY
    }
}

/// Whether a trace of this kind can hit an entity.
pub fn can_be_hit(kind: i32, solid: f32) -> bool {
    // What isn't a number counts as solid, as in C.
    let is_solid = solid >= solid::BOX || solid.is_nan();
    is_solid && (kind != kind::NO_MONSTERS || solid == solid::MODEL)
}

/// Where to look for things that something may hit on its way. `size` is its box, or more.
pub fn area(start: Vec3, end: [f64; 3], (mins, maxs): Area) -> Area {
    // Not `min` and `max`, which differ if one of them isn't a number.
    let low = |i: usize| {
        let start = f64::from(start[i]);
        if start < end[i] { start } else { end[i] }
    };
    let high = |i: usize| {
        let start = f64::from(start[i]);
        if start > end[i] { start } else { end[i] }
    };
    (
        core::array::from_fn(|i| (low(i) + f64::from(mins[i]) - 1.0) as f32),
        core::array::from_fn(|i| (high(i) + f64::from(maxs[i]) + 1.0) as f32),
    )
}

/// The same for something without a size that doesn't move.
pub fn beside(point: Vec3) -> Area {
    (point.map(|x| x - 1.0), point.map(|x| x + 1.0))
}

/// The smallest box that has two others in it.
pub fn around(a: Area, b: Area) -> Area {
    let low = |a: f32, b: f32| if a < b { a } else { b };
    let high = |a: f32, b: f32| if a > b { a } else { b };
    (
        core::array::from_fn(|i| low(a.0[i], b.0[i])),
        core::array::from_fn(|i| high(a.1[i], b.1[i])),
    )
}

/// The entity that moves. All of these are numbers of entities, except the group.
#[derive(Clone, Copy, Debug)]
pub struct Mover {
    /// Its own number.
    pub number: i32,
    /// Who it belongs to, or 0.
    pub owner: i32,
    /// The members of a group don't collide. 0 is none.
    pub group: i32,
}

impl Mover {
    /// Whether it doesn't collide with another entity because of who they are.
    #[inline(always)]
    pub fn ignores(&self, number: i32, owner: i32, group: impl FnOnce() -> i32) -> bool {
        number == self.number
            || number == self.owner
            || owner == self.number
            || (self.group != 0 && self.group == group())
    }
}

/// How a model may be turned, which decides how large the box around it has to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Not at all.
    None,
    /// Only around the vertical axis.
    Yaw,
    /// In any way.
    Any,
}

impl Turn {
    /// From its angles and how fast they change.
    pub fn new(angles: Vec3, speed: Vec3) -> Self {
        let turns = |i: usize| angles[i] != 0.0 || speed[i] != 0.0;
        if turns(0) || turns(2) {
            Self::Any
        } else if turns(1) {
            Self::Yaw
        } else {
            Self::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_things_are_not_hit() {
        for (solid, expected) in [
            (0.0, [false, false]),
            (solid::TRIGGER, [false, false]),
            (solid::BOX, [true, false]),
            (solid::MODEL, [true, true]),
            (solid::CORPSE, [true, false]),
            (f32::NAN, [true, false]),
        ] {
            assert_eq!(
                [0, kind::NO_MONSTERS].map(|kind| can_be_hit(kind, solid)),
                expected
            );
        }
    }

    #[test]
    fn relatives_are_ignored() {
        let mover = Mover {
            number: 5,
            owner: 6,
            group: 7,
        };
        assert!(mover.ignores(5, 0, || 0));
        assert!(mover.ignores(6, 0, || 0));
        assert!(mover.ignores(8, 5, || 0));
        assert!(mover.ignores(8, 0, || 7));
        assert!(!mover.ignores(8, 6, || 8));
        assert!(!Mover { group: 0, ..mover }.ignores(8, 0, || 0));
    }

    #[test]
    fn areas_have_a_margin() {
        let size = ([-1.0; 3], [2.0; 3]);
        let area = area([0.0, 10.0, 0.0], [5.0, 5.0, 0.0], size);
        assert_eq!(area, ([-2.0, 3.0, -2.0], [8.0, 13.0, 3.0]));
        assert_eq!(around(area, ([0.0; 3], [9.0; 3])).1, [9.0, 13.0, 9.0]);
    }

    #[test]
    fn models_that_turn_need_more_space() {
        let turn = |angles, speed| Turn::new(angles, speed);
        assert_eq!(turn([0.0; 3], [0.0, -0.0, 0.0]), Turn::None);
        assert_eq!(turn([0.0, 90.0, 0.0], [0.0; 3]), Turn::Yaw);
        assert_eq!(turn([0.0, 90.0, 0.0], [0.0, 0.0, 1.0]), Turn::Any);
        assert_eq!(turn([1.0, 0.0, 0.0], [0.0; 3]), Turn::Any);
    }

    #[test]
    fn different_things_stop_at_different_contents() {
        let monster = || true;
        assert_eq!(stopped_by(Some(solid::SLIDE_BOX), monster), 0x221);
        assert_eq!(stopped_by(Some(solid::SLIDE_BOX), || false), 0x121);
        assert_eq!(stopped_by(Some(solid::CORPSE), monster), 0x21);
        assert_eq!(stopped_by(Some(solid::TRIGGER), monster), 0x21);
        assert_eq!(stopped_by(Some(solid::MODEL), monster), 0x61);
        assert_eq!(stopped_by(None, monster), 0x61);
    }
}
