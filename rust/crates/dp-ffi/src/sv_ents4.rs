//! Replaces `sv_ents4.c`; declared in `protocol.h`.
//!
//! A frame of protocol DP4 is what has changed since the reference, the last frame that
//! arrived. All entities take part, whether they are visible or not, in ascending order.
//! If there isn't enough space, the next frame goes on with the rest.

use core::ffi::c_int;

use dp_net::entity::{ACTIVE_NETWORK, EntityState};

use crate::database4::Database;
use crate::engine::{self, Con_Printf};
use crate::message::Message;
use crate::program::{Field, Program, server_program};
use crate::raw;

/// `svc_entities`, the number of the message.
const ENTITIES: u8 = 57;
/// Marks the number of an entity that is gone. On its own, it ends the list.
const GONE: u16 = 0x8000;
/// More than enough for one entity.
const UPDATE_SIZE: usize = 128;

unsafe extern "C" {
    /// The state of an entity in the reference frame.
    fn EntityFrame4_GetReferenceEntity(d: *mut Database, number: c_int) -> *mut EntityState;
    /// Adds a state to the current commit.
    fn EntityFrame4_AddCommitEntity(d: *mut Database, s: *const EntityState);
    /// Appends the number of an entity and what has changed, or nothing.
    fn EntityState_WriteUpdate(
        ent: *const EntityState,
        msg: *mut Message,
        delta: *const EntityState,
    );
}

/// Sends a frame to a client. Returns whether there was space for one, in the message
/// and among the commits.
///
/// # Safety
///
/// `msg` must be a message that can be written, `d` a database, and `states` readable for
/// `numstates` pointers to states of entities that the server has, by ascending number.
/// This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_WriteFrame(
    msg: *mut Message,
    maxsize: c_int,
    d: *mut Database,
    numstates: c_int,
    states: *const *const EntityState,
) -> bool {
    let program = server_program();
    // SAFETY: the caller guarantees the arguments, and each entity has all fields. `d` is
    // never borrowed while C code uses it.
    unsafe {
        if (*msg).size + 24 > maxsize {
            return false;
        }
        let commits = &mut (*d).commits;
        let Some(commit) = commits.iter_mut().find(|commit| commit.count == 0) else {
            return false;
        };
        let frame = (*d).latest_frame.wrapping_add(1);
        commit.frame = frame;
        (*d).current = commit;
        (*d).latest_frame = frame;

        let reference = (*d).reference.frame;
        Message::append(msg, &[ENTITIES]);
        Message::append(msg, &reference.to_le_bytes());
        Message::append(msg, &frame.to_le_bytes());
        if engine::developer_networkentities.integer >= 10 {
            report(d);
        }

        let count = (*program).max_entities;
        let first = match (*d).current_entity {
            number if (1..count).contains(&number) => number,
            _ => 1,
        };
        Message::append(msg, &(first as u16).to_le_bytes());
        (*d).current_entity = 1;

        let mut visible = raw::slice(states, raw::length(numstates)).iter().peekable();
        let mut absent = EntityState::DEFAULT;
        let mut bytes = [0; UPDATE_SIZE];
        let mut number = first;
        while number < count {
            // Those with this function are sent in another way.
            let entity = (*program).entities.add(number as usize);
            if Program::integer(program, entity, Field::SendEntity) != 0 {
                number += 1;
                continue;
            }
            let old = EntityFrame4_GetReferenceEntity(d, number);
            let mut update = Message {
                may_overflow: false,
                overflowed: false,
                data: bytes.as_mut_ptr(),
                capacity: UPDATE_SIZE as c_int,
                size: 0,
                position: 0,
                bad_read: false,
            };
            while visible
                .next_if(|state| c_int::from((***state).number) < number)
                .is_some()
            {}
            // C looks behind the end of the list here (bug 8 in `KNOWN_BUGS.md`).
            let state: *const EntityState = match visible.peek() {
                Some(&&state) if c_int::from((*state).number) == number => {
                    EntityState_WriteUpdate(state, &mut update, old);
                    state
                }
                _ => {
                    absent.number = number as u16;
                    if (*old).active == ACTIVE_NETWORK {
                        let gone = (number as u16 | GONE).to_le_bytes();
                        Message::append(&mut update, &gone);
                    }
                    &absent
                }
            };
            // The end of the list needs four bytes.
            if (*msg).size + update.size > maxsize - 4 {
                break;
            }
            EntityFrame4_AddCommitEntity(d, state);
            if update.size != 0 {
                engine::SZ_Write(msg.cast(), update.data, update.size);
            }
            number += 1;
        }
        (*d).current_entity = number;
        Message::append(msg, &GONE.to_le_bytes());
        Message::append(msg, &(number as u16).to_le_bytes());
        (*d).current = core::ptr::null_mut();
        true
    }
}

/// Prints what a new frame is based on.
///
/// # Safety
///
/// `d` must be a database.
unsafe fn report(d: *const Database) {
    // SAFETY: the caller guarantees this, and the values fit the formats.
    unsafe {
        let d = &*d;
        let reference = d.reference.frame;
        Con_Printf(
            c"send svc_entities num:%i ref:%i (database: ref:%i commits:".as_ptr(),
            d.latest_frame,
            reference,
            reference,
        );
        for commit in d.commits.iter().filter(|commit| commit.count != 0) {
            Con_Printf(c" %i".as_ptr(), commit.frame);
        }
        engine::Con_Print(c")\n".as_ptr());
    }
}
