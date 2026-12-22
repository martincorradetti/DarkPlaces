//! Times each original C function and its Rust replacement on the same input.
//!
//!     cargo bench -p dp-oracle [-- <filter>]
//!
//! The two versions alternate, and each figure is the fastest of many samples,
//! which is the estimate least disturbed by other work on the machine.

use std::hint::black_box;
use std::time::{Duration, Instant};

use dp_ffi::{com_crc16::*, mdfour::*};
use dp_oracle::{Rng, com_crc16::*, mdfour::*};

const SAMPLES: usize = 200;
const SAMPLE_TIME: Duration = Duration::from_micros(500);

fn sample(calls: u32, f: &mut dyn FnMut()) -> f64 {
    let start = Instant::now();
    for _ in 0..calls {
        f();
    }
    start.elapsed().as_nanos() as f64 / f64::from(calls)
}

struct Bench {
    filter: Option<String>,
}

impl Bench {
    /// `f` runs the C version for `false` and the Rust version for `true`.
    fn compare(&self, name: &str, c: &mut dyn FnMut(), rust: &mut dyn FnMut()) {
        if self.filter.as_ref().is_some_and(|f| !name.contains(f)) {
            return;
        }
        let mut calls = 1;
        while sample(calls, c) * f64::from(calls) < SAMPLE_TIME.as_nanos() as f64 {
            calls *= 2;
        }
        let (mut best_c, mut best_rust) = (f64::INFINITY, f64::INFINITY);
        for _ in 0..SAMPLES {
            best_c = best_c.min(sample(calls, c));
            best_rust = best_rust.min(sample(calls, rust));
        }
        println!(
            "{name:<34} C {best_c:>12.1} ns   Rust {best_rust:>12.1} ns   {:>+6.1}%",
            (best_rust / best_c - 1.0) * 100.0
        );
    }
}

fn com_crc16(bench: &Bench) {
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

fn mdfour_c(bench: &Bench) {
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

fn main() {
    // cargo passes --bench; anything else that isn't a flag is the filter.
    let filter = std::env::args().skip(1).find(|arg| !arg.starts_with('-'));
    let bench = Bench { filter };
    com_crc16(&bench);
    mdfour_c(&bench);
}
