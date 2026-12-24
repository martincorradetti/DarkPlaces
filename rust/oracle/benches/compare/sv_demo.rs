use core::ptr::null_mut;

use dp_ffi::message::Message;
use dp_ffi::sv_demo::*;
use dp_oracle::console;
use dp_oracle::sv_demo::*;
use dp_oracle::sv_save::{oracle_new_game, oracle_written};

use crate::Bench;

/// Files only cost what the made-up engine takes for them, which is much less than what the
/// system takes for each write. C writes five times for each message, and Rust twice.
pub fn run(bench: &Bench) {
    let mut data = [7; 300];
    let message = Message {
        may_overflow: false,
        overflowed: false,
        data: data.as_mut_ptr(),
        capacity: 300,
        size: 300,
        position: 0,
        bad_read: false,
    };
    // SAFETY: nothing else uses the server.
    let client = unsafe {
        oracle_new_game(true, false, 1, 1, 2, 0.0);
        let (name, address) = (c"player".as_ptr(), c"127.0.0.1:26000".as_ptr());
        oracle_demo_player(0, name, address, false, &mut null_mut())
    };
    let clear = || {
        console();
        // SAFETY: only numbers.
        unsafe { oracle_written(&mut 0) };
    };
    // SAFETY: as above.
    unsafe {
        SV_StartDemoRecording(client, c"demo".as_ptr(), -1);
        bench.compare(
            "SV_WriteDemoMessage",
            &mut || {
                c_SV_WriteDemoMessage(client, &message, false);
                clear();
            },
            &mut || {
                SV_WriteDemoMessage(client, &message, false);
                clear();
            },
        );
        SV_StopDemoRecording(client);
        bench.compare(
            "a demo with a name",
            &mut || {
                c_SV_StartDemoRecording(client, c"demo".as_ptr(), -1);
                c_SV_WriteNetnameIntoDemo(client);
                c_SV_StopDemoRecording(client);
                clear();
            },
            &mut || {
                SV_StartDemoRecording(client, c"demo".as_ptr(), -1);
                SV_WriteNetnameIntoDemo(client);
                SV_StopDemoRecording(client);
                clear();
            },
        );
    }
}
