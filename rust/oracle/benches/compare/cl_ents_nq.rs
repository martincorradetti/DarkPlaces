use std::ffi::c_int;

use dp_ffi::cl_ents_nq::{EntityFrameQuake_ISeeDeadEntities, EntityFrameQuake_ReadEntity};
use dp_net::entity::EntityState;
use dp_net::message::Protocol;
use dp_net::netquake::Update;
use dp_oracle::cl_ents_nq::*;
use dp_oracle::com_msg::oracle_message;

use crate::Bench;

pub fn run(bench: &Bench) {
    // 60 entities that a player sees. Most have moved, some have other changes.
    let known = [1; 256];
    let states: Vec<_> = (0..256)
        .map(|number| {
            let state = EntityState {
                number,
                active: 1,
                model: 3,
                ..EntityState::DEFAULT
            };
            [state; 2]
        })
        .collect();
    for protocol in [Protocol::QUAKE, Protocol::QUAKEDP] {
        let mut data = Vec::new();
        for i in 0..60_u16 {
            let state = EntityState {
                number: i * 4 + 1,
                origin: [f32::from(i) * 8.5, 100.0, 24.0],
                angles: [0.0, f32::from(i % 4) * 90.0, 0.0],
                frame: i % 3,
                effects: i32::from(i % 10 == 0),
                model: 3,
                alpha: if i % 12 == 0 { 128 } else { 255 },
                ..EntityState::DEFAULT
            };
            data.extend(Update::new(&state, &states[0][0], protocol).bytes());
        }
        let name = if protocol == Protocol::QUAKE {
            "QUAKE"
        } else {
            "QUAKEDP"
        };
        let length = data.len() as c_int;
        // SAFETY: only this thread uses the client, and the message has these bytes.
        unsafe {
            oracle_view(
                256,
                256,
                protocol.0,
                2.0,
                states.as_ptr(),
                known.as_ptr(),
                known.as_ptr(),
            );
            let message = &raw mut cl_message;
            oracle_message(message, data.as_mut_ptr(), length, false);
            (*message).size = length;
            let run = |read: unsafe extern "C" fn(c_int), forget: unsafe extern "C" fn()| {
                (*message).position = 0;
                while (*message).position < length {
                    let first = *(*message).data.add((*message).position as usize);
                    (*message).position += 1;
                    read((first & 127).into());
                }
                forget();
            };
            bench.compare(
                &format!("EntityFrameQuake_ReadEntity {name}"),
                &mut || {
                    run(
                        c_EntityFrameQuake_ReadEntity,
                        c_EntityFrameQuake_ISeeDeadEntities,
                    )
                },
                &mut || {
                    run(
                        EntityFrameQuake_ReadEntity,
                        EntityFrameQuake_ISeeDeadEntities,
                    )
                },
            );
            oracle_free_view();
        }
    }
}
