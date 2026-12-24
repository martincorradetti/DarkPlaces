use std::cell::Cell;
use std::ffi::c_int;

use dp_ffi::cl_ents4::EntityFrame4_CL_ReadFrame;
use dp_ffi::com_ents4::EntityFrame4_FreeDatabase;
use dp_net::entity::EntityState;
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents4::*;
use dp_oracle::cl_ents5::oracle_view_skeletons;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::oracle_message;
use dp_oracle::console;

use crate::Bench;

pub fn run(bench: &Bench) {
    // 200 entities, a quarter of which have moved. Each frame refers to the last one.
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
    let mut data = vec![0; 8]; // the numbers of the frames
    data.extend([1, 0]);
    for i in 0..50_u16 {
        data.extend((i * 4 + 1).to_le_bytes());
        // Three coordinates, an angle and a frame.
        data.extend([0x97, 1]);
        for x in [f32::from(i), 100.0, 24.0] {
            data.extend(x.to_le_bytes());
        }
        data.extend([i as u8, 7]);
    }
    data.extend([0, 0x80, 200, 0]);
    // SAFETY: only this thread uses the client, and the message has these bytes.
    unsafe {
        let marks = [1; 256];
        let marks = marks.as_ptr();
        oracle_view(256, 256, 5, 2.0, old.as_ptr(), marks, marks);
        oracle_view_skeletons(2.0, false);
        oracle_set_verbosity(0);
        let frame = Cell::new(-1_i32);
        let run = |data: &mut Vec<u8>, read: unsafe extern "C" fn()| {
            data[..4].copy_from_slice(&frame.get().to_le_bytes());
            frame.set((frame.get() + 1) & 0x3fff_ffff);
            data[4..8].copy_from_slice(&frame.get().to_le_bytes());
            let message = &raw mut cl_message;
            let length = data.len() as c_int;
            oracle_message(message, data.as_mut_ptr(), length, false);
            (*message).size = length;
            read();
            console();
        };
        let (mut a, mut b) = (data.clone(), data);
        bench.compare(
            "EntityFrame4_CL_ReadFrame, 200 entities",
            &mut || run(&mut a, c_EntityFrame4_CL_ReadFrame),
            &mut || run(&mut b, EntityFrame4_CL_ReadFrame),
        );
        let history = oracle_take_history4();
        if !history.is_null() {
            EntityFrame4_FreeDatabase(history); // there is none if the benchmark was left out
        }
        oracle_free_view();
    }
}
