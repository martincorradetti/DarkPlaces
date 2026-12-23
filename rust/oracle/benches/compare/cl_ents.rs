use std::ffi::c_int;

use dp_ffi::cl_ents::EntityFrame_CL_ReadFrame;
use dp_ffi::com_ents::EntityFrame_FreeDatabase;
use dp_net::entity::EntityState;
use dp_net::history::{FrameInfo, MAX_FRAMES};
use dp_oracle::cl_ents::*;
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents5::oracle_view_skeletons;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::oracle_message;
use dp_oracle::console;

use crate::Bench;

pub fn run(bench: &Bench) {
    // 100 entities that a player sees, half of which have moved.
    let active = [1; 256];
    let old: Vec<_> = (0..256)
        .map(|number| {
            [EntityState {
                number,
                active: 1,
                model: 3,
                ..EntityState::DEFAULT
            }; 2]
        })
        .collect();
    let header = |old: i32, new: i32| {
        let mut data = [old.to_le_bytes(), new.to_le_bytes()].concat();
        data.extend([0; 12]);
        data
    };
    let mut first = header(-1, 1);
    let mut second = header(1, 2);
    for i in 1..=100_u16 {
        let number = (i * 2).to_le_bytes();
        first.extend(number);
        first.extend([0x40, 3]); // the model
        if i % 2 == 0 {
            second.extend(number);
            // Three coordinates, an angle and a frame.
            second.extend([0x97, 1]);
            for x in [f32::from(i), 100.0, 24.0] {
                second.extend(x.to_le_bytes());
            }
            second.extend([i as u8, 7]);
        }
    }
    first.extend([255; 2]);
    second.extend([255; 2]);
    // SAFETY: only this thread uses the client, and the messages have these bytes.
    unsafe {
        let marks = active.as_ptr();
        oracle_view(256, 256, 8, 2.0, old.as_ptr(), marks, marks);
        oracle_view_skeletons(2.0, false);
        oracle_set_verbosity(0);
        let message = &raw mut cl_message;
        let read = |data: &mut Vec<u8>, read: unsafe extern "C" fn()| {
            let length = data.len() as c_int;
            oracle_message(message, data.as_mut_ptr(), length, false);
            (*message).size = length;
            read();
        };
        read(&mut first, EntityFrame_CL_ReadFrame);
        let d = oracle_history();
        // Only the frames in front of the states change.
        let start = d.cast::<[u8; 24 + MAX_FRAMES * size_of::<FrameInfo>()]>();
        let before = start.read();
        let run = |data: &mut Vec<u8>, function: unsafe extern "C" fn()| {
            start.write(before);
            read(data, function);
            console();
        };
        let (mut a, mut b) = (second.clone(), second);
        bench.compare(
            "EntityFrame_CL_ReadFrame, 100 entities",
            &mut || run(&mut a, c_EntityFrame_CL_ReadFrame),
            &mut || run(&mut b, EntityFrame_CL_ReadFrame),
        );
        EntityFrame_FreeDatabase(oracle_take_history());
        oracle_free_view();
    }
}
