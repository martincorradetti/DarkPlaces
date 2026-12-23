//! `hmac.c` against its Rust replacement, both with the original MD4 and with
//! hash functions of other sizes.

use std::ffi::c_int;

use dp_ffi::hmac::*;
use dp_oracle::{Rng, hmac::*, mdfour::c_mdfour};

/// Not a real hash: depends on every byte and on the length, and writes `N`.
unsafe extern "C" fn mix<const N: usize>(out: *mut u8, input: *const u8, n: c_int) {
    // SAFETY: `hmac` passes n readable bytes.
    let data = unsafe { std::slice::from_raw_parts(input, n as usize) };
    let seed = data.iter().fold(n as u64, |sum, &byte| {
        (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    });
    let digest: [u8; N] = Rng(seed).bytes(N).try_into().unwrap();
    // SAFETY: `hmac` has room for a digest.
    unsafe { out.cast::<[u8; N]>().write(digest) };
}

fn assert_same(
    hash: HashFunction,
    digest: c_int,
    block: c_int,
    key: &[u8],
    message: &[u8],
) -> bool {
    let run = |rust: bool| {
        let mut out = [0x77; 64];
        let f = if rust { hmac } else { c_hmac };
        let (k, n) = (key.len() as c_int, message.len() as c_int);
        // SAFETY: the lengths belong to the slices, and digests have at most 64 bytes.
        let ok = unsafe {
            f(
                hash,
                digest,
                block,
                out.as_mut_ptr(),
                message.as_ptr(),
                n,
                key.as_ptr(),
                k,
            )
        };
        (ok, out)
    };
    let expected = run(false);
    assert_eq!(
        run(true),
        expected,
        "{digest} {block}, key {}, message {}",
        key.len(),
        message.len()
    );
    expected.0
}

#[test]
fn signatures_match() {
    let mut rng = Rng(16);
    for key in 0..150 {
        for message in [0, 1, 15, 16, 55, 56, 64, 100, 1_400] {
            let (key, message) = (rng.bytes(key), rng.bytes(message));
            assert!(assert_same(c_mdfour, 16, 64, &key, &message));
            assert!(assert_same(mix::<32>, 32, 64, &key, &message));
            assert!(assert_same(mix::<20>, 20, 128, &key, &message));
            assert!(assert_same(mix::<32>, 32, 8, &key, &message));
        }
    }
}

#[test]
fn unsupported_sizes_are_refused() {
    for (digest, block) in [(33, 64), (-1, 64), (16, 129), (16, -1)] {
        assert!(!assert_same(c_mdfour, digest, block, b"key", b"message"));
    }
}
