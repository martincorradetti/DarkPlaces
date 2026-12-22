use std::hint::black_box;

use dp_ffi::com_crc16::*;
use dp_oracle::{Rng, com_crc16::*};

use crate::Bench;

pub fn run(bench: &Bench) {
    let mut rng = Rng(3);
    for (label, len) in [("16 B", 16), ("1 KiB", 1024), ("1 MiB", 1 << 20)] {
        let data = rng.bytes(len);
        let data = data.as_slice();
        bench.compare(
            &format!("CRC_Block {label}"),
            // SAFETY: pointer and length describe the same slice.
            &mut || unsafe {
                black_box(c_CRC_Block(black_box(data.as_ptr()), len));
            },
            // SAFETY: pointer and length describe the same slice.
            &mut || unsafe {
                black_box(CRC_Block(black_box(data.as_ptr()), len));
            },
        );
        bench.compare(
            &format!("CRC_Block_CaseInsensitive {label}"),
            // SAFETY: pointer and length describe the same slice.
            &mut || unsafe {
                black_box(c_CRC_Block_CaseInsensitive(black_box(data.as_ptr()), len));
            },
            // SAFETY: pointer and length describe the same slice.
            &mut || unsafe {
                black_box(CRC_Block_CaseInsensitive(black_box(data.as_ptr()), len));
            },
        );
    }
    let data = rng.bytes(60);
    let base = data.as_ptr().cast_mut();
    bench.compare(
        "COM_BlockSequenceCRCByteQW",
        // SAFETY: 60 readable bytes, and neither version writes to them.
        &mut || unsafe {
            black_box(c_COM_BlockSequenceCRCByteQW(black_box(base), 60, 1234));
        },
        // SAFETY: 60 readable bytes, and neither version writes to them.
        &mut || unsafe {
            black_box(COM_BlockSequenceCRCByteQW(black_box(base), 60, 1234));
        },
    );
}
