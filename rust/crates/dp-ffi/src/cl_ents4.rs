//! Replaces `cl_ents4.c`; declared in `protocol.h`.

use core::ffi::{c_int, c_void};
use core::ptr::null_mut;

use dp_net::entity::{ACTIVE_NETWORK, EntityState};

use crate::client::{CL_ExpandEntities, CL_MoveLerpEntityStates, Entities, read, report_change};
use crate::database4::Database;
use crate::engine::{self, Con_Print, Con_Printf};
use crate::message::Message;

/// Marks the number of an entity that is gone. On its own, it announces the last number.
const GONE: u16 = 0x8000;

unsafe extern "C" {
    static mut cl_message: Message;
    /// Remembers to tell the server that this frame has arrived.
    fn CL_NewFrameReceived(number: c_int);
    fn EntityFrame4_AllocDatabase(pool: *mut c_void) -> *mut Database;
    fn EntityFrame4_ResetDatabase(d: *mut Database);
    /// Moves the reference to a frame. Returns 0 if it isn't known.
    fn EntityFrame4_AckFrame(d: *mut Database, number: c_int, is_server: c_int) -> c_int;
    /// The state of an entity in the reference frame.
    fn EntityFrame4_GetReferenceEntity(d: *mut Database, number: c_int) -> *mut EntityState;
    /// Adds a state to the current commit.
    fn EntityFrame4_AddCommitEntity(d: *mut Database, s: *const EntityState);
    fn EntityState_ReadExtendBits() -> c_int;
    /// Reads these parts of an entity.
    fn EntityState_ReadFields(e: *mut EntityState, bits: u32);
}

/// Reads a frame of protocol DP4: what has changed for a range of entities since the
/// reference, a frame that has arrived.
///
/// # Safety
///
/// The client must be reading a message, and have entities.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame4_CL_ReadFrame() {
    // SAFETY: the caller guarantees this. Entities are used after there is space for them,
    // and nothing is borrowed when other functions are called. Errors leave this function
    // over its frame, which has nothing to drop.
    unsafe {
        let mut client = Entities::get();
        let verbosity = engine::developer_networkentities.integer;
        let place = client.history4.cast::<*mut Database>();
        if (*place).is_null() {
            *place = EntityFrame4_AllocDatabase(client.pool);
        }
        let d = *place;
        let old_frame = read(|message| message.long());
        let frame = read(|message| message.long());
        CL_NewFrameReceived(frame);
        let mut number = usize::from(read(|message| message.short()) as u16);
        if verbosity >= 10 {
            report(d, frame, old_frame);
        }
        let mut is_useless = EntityFrame4_AckFrame(d, old_frame, 0) == 0;
        if is_useless {
            Con_Print(c"EntityFrame4_CL_ReadFrame: reference frame invalid (VERY BAD ERROR), this update will be skipped\n".as_ptr());
        }
        (*d).current = null_mut();
        let commits = &mut (*d).commits;
        for commit in commits.iter_mut().filter(|commit| commit.count == 0) {
            commit.frame = frame;
            (*d).current = commit;
        }
        if (*d).current.is_null() {
            Con_Printf(
                c"EntityFrame4_CL_ReadFrame: error while decoding frame %i: database full, reading but not storing this update\n".as_ptr(),
                frame,
            );
            is_useless = true;
        }

        let mut is_last = false;
        while !is_last && !cl_message.bad_read {
            let mut mark = read(|message| message.short()) as u16;
            if mark == GONE {
                is_last = true;
                mark = read(|message| message.short()) as u16;
            }
            let is_gone = mark & GONE != 0;
            let changed = usize::from(mark & !GONE);
            let entity = changed as c_int;
            if *client.count <= entity && !is_gone {
                *client.count = entity + 1;
                if entity >= client.space {
                    CL_ExpandEntities(entity);
                    client = Entities::get();
                }
            }

            // Those in between haven't changed since the reference. The last number isn't an
            // entity of this frame.
            let end = if is_last { changed } else { changed + 1 };
            while number < end {
                let place = number;
                number += 1;
                let entity = place as c_int;
                let is_updated = place == changed && !is_gone;
                if is_useless || entity >= *client.count {
                    if is_updated {
                        // Nobody needs this, but the rest of the message comes after it.
                        let mut state = (*client.entity(place)).current;
                        EntityState_ReadFields(&mut state, EntityState_ReadExtendBits() as u32);
                    }
                    continue;
                }
                let known = client.entity(place);
                let state = &raw mut (*known).current;
                state.copy_to_nonoverlapping(&raw mut (*known).previous, 1);
                state.copy_from_nonoverlapping(EntityFrame4_GetReferenceEntity(d, entity), 1);
                if is_updated {
                    if verbosity >= 2 {
                        Con_Printf(c"entity %i: update\n".as_ptr(), entity);
                    }
                    (*state).active = ACTIVE_NETWORK;
                    EntityState_ReadFields(state, EntityState_ReadExtendBits() as u32);
                } else if place == changed {
                    if verbosity >= 2 {
                        Con_Printf(c"entity %i: remove\n".as_ptr(), entity);
                    }
                    *state = EntityState::DEFAULT;
                } else if verbosity >= 4 {
                    Con_Printf(c"entity %i: copy\n".as_ptr(), entity);
                }
                let is_active = (*state).active == ACTIVE_NETWORK;
                *client.active.add(place) = is_active.into();
                (*state).time = client.time;
                (*state).number = place as u16;
                if is_active {
                    CL_MoveLerpEntityStates(known);
                }
                EntityFrame4_AddCommitEntity(d, state);
                report_change(known, entity);
            }
        }
        (*d).current = null_mut();
        if is_useless {
            EntityFrame4_ResetDatabase(d);
        }
    }
}

/// Prints what a frame is based on.
///
/// # Safety
///
/// `d` must be a database.
unsafe fn report(d: *const Database, frame: c_int, old_frame: c_int) {
    // SAFETY: the caller guarantees this, and the values fit the formats.
    unsafe {
        let d = &*d;
        Con_Printf(
            c"recv svc_entities num:%i ref:%i database: ref:%i commits:".as_ptr(),
            frame,
            old_frame,
            d.reference.frame,
        );
        for commit in d.commits.iter().filter(|commit| commit.count != 0) {
            Con_Printf(c" %i".as_ptr(), commit.frame);
        }
        Con_Print(c"\n".as_ptr());
    }
}
