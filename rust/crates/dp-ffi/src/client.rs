//! The entities of the client, for all modules that read what the server sends about them.

use core::ffi::{c_int, c_void};

#[cfg(any(feature = "cl_ents4", feature = "cl_ents5"))]
use dp_net::entity::ACTIVE_NETWORK;
use dp_net::entity::EntityState;
use dp_net::message::Reader;

#[cfg(any(feature = "cl_ents4", feature = "cl_ents5"))]
use crate::engine::{self, Con_Printf};
use crate::message::Message;
use crate::raw;

/// The start of `entity_t`, an entity that the client draws.
#[repr(C)]
#[derive(Debug)]
pub struct Entity {
    /// What its updates are compared with.
    pub baseline: EntityState,
    /// It moves from here,
    pub previous: EntityState,
    /// to here.
    pub current: EntityState,
}

/// `clientview_t` in `rust/bridge_common.c`: where the client keeps what it knows about
/// entities. The first is the world.
#[repr(C)]
#[derive(Debug)]
pub(crate) struct Entities {
    /// The first of `space` entities. They are `stride` bytes apart, more than the size of
    /// [`Entity`].
    pub first: *mut c_void,
    stride: usize,
    pub space: c_int,
    /// How many there are.
    pub count: *mut c_int,
    /// For each of [`MAX_ENTITIES`]: whether it exists.
    pub active: *mut u8,
    /// For each of [`MAX_ENTITIES`]: whether it came with Quake's protocols.
    pub known: *mut u8,
    /// The last of those, or 0.
    pub last_known: *mut c_int,
    /// When the server sent the last message.
    pub time: f64,
    pub protocol: c_int,
    /// The time of the client.
    pub now: f64,
    /// Where all memory comes from that is freed at the end of a level.
    pub pool: *mut c_void,
    /// The skeletons of entities, or null. Only `cl_ents5.rs` uses them.
    pub skeletons: *mut *mut c_void,
    /// The last movement of the player that the server knows about.
    pub move_sequence: *mut u32,
    /// `entityframe_database_t`, or null: what `cl_ents.rs` remembers.
    pub history: *mut *mut c_void,
    /// `entityframe4_database_t`, or null: what `cl_ents4.rs` remembers.
    pub history4: *mut *mut c_void,
}

impl Entities {
    pub fn get() -> Self {
        // SAFETY: only the thread of the client uses it.
        unsafe { Bridge_Entities() }
    }

    /// The entity with this number, which has to be less than `space`.
    pub fn entity(&self, number: usize) -> *mut Entity {
        debug_assert!(number < raw::length(self.space));
        self.first.wrapping_byte_add(number * self.stride).cast()
    }
}

unsafe extern "C" {
    static mut cl_message: Message;
    /// Makes space for an entity. The others get a new place.
    pub(crate) fn CL_ExpandEntities(number: c_int);
    /// Decides how an entity moves from its previous to its current state.
    pub(crate) fn CL_MoveLerpEntityStates(entity: *mut Entity);
    // This is in `rust/bridge_common.c`.
    fn Bridge_Entities() -> Entities;
}

/// The message of the server.
#[cfg(feature = "csprogs")]
pub(crate) fn message() -> *mut Message {
    &raw mut cl_message
}

/// Reads something from the message of the server.
///
/// # Safety
///
/// There must be a message, which nothing else uses.
pub(crate) unsafe fn read<T>(read: impl FnOnce(&mut Reader) -> T) -> T {
    let message = &raw mut cl_message;
    // SAFETY: the caller guarantees this. The first `size` bytes are readable.
    unsafe {
        let mut reader = Reader {
            bytes: raw::slice((*message).data, raw::length((*message).size)),
            position: raw::length((*message).position),
            bad: (*message).bad_read,
        };
        let result = read(&mut reader);
        (*message).position = reader.position as c_int;
        (*message).bad_read = reader.bad;
        result
    }
}

/// Prints whether an entity has come or gone, for `developer_networkentities 2`.
///
/// # Safety
///
/// `entity` must be readable, with this number.
#[cfg(any(feature = "cl_ents4", feature = "cl_ents5"))]
pub(crate) unsafe fn report_change(entity: *const Entity, number: c_int) {
    // SAFETY: the caller guarantees this. Only this thread changes the setting, and the
    // formats have one whole number.
    unsafe {
        let [new, old] = [(*entity).current.active, (*entity).previous.active];
        if engine::developer_networkentities.integer < 2 || new == old {
            return;
        }
        if new == ACTIVE_NETWORK {
            Con_Printf(c"entity #%i has become active\n".as_ptr(), number);
        } else if old != 0 {
            Con_Printf(c"entity #%i has become inactive\n".as_ptr(), number);
        }
    }
}
