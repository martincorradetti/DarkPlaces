use std::hint::black_box;

use dp_ffi::hmac::*;
use dp_oracle::{hmac::*, mdfour::c_mdfour};

use crate::Bench;

pub fn run(bench: &Bench) {
    let (key, message) = (b"rcon password", [b'x'; 1_400]);
    for len in [40, 1_400] {
        let (mut c, mut rust) = ([0; 16], [0; 16]);
        // Both use the C hash function, so that only this file is compared.
        bench.compare(
            &format!("hmac {len} B"),
            // SAFETY: the lengths belong to the arrays, and MD4 writes 16 bytes.
            &mut || unsafe {
                black_box(c_hmac(
                    c_mdfour,
                    16,
                    64,
                    c.as_mut_ptr(),
                    message.as_ptr(),
                    len,
                    key.as_ptr(),
                    13,
                ));
            },
            // SAFETY: as above.
            &mut || unsafe {
                black_box(hmac(
                    c_mdfour,
                    16,
                    64,
                    rust.as_mut_ptr(),
                    message.as_ptr(),
                    len,
                    key.as_ptr(),
                    13,
                ));
            },
        );
    }
}
