//! Replaces `mdfour.c`; declared in `mdfour.h` and `common.h`.
//!
//! `mdfour_begin`, `mdfour_update` and `mdfour_result` are left out on purpose.
//! Nothing outside `mdfour.c` calls them, and calling `mdfour_update` twice
//! gives a wrong digest, because it pads the message every time.

use core::ffi::{c_int, c_uint, c_void};

use dp_hash::md4;

use crate::raw;

/// MD4 of `n` bytes, written to the 16 bytes at `out`.
///
/// # Safety
///
/// `input` must be null or readable for `n` bytes, and `out` writable for 16.
/// They may overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mdfour(out: *mut u8, input: *const u8, n: c_int) {
    // SAFETY: same contract as this function. The borrow ends before the write.
    let digest = md4::digest(unsafe { raw::bytes(input, raw::length(n)) });
    // SAFETY: the caller guarantees 16 writable bytes; byte arrays need no alignment.
    unsafe { out.cast::<[u8; 16]>().write(digest) };
}

/// The four words of the MD4 digest combined with exclusive or.
///
/// # Safety
///
/// `buffer` must be null or readable for `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Com_BlockChecksum(buffer: *mut c_void, length: c_int) -> c_uint {
    // SAFETY: same contract as this function.
    let digest = md4::digest(unsafe { raw::bytes(buffer.cast(), raw::length(length)) });
    digest.chunks_exact(4).fold(0, |sum, word| {
        sum ^ c_uint::from_ne_bytes([word[0], word[1], word[2], word[3]])
    })
}

/// MD4 of `len` bytes, written to the 16 bytes at `outbuf`.
///
/// # Safety
///
/// As for [`mdfour`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Com_BlockFullChecksum(buffer: *mut c_void, len: c_int, outbuf: *mut u8) {
    // SAFETY: same contract as this function.
    unsafe { mdfour(outbuf, buffer.cast(), len) }
}
