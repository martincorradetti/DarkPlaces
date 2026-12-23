//! What a trace through the world has found.

use dp_geometry::polygon::Plane;
use dp_math::vector::{Vec3, dot};

use crate::brush::{add, sub};
use crate::sweep::{Contact, Exit, Limits};

/// The result of a trace, and what it should look for (`trace_t`). `T` says which
/// texture, `E` which entity.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trace<T, E> {
    /// It was in something solid all the time.
    pub all_solid: bool,
    /// It started in something solid.
    pub start_solid: bool,
    /// That was the world.
    pub world_start_solid: bool,
    /// That was a part of the map that can move, such as a door.
    pub model_start_solid: bool,
    /// It went through air. Only for some kinds of maps.
    pub in_open: bool,
    /// It went through a liquid. Only for some kinds of maps.
    pub in_water: bool,
    /// The part of the way until it hit something, or 1.
    pub fraction: f64,
    /// Where it ended.
    pub end: [f64; 3],
    /// The surface it hit.
    pub plane: Plane<f32>,
    /// What it hit.
    pub entity: E,
    /// Bits for the contents that count as solid.
    pub solid_contents: i32,
    /// Bits for contents to pass through, even if another bit makes them solid.
    pub skipped_contents: i32,
    /// Bits for materials to pass through.
    pub skipped_materials: i32,
    /// All contents at the start.
    pub start_contents: i32,
    /// The contents of what it hit.
    pub hit_contents: i32,
    /// The properties of the surface it hit.
    pub hit_surface_flags: i32,
    /// The texture it hit.
    pub hit_texture: T,
    /// Only for some kinds of maps.
    pub start_found: bool,
    /// If it started in something solid, how deep, as a negative number.
    pub start_depth: f64,
    /// The direction to get out.
    pub start_normal: [f64; 3],
    /// The texture there.
    pub start_texture: T,
}

impl<T: Copy + Default, E: Copy + Default> Trace<T, E> {
    /// A trace that hasn't hit anything.
    pub fn new() -> Self {
        Self {
            fraction: 1.0,
            ..Self::default()
        }
    }

    /// The limits for something that could be hit next.
    pub fn limits(&self, nudge: f32) -> Limits {
        Limits {
            nudge,
            fraction: self.fraction,
        }
    }

    /// Whether these contents with this material stop the trace.
    pub fn stops_at(&self, contents: i32, material: impl FnOnce() -> i32) -> bool {
        contents & self.solid_contents != 0
            && contents & self.skipped_contents == 0
            && (self.skipped_materials == 0 || material() & self.skipped_materials == 0)
    }

    /// Adds a contact with a brush that has these contents. `material` gives the bits
    /// for the material of a texture.
    #[inline]
    pub fn record(&mut self, contact: Contact<T>, contents: i32, material: impl Fn(T) -> i32) {
        match contact {
            Contact::Hit {
                fraction,
                normal,
                dist,
                texture,
                surface_flags,
            } => {
                if self.stops_at(contents, || material(texture)) {
                    self.fraction = fraction.into();
                    self.hit(Plane { normal, dist }, contents, surface_flags, texture);
                }
            }
            Contact::Inside { leaves, exit } => {
                self.start_contents |= contents;
                let texture = exit.texture.unwrap_or_default();
                if self.stops_at(contents, || material(texture)) {
                    // It looks as if this should be the other way round, but the
                    // game relies on what it gets.
                    self.start_inside(&exit, leaves);
                }
            }
        }
    }

    /// Sets what was hit.
    pub fn hit(&mut self, plane: Plane<f32>, contents: i32, surface_flags: i32, texture: T) {
        self.plane = plane;
        self.hit_contents = contents;
        self.hit_surface_flags = surface_flags;
        self.hit_texture = texture;
    }

    /// Notes that the trace started in something solid.
    pub fn start_inside(&mut self, exit: &Exit<T>, all_solid: bool) {
        self.start_solid = true;
        self.all_solid |= all_solid;
        self.plane = Plane::default();
        if self.start_depth > f64::from(exit.depth) {
            self.start_depth = exit.depth.into();
            self.start_normal = exit.normal.map(f64::from);
            self.start_texture = exit.texture.unwrap_or_default();
        }
    }

    /// Adds what another trace along the same way found. `entity` is what that one
    /// was for, and `is_map_model` whether it is a part of the map.
    pub fn combine(&mut self, other: &Self, entity: E, is_map_model: bool) {
        self.all_solid |= other.all_solid;
        if other.start_solid {
            self.model_start_solid |= is_map_model;
            self.start_solid = true;
            if self.fraction == 1.0 {
                self.entity = entity;
            }
            if self.start_depth > other.start_depth {
                self.start_depth = other.start_depth;
                self.start_normal = other.start_normal;
            }
        }
        // `in_open` isn't combined, because monsters use it to find out whether they
        // can see into water.
        self.in_water |= other.in_water;
        if other.fraction < self.fraction && dot(other.plane.normal, other.plane.normal) > 0.0 {
            self.fraction = other.fraction;
            self.end = other.end;
            self.entity = entity;
            let (contents, flags) = (other.hit_contents, other.hit_surface_flags);
            self.hit(other.plane, contents, flags, other.hit_texture);
        }
        self.start_contents |= other.start_contents;
    }
}

/// A way that was made longer, so that a trace also finds what is so close to the
/// end that it should stop before that.
#[derive(Clone, Copy, Debug)]
pub struct Extended {
    /// Where the trace starts.
    pub start: Vec3,
    /// Where the longer trace ends.
    pub end: Vec3,
    way: Vec3,
    scale: f32,
}

impl Extended {
    /// Makes the way longer by `extra`. A way without a length stays as it is.
    pub fn new(start: Vec3, end: Vec3, extra: f32) -> Self {
        let way = sub(end, start);
        let length = dot(way, way).sqrt();
        if length == 0.0 || extra == 0.0 {
            return Self {
                start,
                end,
                way,
                scale: 1.0,
            };
        }
        let scale = (length + extra) / length;
        Self {
            start,
            end: add(start, way.map(|x| scale * x)),
            way,
            scale,
        }
    }

    /// Turns the result for the longer way into the one for the actual way.
    pub fn finish<T: Default, E: Default>(&self, trace: &mut Trace<T, E>) {
        if trace.fraction != 1.0 {
            trace.fraction *= f64::from(self.scale);
            if trace.fraction > 1.0 {
                // Only the longer one hit it.
                trace.entity = E::default();
                trace.hit_surface_flags = 0;
                trace.hit_contents = 0;
                trace.hit_texture = T::default();
                trace.plane = Plane::default();
            }
        }
        trace.fraction = if trace.fraction >= 0.0 {
            if trace.fraction < 1.0 {
                trace.fraction
            } else {
                1.0
            }
        } else {
            0.0
        };
        trace.end = std::array::from_fn(|i| {
            f64::from(self.start[i]) + trace.fraction * f64::from(self.way[i])
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Test = Trace<Option<char>, Option<u32>>;

    const UP: Plane<f32> = Plane {
        normal: [0.0, 0.0, 1.0],
        dist: 5.0,
    };

    #[test]
    fn only_solid_things_stop_a_trace() {
        let mut trace = Test {
            solid_contents: 0b011,
            skipped_contents: 0b100,
            skipped_materials: 0b10,
            ..Test::new()
        };
        let hit = Contact::Hit {
            fraction: 0.5,
            normal: UP.normal,
            dist: UP.dist,
            texture: Some('x'),
            surface_flags: 9,
        };
        trace.record(hit, 0b1000, |_| 0);
        trace.record(hit, 0b0101, |_| 0);
        trace.record(hit, 0b0001, |_| 0b10);
        assert_eq!(trace.fraction, 1.0);
        trace.record(hit, 0b0001, |_| 0b01);
        assert_eq!((trace.fraction, trace.hit_texture), (0.5, Some('x')));
    }

    #[test]
    fn hits_beyond_the_actual_end_are_forgotten() {
        let way = Extended::new([0.0; 3], [10.0, 0.0, 0.0], 10.0);
        assert_eq!(way.end, [20.0, 0.0, 0.0]);
        for (fraction, end, texture) in [(0.25, 5.0, Some('x')), (0.75, 10.0, None)] {
            let mut trace = Test::new();
            trace.fraction = fraction;
            trace.hit(UP, 1, 0, Some('x'));
            way.finish(&mut trace);
            assert_eq!(trace.end, [end, 0.0, 0.0]);
            assert_eq!(trace.hit_texture, texture);
        }
    }

    #[test]
    fn the_closest_hit_wins() {
        let mut best = Test::new();
        for (fraction, entity) in [(0.5, 1), (0.25, 2), (0.75, 3)] {
            let mut trace = Test::new();
            trace.fraction = fraction;
            trace.hit(UP, 1, 0, None);
            best.combine(&trace, Some(entity), false);
        }
        assert_eq!((best.fraction, best.entity), (0.25, Some(2)));
    }
}
