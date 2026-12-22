//! Times each original C function and its Rust replacement on the same input.
//!
//!     cargo bench -p dp-oracle [-- <filter>]
//!
//! The two versions alternate, and each figure is the fastest of many samples,
//! which is the estimate least disturbed by other work on the machine.

use std::hint::black_box;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use dp_ffi::{com_crc16::*, mdfour::*, polygon::*};
use dp_oracle::{Rng, com_crc16::*, mdfour::*, polygon::*};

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

/// Builds the faces of a 14-sided brush the way `collision.c` does.
macro_rules! brush_faces {
    ($planes:expr, $quad:ident, $divide:ident) => {
        for (j, &[x, y, z, dist]) in $planes.iter().enumerate() {
            let mut buffers = [[0.0; 3 * 64]; 2];
            let (mut count, mut current) = (4, 0);
            // SAFETY: each buffer has room for 64 points, and the input and
            // the output are different buffers.
            unsafe {
                $quad(buffers[0].as_mut_ptr(), x, y, z, dist, 2048.0);
                for (k, &[x, y, z, dist]) in $planes.iter().enumerate() {
                    if k == j || count < 3 {
                        continue;
                    }
                    let [a, b] = &mut buffers;
                    let (from, to) = if current == 0 { (a, b) } else { (b, a) };
                    $divide(
                        count,
                        from.as_ptr(),
                        -x,
                        -y,
                        -z,
                        -dist,
                        1.0 / 32.0,
                        64,
                        to.as_mut_ptr(),
                        &mut count,
                        0,
                        null_mut(),
                        null_mut(),
                        null_mut(),
                    );
                    current ^= 1;
                }
            }
            black_box((&buffers, count));
        }
    };
}

fn polygon(bench: &Bench) {
    let third = 1.0 / 3.0_f64.sqrt();
    let mut planes = Vec::new();
    for sign in [-1.0, 1.0] {
        for axis in 0..3 {
            let mut plane = [0.0, 0.0, 0.0, 64.0];
            plane[axis] = sign;
            planes.push(plane);
        }
        for (y, z) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0)] {
            planes.push([sign * third, y * third, z * third, 90.0]);
        }
    }
    bench.compare(
        "PolygonD brush faces",
        &mut || {
            brush_faces!(
                black_box(&planes),
                c_PolygonD_QuadForPlane,
                c_PolygonD_Divide
            )
        },
        &mut || brush_faces!(black_box(&planes), PolygonD_QuadForPlane, PolygonD_Divide),
    );
    let planes: Vec<[f32; 4]> = planes.iter().map(|p| p.map(|v| v as f32)).collect();
    bench.compare(
        "PolygonF brush faces",
        &mut || {
            brush_faces!(
                black_box(&planes),
                c_PolygonF_QuadForPlane,
                c_PolygonF_Divide
            )
        },
        &mut || brush_faces!(black_box(&planes), PolygonF_QuadForPlane, PolygonF_Divide),
    );

    let [x, y, z] = [0.36, 0.48, 0.8].map(black_box);
    let (mut out, mut out_rust) = ([0.0; 12], [0.0; 12]);
    bench.compare(
        "PolygonD_QuadForPlane",
        // SAFETY: room for 12 values.
        &mut || unsafe {
            c_PolygonD_QuadForPlane(black_box(out.as_mut_ptr()), x, y, z, 7.0, 2048.0);
        },
        // SAFETY: as above.
        &mut || unsafe {
            PolygonD_QuadForPlane(black_box(out_rust.as_mut_ptr()), x, y, z, 7.0, 2048.0);
        },
    );

    // One triangle against one plane, as decals do for every triangle nearby.
    let triangle: [f32; 9] = [-8.0, -8.0, 0.0, 8.0, -8.0, 1.0, 0.0, 8.0, 2.0];
    let input = triangle.as_ptr();
    for (label, dist) in [("cut", 0.5), ("kept whole", -100.0)] {
        let mut out = [0.0_f32; 27];
        let mut out_rust = out;
        bench.compare(
            &format!("PolygonF_Clip triangle {label}"),
            // SAFETY: three points in, room for nine out.
            &mut || unsafe {
                let out = out.as_mut_ptr();
                black_box(c_PolygonF_Clip(
                    3,
                    black_box(input),
                    0.6,
                    0.8,
                    0.0,
                    dist,
                    0.015,
                    9,
                    out,
                ));
            },
            // SAFETY: as above.
            &mut || unsafe {
                let out = out_rust.as_mut_ptr();
                black_box(PolygonF_Clip(
                    3,
                    black_box(input),
                    0.6,
                    0.8,
                    0.0,
                    dist,
                    0.015,
                    9,
                    out,
                ));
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
    polygon(&bench);
}
