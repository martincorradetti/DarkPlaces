//! Replaces `cl_ents_nq.c`; declared in `protocol.h`.

use core::ffi::{c_char, c_int, c_void};

use dp_net::entity::{ACTIVE_NETWORK, EntityState, MAX_ENTITIES};
use dp_net::message::{Protocol, Reader};
use dp_net::netquake::{self, Header};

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
struct Entities {
    /// The first of `space` entities. They are `stride` bytes apart, more than the size of
    /// [`Entity`].
    first: *mut c_void,
    stride: usize,
    space: c_int,
    /// How many there are.
    count: *mut c_int,
    /// For each of [`MAX_ENTITIES`]: whether it exists.
    active: *mut u8,
    /// For each of [`MAX_ENTITIES`]: whether it came with Quake's protocols.
    known: *mut u8,
    /// The last of those, or 0.
    last_known: *mut c_int,
    /// When the server sent the last message.
    time: f64,
    protocol: c_int,
}

impl Entities {
    fn get() -> Self {
        // SAFETY: only the thread of the client uses it.
        unsafe { Bridge_Entities() }
    }

    /// The entity with this number, which has to be less than `space`.
    fn entity(&self, number: usize) -> *mut Entity {
        debug_assert!(number < raw::length(self.space));
        self.first.wrapping_byte_add(number * self.stride).cast()
    }
}

unsafe extern "C" {
    static mut cl_message: Message;
    fn Host_Error(format: *const c_char, ...) -> !;
    /// Makes space for an entity. The others get a new place.
    fn CL_ExpandEntities(number: c_int);
    /// Decides how an entity moves from its previous to its current state.
    fn CL_MoveLerpEntityStates(entity: *mut Entity);
    // This is in `rust/bridge_common.c`.
    fn Bridge_Entities() -> Entities;
}

/// Reads something from the message of the server.
///
/// # Safety
///
/// There must be a message, which nothing else uses.
unsafe fn read<T>(read: impl FnOnce(&mut Reader) -> T) -> T {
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

/// Reads an update of an entity, in Quake's own protocol or one of its relatives. `bits`
/// are its first flags.
///
/// # Safety
///
/// The client must be reading a message, and have entities. This leaves with `longjmp` if
/// the message is damaged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrameQuake_ReadEntity(bits: c_int) {
    // SAFETY: the caller guarantees this. The number is checked before anything uses it,
    // and there are no references when other functions are called.
    unsafe {
        let mut client = Entities::get();
        let protocol = Protocol(client.protocol);
        let header = read(|message| Header::read(message, bits, protocol));
        let number = header.number;
        if number >= MAX_ENTITIES as c_int {
            Host_Error(
                c"EntityFrameQuake_ReadEntity: entity number (%i) >= MAX_EDICTS (%i)".as_ptr(),
                number,
                MAX_ENTITIES as c_int,
            );
        }
        if number < 1 {
            Host_Error(
                c"EntityFrameQuake_ReadEntity: invalid entity number (%i)".as_ptr(),
                number,
            );
        }
        if *client.count <= number {
            *client.count = number + 1;
            if number >= client.space {
                CL_ExpandEntities(number);
                client = Entities::get();
            }
        }

        let place = number as usize;
        *client.known.add(place) = 1;
        *client.last_known = number.max(*client.last_known);
        let entity = client.entity(place);
        let old = if header.is_delta() {
            &(*entity).current
        } else {
            &(*entity).baseline
        };
        let state = read(|message| header.read_state(message, old, client.time));
        (*entity).previous = (*entity).current;
        (*entity).current = state;
        if state.active == ACTIVE_NETWORK {
            CL_MoveLerpEntityStates(entity);
            *client.active.add(place) = 1;
        }

        if cl_message.bad_read {
            Host_Error(c"EntityFrameQuake_ReadEntity: read error".as_ptr());
        }
    }
}

/// Removes the entities that the last message didn't have.
///
/// # Safety
///
/// The client must have entities, which nothing else uses.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrameQuake_ISeeDeadEntities() {
    let client = Entities::get();
    let last = client.last_known;
    // SAFETY: the caller guarantees this, and only known entities are used, which exist.
    unsafe {
        let is_new = |number: usize| {
            *client.active.add(number) != 0 && (*client.entity(number)).current.time == client.time
        };
        let forget = |number: usize| {
            *client.active.add(number) = 0;
            (*client.entity(number)).current = EntityState {
                number: number as u16,
                ..EntityState::DEFAULT
            };
        };
        let known = raw::slice_mut(client.known, MAX_ENTITIES);
        netquake::forget_missing(known, &mut *last, is_new, forget);
    }
}
