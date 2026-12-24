use std::ffi::c_int;

use dp_ffi::cl_ents_qw::*;
use dp_net::entity::EntityState;
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents_qw::*;
use dp_oracle::cl_ents5::oracle_view_skeletons;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::oracle_message;

use crate::Bench;

pub fn run(bench: &Bench) {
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
    // 50 entities, half of which have moved.
    let mut first = Vec::new();
    let mut second = vec![1];
    for i in 0..50_u16 {
        let number = 40 + i * 3;
        // A frame.
        first.extend((number | 1 << 13).to_le_bytes());
        first.push(5);
        if i % 2 == 0 {
            // Three coordinates, an angle and a frame.
            second.extend((number | 0x3e00).to_le_bytes());
            second.extend([7, 100, i as u8, 200, 2, i as u8, 192, 0]);
        }
    }
    first.extend([0; 2]);
    second.extend([0; 2]);
    // Our own player with an angle, a velocity and a weapon.
    let own = [
        0, 0x1f, 1, 0, 8, 0, 8, 0, 8, 3, 13, 0x81, 0, 4, 0, 32, 13, 100, 0, 50, 0, 0, 0, 5,
    ];
    let mut client = Client {
        maxclients: 32,
        playerentity: 1,
        modelindex_player: 2,
        incoming_sequence: 1,
        outgoing_sequence: 2,
        validsequence: 0,
        deltasequence: [1; 64],
        stats: [0; 256],
        viewangles: [10.0, 20.0, 0.0],
        mpunchangle: [[0.0; 3]; 2],
        mpunchvector: [[0.0; 3]; 2],
        mvelocity: [[0.0; 3]; 2],
        mviewzoom: [1.0; 2],
        idealpitch: 0.0,
        roll: [2.0, 200.0],
    };
    // SAFETY: only this thread uses the client, and the messages have these bytes.
    unsafe {
        let marks = active.as_ptr();
        oracle_view(256, 256, 12, 2.0, old.as_ptr(), marks, marks);
        oracle_view_skeletons(2.0, false);
        oracle_set_verbosity(0);
        oracle_set_quakeworld(&client);
        let read = |data: &mut Vec<u8>, read: &dyn Fn()| {
            let message = &raw mut cl_message;
            let length = data.len() as c_int;
            oracle_message(message, data.as_mut_ptr(), length, false);
            (*message).size = length;
            read();
            assert!(!(*message).bad_read);
        };
        read(&mut first, &|| EntityFrameQW_CL_ReadFrame(false));
        client.incoming_sequence = 2;
        oracle_set_quakeworld(&client);
        let (mut a, mut b) = (second.clone(), second);
        bench.compare(
            "EntityFrameQW_CL_ReadFrame, 50 entities",
            &mut || read(&mut a, &|| c_EntityFrameQW_CL_ReadFrame(true)),
            &mut || read(&mut b, &|| EntityFrameQW_CL_ReadFrame(true)),
        );
        let (mut a, mut b) = (own.to_vec(), own.to_vec());
        bench.compare(
            "EntityStateQW_ReadPlayerUpdate",
            &mut || read(&mut a, &|| c_EntityStateQW_ReadPlayerUpdate()),
            &mut || read(&mut b, &|| EntityStateQW_ReadPlayerUpdate()),
        );
        c_EntityFrameQW_FreeDatabase(oracle_take_snapshots());
        oracle_free_view();
    }
}
