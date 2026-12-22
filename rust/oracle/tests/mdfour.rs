//! `mdfour.c` against its Rust replacement.

use dp_ffi::mdfour::*;
use dp_oracle::{Rng, mdfour::*};

fn assert_same(data: &mut [u8], context: &str) {
    let len = i32::try_from(data.len()).unwrap();
    let (mut c, mut rust) = ([0; 16], [0; 16]);
    // SAFETY: pointer and length come from the same slice, and the outputs have 16 bytes.
    unsafe {
        c_mdfour(c.as_mut_ptr(), data.as_ptr(), len);
        mdfour(rust.as_mut_ptr(), data.as_ptr(), len);
        assert_eq!(rust, c, "mdfour, {context}");

        let buffer = data.as_mut_ptr().cast();
        assert_eq!(
            Com_BlockChecksum(buffer, len),
            c_Com_BlockChecksum(buffer, len),
            "Com_BlockChecksum, {context}"
        );
        Com_BlockFullChecksum(buffer, len, rust.as_mut_ptr());
        assert_eq!(rust, c, "Com_BlockFullChecksum, {context}");
    }
}

#[test]
fn digests_match() {
    let mut rng = Rng(4);
    // Every position relative to the block size, several times over.
    for len in (0..1000).chain([65_536, (1 << 20) + 55, (1 << 20) + 56]) {
        assert_same(&mut rng.bytes(len), &format!("length {len}"));
    }
}

/// The original counts bits in 32 bits, which wraps at 512 MiB.
#[test]
#[ignore = "allocates 512 MiB"]
fn length_wraps_like_the_original() {
    for len in [(1 << 29) - 1, 1 << 29, (1 << 29) + 77] {
        assert_same(&mut vec![0x5a; len], &format!("length {len}"));
    }
}

#[test]
fn output_may_overlap_input() {
    let mut rng = Rng(5);
    let original = rng.bytes(100);
    let (mut c, mut rust) = (original.clone(), original);
    // SAFETY: both buffers have 100 bytes, and the output fits after offset 40.
    unsafe {
        let p = c.as_mut_ptr();
        c_mdfour(p.add(40), p, 100);
        let p = rust.as_mut_ptr();
        mdfour(p.add(40), p, 100);
    }
    assert_eq!(rust, c);
}

#[test]
fn null_and_empty_input() {
    let (mut c, mut rust) = ([0; 16], [0; 16]);
    // SAFETY: null with length zero is allowed, and the outputs have 16 bytes.
    unsafe {
        c_mdfour(c.as_mut_ptr(), core::ptr::null(), 0);
        mdfour(rust.as_mut_ptr(), core::ptr::null(), 0);
    }
    assert_eq!(rust, c);
}
