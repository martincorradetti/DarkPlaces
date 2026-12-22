//! `com_crc16.c` against its Rust replacement.

use dp_ffi::com_crc16::*;
use dp_oracle::{Rng, com_crc16::*};

#[test]
fn crc_block_matches() {
    let mut rng = Rng(1);
    for len in (0..600).chain([4096, 65_537, 1 << 20]) {
        let data = rng.bytes(len);
        // SAFETY: pointer and length come from the same vector.
        unsafe {
            assert_eq!(
                CRC_Block(data.as_ptr(), len),
                c_CRC_Block(data.as_ptr(), len),
                "length {len}"
            );
            assert_eq!(
                CRC_Block_CaseInsensitive(data.as_ptr(), len),
                c_CRC_Block_CaseInsensitive(data.as_ptr(), len),
                "length {len}, ignoring case"
            );
        }
    }
}

/// Every table entry and every lowered byte.
#[test]
fn all_two_byte_inputs_match() {
    for word in 0..=u16::MAX {
        let data = word.to_le_bytes();
        // SAFETY: two readable bytes.
        unsafe {
            assert_eq!(CRC_Block(data.as_ptr(), 2), c_CRC_Block(data.as_ptr(), 2));
            assert_eq!(
                CRC_Block_CaseInsensitive(data.as_ptr(), 2),
                c_CRC_Block_CaseInsensitive(data.as_ptr(), 2)
            );
        }
    }
}

#[test]
fn quakeworld_check_byte_matches() {
    let mut rng = Rng(2);
    let mut data = rng.bytes(200);
    let edges = [i32::MIN, i32::MIN + 1, -1021, -1020, -1, i32::MAX];
    for sequence in (-3000..70_000)
        .chain(edges)
        .chain((0..100_000).map(|_| rng.bits() as i32))
        .collect::<Vec<_>>()
    {
        let length = rng.below(data.len() + 1) as i32;
        // SAFETY: length is at most data.len(), and neither function writes.
        unsafe {
            assert_eq!(
                COM_BlockSequenceCRCByteQW(data.as_mut_ptr(), length, sequence),
                c_COM_BlockSequenceCRCByteQW(data.as_mut_ptr(), length, sequence),
                "length {length}, sequence {sequence}"
            );
        }
    }
}

#[test]
fn null_and_empty_input() {
    // SAFETY: null is allowed.
    unsafe {
        assert_eq!(CRC_Block(core::ptr::null(), 0), 0xffff);
        assert_eq!(CRC_Block_CaseInsensitive(core::ptr::null(), 0), 0xffff);
        COM_BlockSequenceCRCByteQW(core::ptr::null_mut(), 0, 1);
        COM_BlockSequenceCRCByteQW(core::ptr::null_mut(), -5, 1);
    }
}
