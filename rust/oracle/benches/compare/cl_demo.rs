use core::ffi::c_void;

use dp_ffi::cl_demo::*;
use dp_ffi::message::Message;
use dp_oracle::cl_demo::*;
use dp_oracle::console;
use dp_oracle::files::with_files;
use dp_oracle::sv_save::{oracle_try_command, oracle_written};

use crate::Bench;

const CAPACITY: usize = 512;

type Init = unsafe extern "C" fn();
type Stop = unsafe extern "C" fn(*mut c_void);

/// Files and messages only cost what the made-up engine takes for them.
pub fn run(bench: &Bench) {
    let mut buffer = [0_u8; CAPACITY];
    let mut start =
        move |init: Init, stop_playback: Init, stop: Stop, words: &[&core::ffi::CStr]| {
            let list: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
            let data = buffer.as_mut_ptr();
            // SAFETY: nothing else uses the client, and the message exists as long as this.
            unsafe {
                oracle_new_client(init, stop_playback, stop, data, CAPACITY as i32);
                oracle_try_command(
                    oracle_known_command(list[0]),
                    list.len() as i32,
                    list.as_ptr(),
                );
            }
            console();
        };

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
    start(CL_Demo_Init, CL_StopPlayback, CL_Stop_f, &[c"record", c"x"]);
    // SAFETY: a demo is recorded.
    unsafe {
        bench.compare(
            "CL_WriteDemoMessage",
            &mut || {
                c_CL_WriteDemoMessage(&message);
                oracle_written(&mut 0);
            },
            &mut || {
                CL_WriteDemoMessage(&message);
                oracle_written(&mut 0);
            },
        );
        CL_Stop_f(core::ptr::null_mut());
    }

    // Four messages to join the game, others for ten seconds, and the end.
    let mut demo = b"-1\n".to_vec();
    for i in 0..205 {
        let kind = match i {
            0..4 => 1,
            204 => 2,
            _ => 3,
        };
        demo.extend(100_u32.to_le_bytes());
        demo.extend([0; 12]);
        demo.extend([kind; 100]);
    }
    let files = [(c"x.dem", Some(&demo[..]))];
    for (name, command) in [
        ("a demo at normal speed", c"playdemo"),
        ("a demo at full speed", c"timedemo"),
    ] {
        let mut play = |init, stop_playback, stop, read: Init| {
            with_files(&files, || {
                start(init, stop_playback, stop, &[command, c"x"]);
                // SAFETY: as above.
                unsafe {
                    while oracle_demo_state() & 2 != 0 {
                        oracle_move_client(0.05, 1.0, &[0.0; 3]);
                        read();
                    }
                }
                console();
            });
        };
        // Both use the same client, but not at the same time.
        let play = core::cell::RefCell::new(&mut play);
        bench.compare(
            name,
            &mut || {
                let read = c_CL_ReadDemoMessage;
                play.borrow_mut()(c_CL_Demo_Init, c_CL_StopPlayback, c_CL_Stop_f, read);
            },
            &mut || {
                play.borrow_mut()(CL_Demo_Init, CL_StopPlayback, CL_Stop_f, CL_ReadDemoMessage);
            },
        );
    }
}
