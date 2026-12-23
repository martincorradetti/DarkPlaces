//! `mod_skeletal_animatevertices_generic.c` and
//! `mod_skeletal_animatevertices_sse.c` against their Rust replacements.

use std::ffi::c_int;
use std::mem::offset_of;
use std::ptr;

use dp_ffi::mod_skeletal::{FrameBlend, Skeleton};
use dp_ffi::mod_skeletal_animatevertices_generic::Mod_Skeletal_AnimateVertices_Generic;
use dp_ffi::mod_skeletal_animatevertices_sse::Mod_Skeletal_AnimateVertices_SSE;
use dp_ffi::model::Model;
use dp_math::matrix::Matrix;
use dp_model::skeletal::Weights;
use dp_oracle::skeletons::{MAX_BLENDS, Rig};
use dp_oracle::{Rng, mod_skeletal::*};

#[test]
fn layouts_match() {
    let rust = [
        MAX_BLENDS,
        size_of::<FrameBlend>(),
        offset_of!(FrameBlend, frame),
        offset_of!(FrameBlend, share),
        size_of::<Skeleton>(),
        offset_of!(Skeleton, transforms),
        size_of::<Weights>(),
        offset_of!(Weights, bones),
        offset_of!(Weights, influences),
    ];
    let mut c = [0; 16];
    // SAFETY: there is room for them.
    let count = unsafe { oracle_skeletal_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

type Function = unsafe extern "C" fn(
    *const Model,
    *const FrameBlend,
    *const Skeleton,
    *mut [f32; 3],
    *mut [f32; 3],
    *mut [f32; 3],
    *mut [f32; 3],
);

/// The positions, normals and axes that `wanted` has bits for, with one more
/// vertex at the end that must stay as it is.
fn animate(
    function: Function,
    rig: &Rig,
    frames: &[FrameBlend; MAX_BLENDS],
    skeleton: *const Skeleton,
    wanted: u32,
) -> [Vec<[u32; 3]>; 4] {
    let mut out = [(); 4].map(|()| vec![[7.0_f32; 3]; rig.vertices + 1]);
    let mut i = 0;
    let [positions, normals, s, t] = out.each_mut().map(|out| {
        i += 1;
        if wanted >> (i - 1) & 1 != 0 {
            out.as_mut_ptr()
        } else {
            ptr::null_mut()
        }
    });
    // SAFETY: a complete model, and room for all of its vertices.
    unsafe {
        function(
            rig.model(),
            frames.as_ptr(),
            skeleton,
            positions,
            normals,
            s,
            t,
        );
    }
    for (i, out) in out.iter().enumerate() {
        let untouched = out.iter().filter(|v| **v == [7.0; 3]).count();
        let expected = if wanted >> i & 1 != 0 { 1 } else { out.len() };
        assert_eq!(untouched, expected);
        assert_eq!(out[rig.vertices], [7.0; 3]);
    }
    out.map(|out| out.iter().map(|v| v.map(f32::to_bits)).collect())
}

/// One test, because the settings are the same for all threads.
#[test]
fn vertices_match() {
    let mut rng = Rng(61);
    for round in 0..2000 {
        let bones = 1 + rng.below(40);
        let vertices = 1 + rng.below(60);
        let combinations = rng.below(30);
        let rig = Rig::new(&mut rng, bones, vertices, combinations);
        let (bone, component, value, scale) = if round % 4 == 0 {
            let scale: [f32; 3] = std::array::from_fn(|_| rng.signed() as f32);
            (
                rng.below(bones) as c_int,
                rng.below(30) as c_int,
                3.5,
                scale,
            )
        } else {
            (-1, 3, 100.0, [1.0; 3])
        };
        // SAFETY: only sets these.
        unsafe { oracle_debug_bone(bone, component, value, scale.as_ptr()) };

        let count = 1 + rng.below(MAX_BLENDS);
        let mut frames = rig.mixture(&mut rng, count);
        if rng.below(4) == 0 {
            // What follows an empty share doesn't count.
            frames[rng.below(MAX_BLENDS - 1) + 1].share = 0.0;
        }
        let transforms = rig.skeleton(&mut rng);
        let mut skeleton = Skeleton {
            model: rig.model(),
            transforms: transforms.as_ptr(),
        };
        let skeleton: *const Skeleton = match rng.below(3) {
            0 => ptr::null(),
            1 => &skeleton,
            _ => {
                skeleton.transforms = ptr::null();
                &skeleton
            }
        };
        // With a skeleton for a model with fewer bones, the others stay where they are. C
        // reads behind its end (bug 57 in `KNOWN_BUGS.md`).
        if round % 8 == 0 {
            let known = rng.below(bones);
            let small = Rig::new(&mut rng, known.max(1), 1, 0);
            let mut padded = transforms.clone();
            padded[known.max(1)..].fill(Matrix::IDENTITY);
            let exact = transforms[..known.max(1)].to_vec();
            let [short, full] = [(&small, &exact), (&rig, &padded)].map(|(made_for, bones)| {
                let skeleton = Skeleton {
                    model: made_for.model(),
                    transforms: bones.as_ptr(),
                };
                let function = Mod_Skeletal_AnimateVertices_Generic;
                animate(function, &rig, &frames, &skeleton, 15)
            });
            assert_eq!(short, full, "round {round}, {known} bones");
        }
        for wanted in 0..16 {
            let [c, rust, c_sse, rust_sse] = [
                c_Mod_Skeletal_AnimateVertices_Generic,
                Mod_Skeletal_AnimateVertices_Generic,
                c_Mod_Skeletal_AnimateVertices_SSE,
                Mod_Skeletal_AnimateVertices_SSE,
            ]
            .map(|function: Function| animate(function, &rig, &frames, skeleton, wanted));
            assert_eq!(c, rust, "round {round}, {wanted}");
            assert_eq!(c_sse, rust_sse, "SSE, round {round}, {wanted}");
        }
    }
}
