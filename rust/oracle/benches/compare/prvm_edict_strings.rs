use std::ffi::{c_char, c_int};
use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::program::Program;
use dp_ffi::prvm_edict_strings::*;
use dp_oracle::prvm_edict_strings::*;

use crate::Bench;

const KNOWN: c_int = 0x4000_0000;
/// How many texts of the engine there are.
const TEXTS: usize = 500;

pub fn run(bench: &Bench) {
    let texts: Vec<String> = (0..TEXTS).map(|i| format!("text {i}\0")).collect();
    let text = |number: usize| texts[number].as_ptr().cast::<c_char>();
    // SAFETY: only this thread uses the program, and all texts stay until the end.
    unsafe {
        oracle_text_settings(false, false);
        let p = oracle_fresh_program(0);
        (*p).strings = c"one two".as_ptr().cast_mut();
        (*p).strings_size = 8;
        (*p).pool = oracle_pool();
        for number in 0..TEXTS {
            c_PRVM_SetEngineString(p, text(number));
        }
        for _ in 0..100 {
            c_PRVM_SetTempString(p, text(3), 6);
        }
        let numbers: Vec<c_int> = (0..300)
            .map(|i| match i % 3 {
                0 => i % 8,
                1 => 8 + i,
                _ => KNOWN + i,
            })
            .collect();
        type Get = unsafe extern "C" fn(*mut Program, c_int) -> *const c_char;
        let get = |f: Get| {
            for &number in &numbers {
                black_box(f(p, number));
            }
        };
        bench.compare(
            "PRVM_GetString, 300",
            &mut || get(c_PRVM_GetString),
            &mut || get(PRVM_GetString),
        );

        type Engine = unsafe extern "C" fn(*mut Program, *const c_char) -> c_int;
        let engine = |f: Engine| {
            for number in (0..TEXTS).step_by(50) {
                black_box(f(p, text(number)));
            }
        };
        bench.compare(
            "PRVM_SetEngineString, 500 known",
            &mut || engine(c_PRVM_SetEngineString),
            &mut || engine(PRVM_SetEngineString),
        );

        let long = [&[b'a'; 200][..], &[0]].concat();
        type Temporary = unsafe extern "C" fn(*mut Program, *const c_char, usize) -> c_int;
        let temporary = |f: Temporary| {
            for i in 0..100 {
                black_box(f(p, long.as_ptr().cast(), 100 + i % 2 * 100));
            }
            (*p).temporary_strings.size = 0;
        };
        bench.compare(
            "PRVM_SetTempString, 100",
            &mut || temporary(c_PRVM_SetTempString),
            &mut || temporary(PRVM_SetTempString),
        );

        type Allocate = unsafe extern "C" fn(*mut Program, usize, *mut *mut c_char) -> c_int;
        type Free = unsafe extern "C" fn(*mut Program, c_int);
        let strings = |allocate: Allocate, free: Free| {
            let numbers: [c_int; 50] = std::array::from_fn(|_| allocate(p, 20, null_mut()));
            for number in numbers {
                free(p, number);
            }
        };
        bench.compare(
            "PRVM_AllocString and FreeString, 50",
            &mut || strings(c_PRVM_AllocString, c_PRVM_FreeString),
            &mut || strings(PRVM_AllocString, PRVM_FreeString),
        );
        oracle_fresh_program(0);
    }
}
