//! HMAC (RFC 2104), which proves that a message comes from someone who knows a
//! password. The engine signs rcon commands with it and checks its encrypted
//! connections.
//!
//! Derived from `hmac.c`.

use alloc::vec::Vec;

/// The largest block size of a hash function that [`hmac`] accepts.
pub const MAX_BLOCK: usize = 128;
/// The longest digest that [`hmac`] accepts.
pub const MAX_DIGEST: usize = 32;

/// Signs `message` with `key`, and writes the signature to `out`.
///
/// `hash` is any hash function that works on blocks of `block` bytes. It writes
/// a digest as long as `out`.
///
/// # Panics
///
/// If `block` or the digest is longer than the maximum.
pub fn hmac(
    hash: impl Fn(&[u8], &mut [u8]),
    block: usize,
    key: &[u8],
    message: &[u8],
    out: &mut [u8],
) {
    assert!(block <= MAX_BLOCK && out.len() <= MAX_DIGEST);
    let mut padded = [0; MAX_BLOCK];
    if key.len() > block {
        hash(key, &mut padded[..out.len()]);
    } else {
        padded[..key.len()].copy_from_slice(key);
    }
    let key = &padded[..block];

    let mut buffer = Vec::with_capacity(block + message.len().max(out.len()));
    buffer.extend(key.iter().map(|byte| byte ^ 0x36));
    buffer.extend_from_slice(message);
    hash(&buffer, out);
    buffer.clear();
    buffer.extend(key.iter().map(|byte| byte ^ 0x5c));
    buffer.extend_from_slice(out);
    hash(&buffer, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::md4;

    /// Keys and messages from RFC 2202. The signatures are from OpenSSL and from
    /// the Python version in the smoke test, because the RFC has none for MD4.
    #[test]
    fn known_signatures() {
        let cases: [(&[u8], &[u8], u128); 3] = [
            (
                &[0x0b; 16],
                b"Hi There",
                0x90a7_9458_f58f_437e_21f1_69cd_ba28_3da6,
            ),
            (
                b"Jefe",
                b"what do ya want for nothing?",
                0xbe19_2c58_8a8e_914d_8a59_b474_a828_128f,
            ),
            (
                &[0xaa; 80],
                b"Test Using Larger Than Block-Size Key - Hash Key First",
                0x545b_8f25_7765_7042_df62_8fbb_9843_0d5f,
            ),
        ];
        for (key, message, expected) in cases {
            let mut out = [0; 16];
            let hash = |data: &[u8], out: &mut [u8]| out.copy_from_slice(&md4::digest(data));
            hmac(hash, 64, key, message, &mut out);
            assert_eq!(out, expected.to_be_bytes());
        }
    }
}
