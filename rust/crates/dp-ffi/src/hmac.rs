//! Replaces `hmac.c`; declared in `hmac.h`.

use core::ffi::c_int;
use core::ptr;

use dp_hash::hmac::{MAX_BLOCK, MAX_DIGEST};

use crate::raw;

/// `hashfunc_t`: writes the digest of `n` bytes at `input` to `out`.
pub type HashFunction = unsafe extern "C" fn(out: *mut u8, input: *const u8, n: c_int);

/// Signs a message with a key. Returns false, and does nothing, if the block or
/// digest size is negative or too large.
///
/// # Safety
///
/// `hfunc` must write `hlen` bytes for any input. `input` must be null or
/// readable for `n` bytes, `key` null or readable for `k`, and `out` writable for
/// `hlen`. `out` may overlap the others.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hmac(
    hfunc: HashFunction,
    hlen: c_int,
    hblock: c_int,
    out: *mut u8,
    input: *const u8,
    n: c_int,
    key: *const u8,
    k: c_int,
) -> bool {
    let (Ok(digest_len), Ok(block)) = (usize::try_from(hlen), usize::try_from(hblock)) else {
        return false;
    };
    if digest_len > MAX_DIGEST || block > MAX_BLOCK {
        return false;
    }
    let hash = |data: &[u8], digest: &mut [u8]| {
        // SAFETY: the caller guarantees that this writes `hlen` bytes, which is
        // how long all digests here are.
        unsafe { hfunc(digest.as_mut_ptr(), data.as_ptr(), data.len() as c_int) };
    };
    let mut digest = [0; MAX_DIGEST];
    let digest = &mut digest[..digest_len];
    // SAFETY: the caller guarantees both inputs. The borrows end before `out` is
    // written.
    unsafe {
        let key = raw::slice(key, raw::length(k));
        let message = raw::slice(input, raw::length(n));
        dp_hash::hmac::hmac(hash, block, key, message, digest);
        ptr::copy_nonoverlapping(digest.as_ptr(), out, digest_len);
    }
    true
}
