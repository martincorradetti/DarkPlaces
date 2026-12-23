use std::ptr;

use dp_ffi::mod_skeletal::{FrameBlend, Skeleton};
use dp_ffi::mod_skeletal_animatevertices_generic::Mod_Skeletal_AnimateVertices_Generic;
use dp_ffi::mod_skeletal_animatevertices_sse::Mod_Skeletal_AnimateVertices_SSE;
use dp_ffi::model::Model;
use dp_oracle::skeletons::Rig;
use dp_oracle::{Rng, mod_skeletal::*};

use crate::Bench;

type Function = unsafe extern "C" fn(
    *const Model,
    *const FrameBlend,
    *const Skeleton,
    *mut [f32; 3],
    *mut [f32; 3],
    *mut [f32; 3],
    *mut [f32; 3],
);

pub fn run(bench: &Bench) {
    let mut rng = Rng(67);
    // About what a detailed player model has.
    let rig = Rig::new(&mut rng, 60, 4000, 300);
    let frames = rig.mixture(&mut rng, 2);
    // SAFETY: these are the defaults.
    unsafe { oracle_debug_bone(-1, 3, 100.0, [1.0; 3].as_ptr()) };
    let generic: [Function; 2] = [
        c_Mod_Skeletal_AnimateVertices_Generic,
        Mod_Skeletal_AnimateVertices_Generic,
    ];
    let sse: [Function; 2] = [
        c_Mod_Skeletal_AnimateVertices_SSE,
        Mod_Skeletal_AnimateVertices_SSE,
    ];
    let wanted = [("positions", 1), ("with normals", 2), ("everything", 4)];
    let cases = [("Generic", generic), ("SSE", sse)]
        .into_iter()
        .flat_map(|version| wanted.map(|wanted| (version, wanted)));
    for ((version, functions), (name, wanted)) in cases {
        let mut calls = functions.map(|function: Function| {
            let mut out = [(); 4].map(|()| vec![[0.0_f32; 3]; rig.vertices]);
            let (rig, frames) = (&rig, &frames);
            move || {
                let mut i = 0;
                let [positions, normals, s, t] = out.each_mut().map(|out| {
                    i += 1;
                    if i <= wanted {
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
                        ptr::null(),
                        positions,
                        normals,
                        s,
                        t,
                    );
                }
            }
        });
        let [c, rust] = &mut calls;
        bench.compare(&format!("AnimateVertices_{version}, {name}"), c, rust);
    }
}
