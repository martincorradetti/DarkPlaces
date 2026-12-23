use std::ffi::c_int;

use dp_ffi::cl_ents5::EntityFrame5_CL_ReadFrame;
use dp_net::entity::EntityState;
use dp_net::update5::{Scene, changes, describe};
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents5::*;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::oracle_message;
use dp_oracle::console;
use dp_oracle::sv_ents5::oracle_animated_models;

use crate::Bench;

pub fn run(bench: &Bench) {
    // 60 entities that a player sees. All have moved, some have other changes.
    let active = [1; 256];
    let old: Vec<_> = (0..256)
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
    let mut data = vec![0; 8]; // the numbers of the frame and of the last movement
    let scene = Scene {
        players: 4,
        time: 1.0,
        duration: |_, _| 0.1,
        bones: None,
    };
    for i in 0..60_u16 {
        let old = old[usize::from(i) * 4 + 1][0];
        let mut state = EntityState {
            origin: [f32::from(i) * 8.5, 100.0, 24.0],
            angles: [0.0, f32::from(i % 4) * 90.0, 0.0],
            frame: i % 3,
            flags: if i % 4 == 0 { 128 } else { 0 },
            alpha: if i % 12 == 0 { 128 } else { 255 },
            ..old
        };
        state.blend[1].weight = 0.5;
        data.extend(
            describe(&state, changes(&old, &state), &scene)
                .bytes()
                .unwrap(),
        );
    }
    data.extend([0, 0x80]);
    let length = data.len() as c_int;
    // SAFETY: only this thread uses the client, and the message has these bytes.
    unsafe {
        oracle_view(
            256,
            256,
            2,
            2.0,
            old.as_ptr(),
            active.as_ptr(),
            active.as_ptr(),
        );
        oracle_view_skeletons(2.0, false);
        oracle_animated_models(0, 0, 0.0);
        oracle_set_verbosity(0);
        let message = &raw mut cl_message;
        oracle_message(message, data.as_mut_ptr(), length, false);
        (*message).size = length;
        let run = |read: unsafe extern "C" fn()| {
            (*message).position = 0;
            read();
            console();
        };
        bench.compare(
            "EntityFrame5_CL_ReadFrame",
            &mut || run(c_EntityFrame5_CL_ReadFrame),
            &mut || run(EntityFrame5_CL_ReadFrame),
        );
        oracle_free_view();
    }
}
