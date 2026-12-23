//! Replaces `cl_ents_nq.c`; declared in `protocol.h`.

use core::ffi::{c_char, c_int};

use dp_net::entity::{ACTIVE_NETWORK, EntityState, MAX_ENTITIES};
use dp_net::message::Protocol;
use dp_net::netquake::{self, Header};

use crate::client::{CL_ExpandEntities, CL_MoveLerpEntityStates, Entities, read};
use crate::message::Message;
use crate::raw;

unsafe extern "C" {
    static mut cl_message: Message;
    fn Host_Error(format: *const c_char, ...) -> !;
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
