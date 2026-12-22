use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::polygon::*;
use dp_oracle::polygon::*;

use crate::Bench;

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

pub fn run(bench: &Bench) {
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
