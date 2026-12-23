use std::ffi::{CString, c_char, c_int};
use std::hint::black_box;
use std::ptr;

use dp_ffi::utf8lib::*;
use dp_oracle::utf8lib::*;

use crate::Bench;

type GetCharacter = unsafe extern "C" fn(*const c_char, *mut *const c_char) -> c_int;

/// Reads a text to its end, as drawing does.
fn read(get: GetCharacter, text: &CString) {
    let mut at = text.as_ptr();
    // SAFETY: a string.
    while unsafe { get(at, &mut at) } != 0 {}
}

pub fn run(bench: &Bench) {
    // SAFETY: nothing else runs.
    unsafe { enable_utf8(true) };
    let english = "^7Player ^1one^7 was hit by the ^x0F8rocket^7 of player two. ".repeat(4);
    let mixed = "^7Größe ^1жизнь^7 大きい ^x0F8😀^7 naïve and plain text. ".repeat(4);
    for (name, text) in [("ASCII", english), ("mixed", mixed)] {
        let bytes = text.len();
        let text = CString::new(text).unwrap();
        let t = text.as_ptr();
        bench.compare(
            &format!("u8_getchar, {name}, {bytes} bytes"),
            &mut || read(c_u8_getchar_utf8_enabled, black_box(&text)),
            &mut || read(u8_getchar_utf8_enabled, black_box(&text)),
        );
        bench.compare(
            &format!("u8_strlen, {name}"),
            // SAFETY: a string.
            &mut || _ = black_box(unsafe { c_u8_strlen(black_box(t)) }),
            // SAFETY: a string.
            &mut || _ = black_box(unsafe { u8_strlen(black_box(t)) }),
        );
        bench.compare(
            &format!("u8_COM_StringLengthNoColors, {name}"),
            &mut || {
                // SAFETY: a string.
                let length = unsafe { c_u8_COM_StringLengthNoColors(t, 0, ptr::null_mut()) };
                black_box(length);
            },
            &mut || {
                // SAFETY: a string.
                let length = unsafe { u8_COM_StringLengthNoColors(t, 0, ptr::null_mut()) };
                black_box(length);
            },
        );
        let mut out = [0; 1024];
        let out = out.as_mut_ptr();
        bench.compare(
            &format!("u8_strpad_colorcodes, {name}"),
            // SAFETY: a buffer of this size and a string.
            &mut || _ = black_box(unsafe { c_u8_strpad_colorcodes(out, 1024, t, true, 200, 300) }),
            // SAFETY: as above.
            &mut || _ = black_box(unsafe { u8_strpad_colorcodes(out, 1024, t, true, 200, 300) }),
        );
    }
    let letters: Vec<c_int> = "Größe Жизнь plain TEXT Ελλάδα 大"
        .chars()
        .map(|c| c as c_int)
        .collect();
    bench.compare(
        &format!("u8_tolower, {} characters", letters.len()),
        &mut || {
            for &c in &letters {
                // SAFETY: takes any number.
                black_box(unsafe { c_u8_tolower(c) });
            }
        },
        &mut || {
            for &c in &letters {
                black_box(u8_tolower(c));
            }
        },
    );
    // SAFETY: nothing else runs.
    unsafe { enable_utf8(false) };
}
