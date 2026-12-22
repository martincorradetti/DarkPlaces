//! Bindings to the original C functions, renamed with a `c_` prefix, and the
//! random input generator shared by the comparison tests and benchmarks.

#![allow(non_snake_case)]

use core::ffi::{c_int, c_uint, c_void};

/// `com_crc16.c`
pub mod com_crc16 {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_CRC_Block(data: *const u8, size: usize) -> u16;
        pub fn c_CRC_Block_CaseInsensitive(data: *const u8, size: usize) -> u16;
        pub fn c_COM_BlockSequenceCRCByteQW(base: *mut u8, length: c_int, sequence: c_int) -> u8;
    }
}

/// `mdfour.c`
pub mod mdfour {
    use super::*;
    #[allow(missing_docs)]
    unsafe extern "C" {
        pub fn c_mdfour(out: *mut u8, input: *const u8, n: c_int);
        pub fn c_Com_BlockChecksum(buffer: *mut c_void, length: c_int) -> c_uint;
        pub fn c_Com_BlockFullChecksum(buffer: *mut c_void, len: c_int, outbuf: *mut u8);
    }
}

/// SplitMix64: small, seedable, and good enough to generate test input.
pub struct Rng(pub u64);

impl Rng {
    /// The next 64 random bits.
    pub fn bits(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A number below `bound`.
    pub fn below(&mut self, bound: usize) -> usize {
        (self.bits() % bound as u64) as usize
    }

    /// `len` random bytes.
    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.bits() as u8).collect()
    }
}
