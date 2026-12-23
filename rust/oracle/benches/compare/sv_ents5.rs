use std::ffi::c_int;
use std::ptr::null_mut;

use dp_ffi::message::Message;
use dp_ffi::sv_ents5::*;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::{oracle_pool, oracle_set_verbosity};
use dp_oracle::com_msg::oracle_message;
use dp_oracle::protocol::*;
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::sv_ents5::*;
use dp_oracle::world::{oracle_free_program, oracle_program};

use crate::Bench;

type Write = unsafe extern "C" fn(
    *mut Message,
    c_int,
    *mut Database,
    c_int,
    *const *const EntityState,
    c_int,
    u32,
    bool,
) -> bool;
type Answer = unsafe extern "C" fn(*mut Database, c_int);

pub fn run(bench: &Bench) {
    // A game with 512 entities, of which a player sees 120 that move in each frame. Half of
    // them have several animations.
    let states = [0.0, 8.5].map(|step| -> Vec<_> {
        (0..120_u16)
            .map(|i| {
                let mut state = EntityState {
                    number: i * 4 + 1,
                    active: 1,
                    origin: [f32::from(i) * 8.5 + step, 100.0, 24.0],
                    model: 3,
                    flags: if i % 2 == 0 { 128 } else { 0 },
                    ..EntityState::DEFAULT
                };
                state.blend[1].weight = step * 0.1;
                state
            })
            .collect()
    });
    let lists = states
        .each_ref()
        .map(|states| -> Vec<_> { states.iter().map(std::ptr::from_ref).collect() });
    let mut data = vec![0; 10_000];
    // SAFETY: the program has all the entities, the message has enough space, each frame is
    // answered with the function of the same side, and only this thread uses the server.
    unsafe {
        let program = oracle_program(512);
        oracle_use_program(program);
        for number in 0..512 {
            oracle_set_entity(number, 0, 1, &EntityState::DEFAULT);
        }
        oracle_set_verbosity(0);
        oracle_set_protocol(2);
        oracle_players(16);
        oracle_animated_models(0, 0, 10.0);
        let client = oracle_client(100, false);
        oracle_use_client(client);
        let c = c_EntityFrame5_AllocDatabase(oracle_pool());
        let rust = EntityFrame5_AllocDatabase(oracle_pool());
        let mut message: Message = std::mem::zeroed();
        oracle_message(&mut message, data.as_mut_ptr(), 10_000, false);
        let message = &raw mut message;
        let frame = |write: Write, answer: Answer, d: *mut Database, space: c_int| {
            (*message).size = 0;
            let list = &lists[(*d).latest_frame as usize % 2];
            write(message, space, d, 120, list.as_ptr(), 1, 0, false);
            answer(d, (*d).latest_frame);
        };
        // In a message as large as in a game on the internet, not everything fits.
        for (name, space) in [("all", 10_000), ("1400 bytes", 1_400)] {
            bench.compare(
                &format!("EntityFrame5_WriteFrame and ack, {name}"),
                &mut || frame(c_EntityFrame5_WriteFrame, c_EntityFrame5_AckFrame, c, space),
                &mut || frame(EntityFrame5_WriteFrame, EntityFrame5_AckFrame, rust, space),
            );
        }
        bench.compare(
            "EntityFrame5_WriteFrame and loss",
            &mut || {
                frame(
                    c_EntityFrame5_WriteFrame,
                    c_EntityFrame5_LostFrame,
                    c,
                    1_400,
                )
            },
            &mut || frame(EntityFrame5_WriteFrame, EntityFrame5_LostFrame, rust, 1_400),
        );
        c_EntityFrame5_FreeDatabase(c);
        EntityFrame5_FreeDatabase(rust);
        oracle_use_client(null_mut());
        oracle_free_client(client);
        oracle_free_program(program);
    }
}
