use std::hint::black_box;

use dp_ffi::curves::*;
use dp_oracle::{Rng, curves::*};

use crate::Bench;

pub fn run(bench: &Bench) {
    let mut rng = Rng(5);
    let values: Vec<f32> = (0..4 * 81).map(|_| (rng.signed() * 64.0) as f32).collect();
    let input = values.as_ptr().cast_mut();
    // 9x9 control points at tessellation 5: 41x41 points.
    for components in [2, 3, 4] {
        let mut out = vec![0.0_f32; 41 * 41 * 4];
        let mut out_rust = out.clone();
        let stride = components * 4;
        bench.compare(
            &format!("Q3PatchTesselateFloat {components}"),
            // SAFETY: 81 points in and room for 41x41 out, with up to 4 components.
            &mut || unsafe {
                let out = black_box(out.as_mut_ptr());
                c_Q3PatchTesselateFloat(components, stride, out, 9, 9, stride, input, 5, 5);
            },
            // SAFETY: as above.
            &mut || unsafe {
                let out = black_box(out_rust.as_mut_ptr());
                Q3PatchTesselateFloat(components, stride, out, 9, 9, stride, input, 5, 5);
            },
        );
    }
    bench.compare(
        "Q3PatchTesselationOnX 9x9",
        // SAFETY: 81 points of 3 values.
        &mut || unsafe {
            black_box(c_Q3PatchTesselationOnX(9, 9, 3, black_box(input), 15.0));
        },
        // SAFETY: as above.
        &mut || unsafe {
            black_box(Q3PatchTesselationOnX(9, 9, 3, black_box(input), 15.0));
        },
    );
    let mut elements = vec![0; 40 * 40 * 6];
    let mut elements_rust = elements.clone();
    bench.compare(
        "Q3PatchTriangleElements 41x41",
        // SAFETY: room for six elements per cell.
        &mut || unsafe { c_Q3PatchTriangleElements(black_box(elements.as_mut_ptr()), 41, 41, 7) },
        // SAFETY: as above.
        &mut || unsafe {
            Q3PatchTriangleElements(black_box(elements_rust.as_mut_ptr()), 41, 41, 7)
        },
    );
}
