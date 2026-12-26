use std::hint::black_box;

use dp_ffi::program::{ARGUMENT, Program, RETURN};
use dp_ffi::prvm_cmds_buffers::*;
use dp_oracle::prvm_cmds_buffers::*;
use dp_oracle::prvm_edict_strings::oracle_fresh_program;

use crate::Bench;

type Builtin = unsafe extern "C" fn(*mut Program);

/// How many texts a list has.
const COUNT: usize = 100;

pub fn run(bench: &Bench) {
    let mut texts = vec![0];
    let places: Vec<usize> = (0..COUNT)
        .map(|i| {
            let place = texts.len();
            texts.extend(format!("setting_{}_{i}\0", i * 7919 % 101).bytes());
            place
        })
        .collect();
    let pattern = texts.len();
    texts.extend(b"*_77*\0");
    let glue = texts.len();
    texts.extend(b" \0");
    let mut globals = [0.0; 40];
    let globals = globals.as_mut_ptr();
    // SAFETY: only this thread uses the program, and all texts stay until the end.
    unsafe {
        let p = oracle_fresh_program(0);
        oracle_start_lists(p, globals);
        (*p).strings = texts.as_mut_ptr().cast();
        (*p).strings_size = texts.len() as i32;
        let call = |f: Builtin, values: &[f32]| {
            for (i, value) in values.iter().enumerate() {
                *globals.add(ARGUMENT + i * 3) = *value;
            }
            (*p).argument_count = values.len() as i32;
            (*p).temporary_strings.size = 0;
            f(p);
            black_box(*globals.add(RETURN));
        };
        let text = |place: usize| f32::from_bits(place as u32);
        call(VM_buf_create, &[]);
        call(VM_buf_create, &[]);
        let fill = |f: Builtin| {
            for (i, &place) in places.iter().enumerate() {
                call(f, &[0.0, i as f32, text(place)]);
            }
        };
        fill(VM_bufstr_set);
        bench.compare(
            "VM_bufstr_set, 100",
            &mut || fill(c_VM_bufstr_set),
            &mut || fill(VM_bufstr_set),
        );
        let read = |f: Builtin| (0..COUNT).for_each(|i| call(f, &[0.0, i as f32]));
        bench.compare(
            "VM_bufstr_get, 100",
            &mut || read(c_VM_bufstr_get),
            &mut || read(VM_bufstr_get),
        );
        let find = [0.0, text(pattern), 0.0];
        bench.compare(
            "VM_bufstr_find, 100",
            &mut || call(c_VM_bufstr_find, &find),
            &mut || call(VM_bufstr_find, &find),
        );
        let join = [0.0, text(glue)];
        bench.compare(
            "VM_buf_implode, 100",
            &mut || call(c_VM_buf_implode, &join),
            &mut || call(VM_buf_implode, &join),
        );
        // Each time from the other order.
        let sort = |f: Builtin| {
            call(f, &[0.0, 0.0, 1.0]);
            call(f, &[0.0, 0.0, 0.0]);
        };
        bench.compare(
            "VM_buf_sort, 100 twice",
            &mut || sort(c_VM_buf_sort),
            &mut || sort(VM_buf_sort),
        );
        let settings = [1.0, text(0)];
        bench.compare(
            "VM_buf_cvarlist, 8",
            &mut || call(c_VM_buf_cvarlist, &settings),
            &mut || call(VM_buf_cvarlist, &settings),
        );
        BufStr_Flush(p);
        (*p).strings_size = 0;
    }
    dp_oracle::console();
}
