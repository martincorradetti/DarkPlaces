//! Replaces `sv_ents_nq.c`; declared in `protocol.h`.

use core::ffi::c_int;

use dp_net::entity::EntityState;
use dp_net::netquake::Update;

use crate::message::Message;
use crate::program::{Field, Program, server_program};
use crate::{engine, raw, server};

/// Tells a client about the entities that it sees, for Quake's own protocol and its
/// relatives. Stops when `maxsize` bytes are used, and starts with the first entity again
/// the next time (see `KNOWN_BUGS.md`). Returns whether there was space for any.
///
/// # Safety
///
/// `msg` must be a message that can be written, and `states` readable for `numstates`
/// pointers to states of entities that the server has. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrameQuake_WriteFrame(
    msg: *mut Message,
    maxsize: c_int,
    numstates: c_int,
    states: *const *const EntityState,
) -> bool {
    let protocol = server::protocol();
    let program = server_program();
    let mut success = false;
    // SAFETY: the caller guarantees this. Each entity has a baseline.
    unsafe {
        for &state in raw::slice(states, raw::length(numstates)) {
            let state = &*state;
            let entity = (*program).entities.add(state.number.into());
            // Those with this function are sent in another way.
            if Program::integer(program, entity, Field::SendEntity) != 0 {
                continue;
            }
            let baseline = &(*(*entity).private).baseline;
            let update = Update::new(state, baseline, protocol);
            let length = update.bytes().len() as c_int;
            if (*msg).size + length > maxsize {
                break;
            }
            let start = (*msg).size;
            Message::append(msg, update.bytes());
            success = true;
            if engine::developer_networkentities.integer >= 2 {
                let size = (*msg).size - start;
                Program::report_update(program, state.number, size, update.flags);
            }
        }
    }
    success
}
