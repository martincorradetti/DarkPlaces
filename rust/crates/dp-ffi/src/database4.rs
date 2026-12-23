//! `entityframe4_database_t`, what a server and a client know about each other with
//! protocol DP4, for all modules that use it.

use core::ffi::{c_int, c_void};

use dp_net::entity::EntityState;
use dp_net::history::MAX_FRAMES;

/// The states of all entities in the reference frame, by number.
#[repr(C)]
#[derive(Debug)]
pub struct Reference {
    /// Where all memory comes from.
    pub pool: *mut c_void,
    /// The number of the frame, or -1.
    pub frame: c_int,
    /// How many states there is space for.
    pub capacity: c_int,
    /// The states.
    pub states: *mut EntityState,
}

/// Changes that a frame makes (`entity_database4_commit_t`). Without any it is
/// free to use.
#[repr(C)]
#[derive(Debug)]
pub struct Commit {
    /// The number of the frame.
    pub frame: c_int,
    /// How many states it has.
    pub count: c_int,
    /// How many there is space for.
    pub capacity: c_int,
    /// The states.
    pub states: *mut EntityState,
}

/// `entityframe4_database_t`. Every `states` is null or has room for `capacity`
/// states, all of them initialized, since pool memory is cleared.
#[repr(C)]
#[derive(Debug)]
pub struct Database {
    /// The last frame that has arrived.
    pub reference: Reference,
    /// Later ones, in any order.
    pub commits: [Commit; MAX_FRAMES],
    /// The one that is being written, or null.
    pub current: *mut Commit,
    /// The entity that the next frame starts with.
    pub current_entity: c_int,
    /// The number of the last frame.
    pub latest_frame: c_int,
}
