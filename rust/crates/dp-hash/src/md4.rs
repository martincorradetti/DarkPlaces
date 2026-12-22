//! MD4, which the engine uses to identify maps and to sign rcon commands.
//!
//! It is broken as a cryptographic hash. The file formats and protocols that
//! use it can't change, so don't use it for anything new.
//!
//! Derived from `mdfour.c`, Copyright (C) Andrew Tridgell 1997-1998 and
//! Copyright (C) 2000 Jeff Teunissen.

use core::hint::black_box;

const BLOCK: usize = 64;
/// Where the message length goes in the last block.
const LENGTH_OFFSET: usize = BLOCK - 8;

/// MD4 digest of `data`.
///
/// The original keeps the message length in bits in 32 bits, so for inputs of
/// 512 MiB and more the result differs from standard MD4. That is preserved.
pub fn digest(data: &[u8]) -> [u8; 16] {
    let mut state = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

    let mut rest = data;
    while let Some((block, tail)) = rest.split_first_chunk::<BLOCK>() {
        compress(&mut state, block);
        rest = tail;
    }

    let mut last = [0; BLOCK];
    last[..rest.len()].copy_from_slice(rest);
    last[rest.len()] = 0x80;
    if rest.len() >= LENGTH_OFFSET {
        compress(&mut state, &last);
        last = [0; BLOCK];
    }
    let bits = (data.len() as u32).wrapping_mul(8);
    last[LENGTH_OFFSET..LENGTH_OFFSET + 4].copy_from_slice(&bits.to_le_bytes());
    compress(&mut state, &last);

    let mut out = [0; 16];
    for (bytes, word) in out.chunks_exact_mut(4).zip(state) {
        bytes.copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn compress(state: &mut [u32; 4], block: &[u8; BLOCK]) {
    let word = |k: usize| {
        let at = 4 * (k % 16);
        u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]])
    };

    // Written so that x, which comes from the previous step, is used last.
    let choose = |x: u32, y: u32, z: u32| z ^ (x & (y ^ z));
    let majority = |x: u32, y: u32, z: u32| (x & (y ^ z)) | (y & z);
    let parity = |x: u32, y: u32, z: u32| x ^ (y ^ z);

    // Each group takes four words and updates a, d, c and b in turn.
    let mut s = *state;
    for i in [0, 4, 8, 12] {
        let group = [i, i + 1, i + 2, i + 3].map(word);
        steps(&mut s, choose, group, 0, [3, 7, 11, 19]);
    }
    for i in [0, 1, 2, 3] {
        let group = [i, i + 4, i + 8, i + 12].map(word);
        steps(&mut s, majority, group, 0x5a82_7999, [3, 5, 9, 13]);
    }
    for i in [0, 2, 1, 3] {
        let group = [i, i + 8, i + 4, i + 12].map(word);
        steps(&mut s, parity, group, 0x6ed9_eba1, [3, 9, 11, 15]);
    }

    for (total, value) in state.iter_mut().zip(s) {
        *total = total.wrapping_add(value);
    }
}

#[inline(always)]
fn steps(
    state: &mut [u32; 4],
    mix: impl Fn(u32, u32, u32) -> u32,
    words: [u32; 4],
    constant: u32,
    shifts: [u32; 4],
) {
    let [mut a, mut b, mut c, mut d] = *state;
    for (word, shift) in words.into_iter().zip(shifts) {
        // Every step waits for b, which the previous step computed, so what
        // doesn't depend on b should be added first. LLVM 22 reorders the sum
        // and loses 30%; black_box keeps it from doing that and has no other
        // effect. The benchmark in rust/oracle shows whether it still helps.
        let early = black_box(a.wrapping_add(word).wrapping_add(constant));
        let sum = early.wrapping_add(mix(b, c, d));
        (a, b, c, d) = (d, sum.rotate_left(shift), b, c);
    }
    *state = [a, b, c, d];
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test suite in RFC 1320, appendix A.5.
    #[test]
    fn rfc_1320_vectors() {
        for (message, expected) in [
            ("", 0x31d6cfe0d16ae931b73c59d7e0c089c0_u128),
            ("a", 0xbde52cb31de33e46245e05fbdbd6fb24),
            ("abc", 0xa448017aaf21d8525fc10ae87aa6729d),
            ("message digest", 0xd9130a8164549fe818874806e1c7014b),
            (
                "abcdefghijklmnopqrstuvwxyz",
                0xd79e1c308aa5bbcdeea8ed63df412da9,
            ),
            (
                "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
                0x043f8582f241db351ce627e153e7f0e4,
            ),
            (
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890",
                0xe33b4ddc9c38f2199c3e7b164fcc0536,
            ),
        ] {
            assert_eq!(
                digest(message.as_bytes()),
                expected.to_be_bytes(),
                "{message:?}"
            );
        }
    }
}
