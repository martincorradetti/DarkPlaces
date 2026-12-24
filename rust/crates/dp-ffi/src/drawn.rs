//! `entity_render_t`, what the client draws, for all modules that read or write it.
//!
//! The fields that no Rust code uses yet are only here for their size. The oracle
//! compares the layout with what the C compiler makes of the header.

use core::ffi::{c_int, c_void};

use dp_math::matrix::Matrix;
use dp_math::vector::Vec3;
use dp_net::entity::FrameBlend;

use crate::model::Model;
use crate::program::FramePart;

/// Vertices that were calculated for this frame, in memory and on the graphics card.
#[repr(C)]
#[derive(Debug)]
struct Cache {
    vertices: *mut f32,
    buffer: *mut c_void,
    offset: c_int,
}

/// `decalsystem_t`: marks on the surface.
#[repr(C)]
#[derive(Debug)]
pub struct Decals {
    model: *mut Model,
    updated: f64,
    counts: [c_int; 2],
    parts: [*mut c_void; 6],
}

/// `entity_render_t`: what the client draws for an entity.
#[repr(C)]
#[derive(Debug)]
pub struct Drawn {
    /// Where it is.
    pub matrix: Matrix,
    /// The opposite of that.
    pub inverse: Matrix,
    /// How opaque it is.
    pub alpha: f32,
    /// Its size, where 1 is that of the model.
    pub scale: f32,
    /// How much further away it is for the order of transparent things.
    pub transparent_offset: f32,
    /// Null if it isn't drawn.
    pub model: *mut Model,
    /// The number of the entity. Those of the client's program come after all that a server
    /// can have.
    pub number: c_int,
    shirt_and_pants: [Vec3; 2],
    /// `EF_` bits.
    pub effects: c_int,
    more_effects: c_int,
    /// Which skin of the model it has.
    pub skin: c_int,
    /// `RENDER_` bits.
    pub flags: c_int,
    /// Multiplied with the color of the model.
    pub color: Vec3,
    /// The same for parts that glow.
    pub glow: Vec3,
    /// The animations of its model that are mixed.
    pub animations: [FrameBlend; 4],
    /// Since when it has this model.
    pub changed: f64,
    /// Its box in the world.
    pub mins: Vec3,
    /// The highest corner of that.
    pub maxs: Vec3,
    /// The frames of its model that are mixed.
    pub frames: [FramePart; 8],
    /// Its bones (`skeleton_t`), or null.
    pub skeleton: *const c_void,
    caches: [Cache; 4],
    // Not a `Cache`, because C puts the next number right behind it.
    bone_cache: [*mut c_void; 2],
    bone_cache_place: [c_int; 2],
    /// Light from everywhere, if the program chooses it.
    pub ambient_light: Vec3,
    /// Light from a direction.
    pub diffuse_light: Vec3,
    /// That direction.
    pub light_direction: Vec3,
    /// Where it is lit as if it was there.
    pub light_origin: Vec3,
    lighting: [Vec3; 12],
    lighting_choices: [bool; 3],
    /// Whether it can have marks.
    pub allows_decals: c_int,
    /// Marks on it.
    pub decals: Decals,
    last_seen: f64,
    /// Numbers for the formulas in its shaders.
    pub wave_parameters: [f32; 4],
}
