use std::hint::black_box;

use dp_ffi::matrixlib::*;
use dp_math::matrix::Matrix;
use dp_oracle::{Rng, matrixlib::*};

use crate::Bench;

const COUNT: usize = 64;

pub fn run(bench: &Bench) {
    let mut rng = Rng(5);
    let mut wide = |scale: f64| [0; 3].map(|_| rng.signed() * scale);
    let places: Vec<([f64; 3], [f64; 3])> =
        (0..COUNT).map(|_| (wide(4096.0), wide(180.0))).collect();
    let matrices: Vec<Matrix> = places
        .iter()
        .map(|&(origin, angles)| Matrix::entity(origin, angles, 1.5))
        .collect();
    let points: Vec<[f32; 3]> = places.iter().map(|p| p.0.map(|x| x as f32)).collect();
    let poses: Vec<[i16; 7]> = matrices.iter().map(|m| m.to_bone_pose(4.0)).collect();

    macro_rules! compare {
        ($name:literal, $c:ident, $rust:ident, $out:expr, |$i:ident, $o:ident| ($($arg:expr),*)) => {{
            macro_rules! timed {
                ($function:ident) => {
                    &mut || {
                        for $i in 0..COUNT {
                            let mut out = $out;
                            let $o = &raw mut out;
                            // SAFETY: all pointers are to values that live long enough.
                            black_box(unsafe { $function($($arg),*) });
                            black_box(out);
                        }
                    }
                };
            }
            bench.compare($name, timed!($c), timed!($rust));
        }};
    }

    let empty = Matrix([[0.0; 4]; 4]);
    compare!(
        "Matrix4x4_Concat, 64",
        c_Matrix4x4_Concat,
        Matrix4x4_Concat,
        empty,
        |i, o| (o, &matrices[i], &matrices[COUNT - 1 - i])
    );
    compare!(
        "Matrix4x4_Invert_Simple, 64",
        c_Matrix4x4_Invert_Simple,
        Matrix4x4_Invert_Simple,
        empty,
        |i, o| (o, &matrices[i])
    );
    compare!(
        "Matrix4x4_Invert_Full, 64",
        c_Matrix4x4_Invert_Full,
        Matrix4x4_Invert_Full,
        empty,
        |i, o| (o, &matrices[i])
    );
    compare!(
        "Matrix4x4_CreateFromQuakeEntity, 64",
        c_Matrix4x4_CreateFromQuakeEntity,
        Matrix4x4_CreateFromQuakeEntity,
        empty,
        |i, o| (
            o,
            places[i].0[0],
            places[i].0[1],
            places[i].0[2],
            places[i].1[0],
            places[i].1[1],
            0.0,
            1.0
        )
    );
    compare!(
        "Matrix4x4_Interpolate, 64",
        c_Matrix4x4_Interpolate,
        Matrix4x4_Interpolate,
        empty,
        |i, o| (o, &matrices[i], &matrices[COUNT - 1 - i], 0.3)
    );
    compare!(
        "Matrix4x4_Transform, 64",
        c_Matrix4x4_Transform,
        Matrix4x4_Transform,
        [0.0; 3],
        |i, o| (&matrices[i], &points[i], o)
    );
    compare!(
        "Matrix4x4_TransformPositivePlane, 64",
        c_Matrix4x4_TransformPositivePlane,
        Matrix4x4_TransformPositivePlane,
        [0.0; 4],
        |i, o| (&matrices[i], 0.6, 0.0, 0.8, 100.0, o)
    );
    compare!(
        "Matrix4x4_FromBonePose7s, 64",
        c_Matrix4x4_FromBonePose7s,
        Matrix4x4_FromBonePose7s,
        empty,
        |i, o| (o, 0.25, &poses[i])
    );
    compare!(
        "Matrix4x4_ToBonePose7s, 64",
        c_Matrix4x4_ToBonePose7s,
        Matrix4x4_ToBonePose7s,
        [0; 7],
        |i, o| (&matrices[i], 4.0, o)
    );
}
