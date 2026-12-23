use std::ffi::c_int;

use dp_ffi::com_ents4::*;
use dp_ffi::message::Message;
use dp_ffi::sv_ents4::EntityFrame4_WriteFrame;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::*;
use dp_oracle::com_msg::oracle_message;
use dp_oracle::protocol::oracle_set_protocol;
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::sv_ents4::*;
use dp_oracle::world::{oracle_free_program, oracle_program};

use crate::Bench;

type Write = unsafe extern "C" fn(
    *mut Message,
    c_int,
    *mut Database,
    c_int,
    *const *const EntityState,
) -> bool;
type Acknowledge = unsafe extern "C" fn(*mut Database, c_int, c_int) -> c_int;

pub fn run(bench: &Bench) {
    // A game with 400 entities, of which a player sees 60 that move in each frame.
    let states = [0.0, 8.5].map(|step| -> Vec<_> {
        (0..60_u16)
            .map(|i| EntityState {
                number: i * 5 + 1,
                active: 1,
                origin: [f32::from(i) * 8.5 + step, 100.0, 24.0],
                model: 3,
                ..EntityState::DEFAULT
            })
            .collect()
    });
    // C also reads the state behind the last one.
    let end = EntityState::DEFAULT;
    let lists = states.each_ref().map(|states| -> Vec<_> {
        let pointers = states.iter().chain([&end]).map(std::ptr::from_ref);
        pointers.collect()
    });
    let mut data = vec![0; 30_000];
    // SAFETY: the program has all the entities, the message has enough space, each frame
    // is acknowledged with the function of the same side, and only this thread uses them.
    unsafe {
        let program = oracle_program(400);
        oracle_use_program(program);
        for number in 0..400 {
            oracle_set_entity(number, 0, 1, &end);
        }
        oracle_set_verbosity(0);
        oracle_set_protocol(5);
        let c = c_EntityFrame4_AllocDatabase(oracle_pool());
        let rust = EntityFrame4_AllocDatabase(oracle_pool());
        let mut message: Message = std::mem::zeroed();
        oracle_message(&mut message, data.as_mut_ptr(), 30_000, false);
        let message = &raw mut message;
        let frame = |write: Write, acknowledge: Acknowledge, d: *mut Database| {
            (*message).size = 0;
            let list = &lists[(*d).latest_frame as usize % 2];
            write(message, 30_000, d, 60, list.as_ptr());
            acknowledge(d, (*d).latest_frame, 1);
        };
        bench.compare(
            "EntityFrame4_WriteFrame and ack",
            &mut || frame(c_EntityFrame4_WriteFrame, c_EntityFrame4_AckFrame, c),
            &mut || frame(EntityFrame4_WriteFrame, EntityFrame4_AckFrame, rust),
        );
        c_EntityFrame4_FreeDatabase(c);
        EntityFrame4_FreeDatabase(rust);
        oracle_free_program(program);
    }
}
