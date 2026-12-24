use std::ffi::c_int;

use dp_ffi::com_ents::*;
use dp_ffi::message::Message;
use dp_ffi::program::Entity;
use dp_ffi::server::Client;
use dp_ffi::sv_ents::*;
use dp_net::entity::EntityState;
use dp_oracle::com_ents::c_EntityFrame_AckFrame;
use dp_oracle::com_ents4::{oracle_pool, oracle_set_verbosity};
use dp_oracle::com_msg::oracle_message;
use dp_oracle::protocol::*;
use dp_oracle::sv_ents::*;
use dp_oracle::sv_ents_csqc::*;
use dp_oracle::sv_ents_nq::*;
use dp_oracle::world::{oracle_free_program, oracle_program};

use crate::Bench;

type WriteUpdate = unsafe extern "C" fn(*const EntityState, *mut Message, *const EntityState);
type Write = unsafe extern "C" fn(*mut Client, *mut Entity, *mut Message, c_int);

pub fn run(bench: &Bench) {
    // 60 entities that a player sees. Most have moved, some have other changes.
    let old: Vec<_> = (0..60_u16)
        .map(|i| EntityState {
            number: i * 5 + 1,
            active: 1,
            model: 3,
            ..EntityState::DEFAULT
        })
        .collect();
    let states: Vec<_> = (0..60_u16)
        .zip(&old)
        .map(|(i, &old)| EntityState {
            origin: [f32::from(i) * 8.5, 100.0, 24.0],
            angles: [0.0, f32::from(i % 4) * 90.0, 0.0],
            frame: i % 3,
            effects: i32::from(i % 10 == 0),
            light: [i / 50; 4],
            ..old
        })
        .collect();
    let mut data = vec![0; 30_000];
    let list: Vec<_> = states.iter().map(std::ptr::from_ref).collect();
    let list = list.as_ptr();
    // SAFETY: the program has all the entities, the message has enough space, and only this
    // thread uses them.
    unsafe {
        let program = oracle_program(400);
        oracle_use_program(program);
        for number in 0..400 {
            oracle_set_entity(number, 0, 1, &EntityState::DEFAULT);
        }
        oracle_set_verbosity(0);
        oracle_set_protocol(6);
        let mut message: Message = std::mem::zeroed();
        oracle_message(&mut message, data.as_mut_ptr(), 30_000, false);
        let message = &raw mut message;
        let update = |write: WriteUpdate| {
            (*message).size = 0;
            for (state, old) in states.iter().zip(&old) {
                write(state, message, old);
            }
        };
        bench.compare(
            "EntityState_WriteUpdate",
            &mut || update(c_EntityState_WriteUpdate),
            &mut || update(EntityState_WriteUpdate),
        );

        let d = EntityFrame_AllocDatabase(oracle_pool());
        let frame = |rust: bool| {
            (*message).size = 0;
            if rust {
                write_frame(message, d, 60, list, 1);
            } else {
                c_EntityFrame_WriteFrame(message, 30_000, d, 60, list, 1);
            }
            c_EntityFrame_AckFrame(d, (*d).history.latest);
        };
        bench.compare("EntityFrame_WriteFrame", &mut || frame(false), &mut || {
            frame(true)
        });
        EntityFrame_FreeDatabase(d);

        // Without a database, this is mostly the choice of the entities.
        let clients = oracle_clients();
        let client = clients.cast::<Client>().add(1);
        oracle_use_client(client);
        oracle_set_sight(0, 1, 0.2);
        oracle_set_protocol(11);
        let entity = (*program).entities.add(3);
        let choose = |write: Write| {
            (*message).size = 0;
            write(client, entity, message, 30_000);
        };
        for (name, count) in [("60 entities", 60), ("no entities", 0)] {
            oracle_share(clients, message, 5, 400, 4, 0, 0, 0, true);
            oracle_sight(5, states.as_ptr(), count, 1, 0, 0, true, true);
            bench.compare(
                &format!("SV_WriteEntitiesToClient {name}"),
                &mut || choose(c_SV_WriteEntitiesToClient),
                &mut || choose(SV_WriteEntitiesToClient),
            );
        }
        oracle_use_client(std::ptr::null_mut());
        oracle_free_clients(clients);
        oracle_free_program(program);
    }
}
