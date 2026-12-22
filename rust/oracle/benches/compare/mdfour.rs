use std::hint::black_box;

use dp_ffi::mdfour::*;
use dp_oracle::{Rng, mdfour::*};

use crate::Bench;

pub fn run(bench: &Bench) {
    let mut rng = Rng(4);
    for (label, len) in [("16 B", 16), ("1 KiB", 1024), ("1 MiB", 1 << 20)] {
        let data = rng.bytes(len);
        let data = data.as_slice();
        let (mut out_c, mut out_rust) = ([0; 16], [0; 16]);
        bench.compare(
            &format!("mdfour {label}"),
            // SAFETY: pointer and length describe the same slice, and the output has 16 bytes.
            &mut || unsafe {
                c_mdfour(
                    black_box(out_c.as_mut_ptr()),
                    black_box(data.as_ptr()),
                    len as i32,
                );
            },
            // SAFETY: as above.
            &mut || unsafe {
                mdfour(
                    black_box(out_rust.as_mut_ptr()),
                    black_box(data.as_ptr()),
                    len as i32,
                );
            },
        );
    }
}
