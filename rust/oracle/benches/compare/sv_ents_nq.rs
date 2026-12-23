use std::ffi::c_int;

use dp_ffi::message::Message;
use dp_ffi::sv_ents_nq::EntityFrameQuake_WriteFrame;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::oracle_message;
use dp_oracle::protocol::oracle_set_protocol;
use dp_oracle::sv_ents_nq::*;
use dp_oracle::world::{oracle_free_program, oracle_program};

use crate::Bench;

type Write = unsafe extern "C" fn(*mut Message, c_int, c_int, *const *const EntityState) -> bool;

pub fn run(bench: &Bench) {
    // 60 entities that a player sees. Most have moved, some have other changes.
    let states: Vec<_> = (0..60_u16)
        .map(|i| EntityState {
            number: i * 5 + 1,
            origin: [f32::from(i) * 8.5, 100.0, 24.0],
            angles: [0.0, f32::from(i % 4) * 90.0, 0.0],
            frame: i % 3,
            effects: i32::from(i % 10 == 0),
            model: 3,
            alpha: if i % 12 == 0 { 128 } else { 255 },
            ..EntityState::DEFAULT
        })
        .collect();
    let baseline = EntityState {
        model: 3,
        ..EntityState::DEFAULT
    };
    let pointers: Vec<_> = states.iter().map(std::ptr::from_ref).collect();
    let mut data = vec![0; 8_000];
    // SAFETY: the program has all the entities, the message has enough space, and only
    // this thread uses them.
    unsafe {
        let program = oracle_program(400);
        oracle_use_program(program);
        for state in &states {
            oracle_set_entity(state.number.into(), 0, 1, &baseline);
        }
        oracle_set_verbosity(0);
        for (name, protocol) in [("QUAKE", 11), ("QUAKEDP", 9)] {
            oracle_set_protocol(protocol);
            let mut message: Message = std::mem::zeroed();
            oracle_message(&mut message, data.as_mut_ptr(), 8_000, false);
            let message = &raw mut message;
            let write = |write: Write| {
                (*message).size = 0;
                write(message, 8_000, 60, pointers.as_ptr());
            };
            bench.compare(
                &format!("EntityFrameQuake_WriteFrame {name}"),
                &mut || write(c_EntityFrameQuake_WriteFrame),
                &mut || write(EntityFrameQuake_WriteFrame),
            );
        }
        oracle_free_program(program);
    }
}
