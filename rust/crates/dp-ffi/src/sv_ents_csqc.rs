//! Replaces `sv_ents_csqc.c`; declared in `protocol.h`.

use core::ffi::{CStr, c_int};

use dp_net::shared::{self, Loss, Sender, SharedEntities};

use crate::message::Message;
use crate::program::{ARGUMENT, Field, Global, Program, RETURN, server_program};
use crate::server::Client;
use crate::{engine, raw};

/// `svc_csqcentities`
const START: c_int = 58;
/// Where the second argument of a function is.
const SECOND_ARGUMENT: usize = ARGUMENT + 3;
const NO_FUNCTION: &CStr = c"Null SendEntity\n";

unsafe extern "C" {
    fn MSG_WriteByte(message: *mut Message, value: c_int);
    fn MSG_WriteShort(message: *mut Message, value: c_int);
    static mut sv_sendentities_csqc_randomize_order: engine::Setting;

    // These two are in `rust/bridge_common.c`.
    fn Bridge_Receiver(entity: *mut c_int) -> *mut Client;
    fn Bridge_MaxClients() -> c_int;
}

/// The server, while it writes a message for a client. Whoever makes one guarantees that
/// all of this is valid, and that nothing else uses it meanwhile. Only
/// [`send`](Sender::send) runs code that changes it.
struct Server {
    program: *mut Program,
    client: *mut Client,
    /// The entity that the client sees everything from.
    viewer: c_int,
    message: *mut Message,
}

/// Whether the game sends an entity itself.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn is_shared(program: *mut Program, entity: usize) -> bool {
    // SAFETY: the caller guarantees this, and the number is checked.
    unsafe {
        let space = raw::length((*program).max_entities);
        entity < space
            && Program::integer(program, (*program).entities.add(entity), Field::SendEntity) != 0
    }
}

impl Sender for Server {
    fn entities(&mut self) -> &mut SharedEntities {
        // SAFETY: the client is valid. This borrows `self`, so nobody else has it, and it
        // ends before the game runs.
        unsafe { &mut (*self.client).shared }
    }

    fn entity_count(&self) -> i32 {
        // SAFETY: the program is loaded.
        unsafe { (*self.program).entity_count }
    }

    fn is_shared(&self, entity: usize) -> bool {
        // SAFETY: as above.
        unsafe { is_shared(self.program, entity) }
    }

    fn size(&self) -> i32 {
        // SAFETY: the message is valid.
        unsafe { (*self.message).size }
    }

    fn rewind(&mut self, size: i32) {
        // SAFETY: as above.
        unsafe {
            (*self.message).size = size;
            (*self.message).overflowed = false;
        }
    }

    fn write_start(&mut self) {
        // SAFETY: as above. This may leave with `longjmp`, which is fine here.
        unsafe { MSG_WriteByte(self.message, START) };
    }

    fn write_number(&mut self, number: u16) {
        // SAFETY: as above.
        unsafe { MSG_WriteShort(self.message, number.into()) };
    }

    fn send(&mut self, entity: usize, changes: i32) -> bool {
        // SAFETY: the program is loaded and has this entity. The function can change
        // everything, and leave with `longjmp`, but there are no references to anything.
        unsafe {
            let program = self.program;
            let place = (*program).entities.add(entity);
            let function = Program::integer(program, place, Field::SendEntity);
            let globals = (*program).globals;
            (*self.message).may_overflow = true;
            globals.add(ARGUMENT).cast::<c_int>().write(self.viewer);
            globals.add(SECOND_ARGUMENT).write(changes as f32);
            let current = (*program).global_places[Global::Current as usize] as usize;
            globals.add(current).cast::<c_int>().write(entity as c_int);
            ((*program).execute)(program, function, NO_FUNCTION.as_ptr());
            (*self.message).may_overflow = false;
            (*program).globals.add(RETURN).read() != 0.0
        }
    }

    fn written(&mut self, entity: usize, start: i32, changes: i32) {
        // SAFETY: only this thread changes settings, and the entity is one of the
        // program's.
        unsafe {
            if engine::developer_networkentities.integer >= 2 {
                let size = self.size() - start;
                Program::report_update(self.program, entity as u16, size, changes);
            }
        }
    }

    fn random(&mut self) -> i32 {
        // SAFETY: no conditions.
        unsafe { engine::rand() }
    }
}

/// Marks what a client was told in a frame that got lost, so that it is sent again.
///
/// # Safety
///
/// `client` must be a client of the server, whose program is loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrameCSQC_LostFrame(client: *mut Client, framenum: c_int) {
    // SAFETY: the caller guarantees this. Nothing here runs code of the game.
    unsafe {
        let entities = &mut (*client).shared;
        match entities.lose(framenum) {
            Loss::Handled { misplaced } => {
                let text = c"CSQC entity DB encountered a frame from the past when recovering from PL...?\n";
                for _ in 0..misplaced {
                    engine::Con_Printf(text.as_ptr());
                }
            }
            Loss::TooOld {
                known: [oldest, newest],
            } => {
                engine::Con_DPrintf(
                    c"CSQC entity DB: lost a frame too early to do any handling (resending ALL)...\n"
                        .as_ptr(),
                );
                engine::Con_DPrintf(c"Lost frame = %d\n".as_ptr(), framenum);
                engine::Con_DPrintf(c"Entity DB = %d to %d\n".as_ptr(), oldest, newest);
                let program = server_program();
                entities.lose_everything(|entity| is_shared(program, entity));
            }
        }
    }
}

/// Lets the game tell the current client about the entities that it sends itself, in at
/// most `maxsize` bytes. What doesn't fit waits for the next frame. Returns whether there
/// was anything to tell.
///
/// # Safety
///
/// `msg` must be a message that can be written, `numbers` readable for `numnumbers`
/// numbers of entities that the server has, and there must be a current client. This runs
/// code of the game, and may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrameCSQC_WriteFrame(
    msg: *mut Message,
    maxsize: c_int,
    numnumbers: c_int,
    numbers: *const u16,
    framenum: c_int,
) -> bool {
    // SAFETY: the caller guarantees this. The numbers aren't used any more when code of
    // the game runs.
    unsafe {
        let mut viewer = 0;
        let mut server = Server {
            program: server_program(),
            client: Bridge_Receiver(&mut viewer),
            viewer: 0,
            message: msg,
        };
        server.viewer = viewer;
        let visible = raw::slice(numbers, raw::length(numnumbers));
        let players = raw::length(Bridge_MaxClients());
        let shuffle = sv_sendentities_csqc_randomize_order.integer != 0;
        shared::write_frame(&mut server, maxsize, visible, framenum, players, shuffle)
    }
}
