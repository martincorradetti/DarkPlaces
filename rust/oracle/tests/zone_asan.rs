//! AddressSanitizer has to know which bytes of the memory system the engine must not use. This needs
//! a program that is linked with it, so it is a feature of its own:
//!
//! ```sh
//! cargo test --release --features memory_asan --test zone_asan
//! ```
#![cfg(feature = "memory_asan")]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::hint::black_box;
use std::process::Command;
use std::ptr::{null, null_mut};

use dp_ffi::zone::*;
use dp_oracle::zone::*;

/// What the other process does, or nothing.
const MISTAKE: &str = "ORACLE_MEMORY_MISTAKE";
/// Of the header, in front of the data.
const HEADER: usize = 56;
/// Of the size in the header, which `Mem_Size` reads.
const SIZE: usize = 32;

unsafe extern "C" {
    fn __asan_address_is_poisoned(address: *const c_void) -> c_int;
    /// The sanitizer watches what this does.
    fn memcpy(to: *mut c_void, from: *const c_void, count: usize) -> *mut c_void;
}

/// What the tests stand in for has memory that it never frees.
#[unsafe(no_mangle)]
extern "C" fn __asan_default_options() -> *const c_char {
    c"detect_leaks=0".as_ptr()
}

fn start(mode: &'static CStr) {
    let options = [c"darkplaces", c"-memdebug", mode, c"-memguard", c"Zone"];
    let mut arguments: Vec<_> = options.iter().map(|text| text.as_ptr()).collect();
    arguments.push(null());
    let arguments = arguments.leak();
    // SAFETY: nothing uses the memory system now, and the list stays.
    unsafe {
        oracle_set_arguments(5, arguments.as_ptr());
        Memory_Init();
        Memory_Init_Commands();
    }
}

fn block(old: *mut u8, size: usize) -> *mut u8 {
    // SAFETY: the pool and the block exist.
    unsafe { _Mem_Alloc(zonemempool, old.cast(), size, 16, c"made.c".as_ptr(), 3) }.cast()
}

fn free(data: *mut u8) {
    // SAFETY: the block exists.
    unsafe { _Mem_Free(data.cast(), c"freed.c".as_ptr(), 4) };
}

/// Whether the program may use a byte at this distance from the data.
fn is_allowed(data: *mut u8, place: isize) -> bool {
    // SAFETY: any address may be asked for.
    unsafe { __asan_address_is_poisoned(data.wrapping_offset(place).cast()) == 0 }
}

fn uses(data: *mut u8, size: usize) {
    for place in 0..size {
        assert!(is_allowed(data, place as isize), "{place} of {size}");
    }
}

#[test]
fn only_data_can_be_used() {
    for mode in [c"strict", c"guard"] {
        start(mode);
        for size in [1, 7, 8, 24, 100, 5000] {
            let data = block(null_mut(), size);
            uses(data, size);
            let front = -(HEADER as isize);
            for place in front..0 {
                // The sanitizer only knows whether the first bytes of 8 can be used.
                let is_size = (front + SIZE as isize..front + SIZE as isize + 8).contains(&place);
                assert_eq!(is_allowed(data, place), is_size, "{place} of {size}");
            }
            let behind = if mode == c"guard" {
                size.next_multiple_of(16)
            } else {
                // The sanitizer can't forbid the start of 8 bytes if the end is allowed.
                (size + 5 + 32) / 8 * 8
            };
            for place in size..behind {
                assert!(!is_allowed(data, place as isize), "{place} of {size}");
            }

            // The engine can still do everything with the block.
            let larger = block(data, size + 30);
            uses(larger, size + 30);
            // SAFETY: the check of everything only reads.
            unsafe { _Mem_CheckSentinelsGlobal(c"test.c".as_ptr(), 1) };
            free(larger);
            if mode == c"strict" {
                for place in front..(size + 30) as isize {
                    assert!(!is_allowed(larger, place), "{place} of {size}");
                }
            }
            // SAFETY: as above.
            unsafe { _Mem_CheckSentinelsGlobal(c"test.c".as_ptr(), 1) };
        }
    }
}

/// Memory that the system gets back can be used for something else.
#[test]
fn nothing_stays_forbidden() {
    let mut mistake = Command::new(std::env::current_exe().unwrap());
    mistake.args(["mistake", "--exact", "--nocapture"]);
    let output = mistake.env(MISTAKE, "none").output().unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
}

#[test]
fn mistakes_are_reported() {
    for name in ["past", "freed"] {
        let mut mistake = Command::new(std::env::current_exe().unwrap());
        mistake.args(["mistake", "--exact", "--nocapture"]);
        let output = mistake.env(MISTAKE, name).output().unwrap();
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{name}: {text}");
        let wanted = "AddressSanitizer: use-after-poison";
        assert!(text.contains(wanted), "{name}: {text}");
    }
}

/// Not a test by itself: the other processes run this.
#[test]
fn mistake() {
    let Ok(name) = std::env::var(MISTAKE) else {
        return;
    };
    start(c"strict");
    let data = block(null_mut(), 24);
    let mut bytes = [0_u8; 25];
    // The compiler replaces calls if it knows the number of bytes.
    // SAFETY: the sanitizer ends the process before a mistake has an effect.
    unsafe {
        match &name[..] {
            "past" => _ = memcpy(bytes.as_mut_ptr().cast(), data.cast(), black_box(25)),
            "freed" => {
                free(data);
                memcpy(data.cast(), bytes.as_ptr().cast(), black_box(1));
            }
            _ => {
                // More than what is kept, so that the system uses the same memory again.
                for i in 0..3000 {
                    let data = block(null_mut(), 100_000 + i % 7);
                    free(data);
                    let other = vec![0_u8; 100_100];
                    memcpy(
                        bytes.as_mut_ptr().cast(),
                        other.as_ptr().add(99_000).cast(),
                        25,
                    );
                }
                free(data);
                return;
            }
        }
    }
    println!("not stopped, {bytes:?}");
}
