use std::ffi::c_int;
use std::ptr;

use dp_ffi::model::{MapPlane, Model};
use dp_ffi::portals::Portal_Visibility;
use dp_oracle::maps::{Map, Options};
use dp_oracle::{Rng, portals::*};

use crate::Bench;

type Function = unsafe extern "C" fn(
    *const Model,
    *const [f32; 3],
    *mut c_int,
    *mut u8,
    *mut c_int,
    *mut c_int,
    *mut u8,
    *mut c_int,
    *const MapPlane,
    c_int,
    c_int,
    *const [f32; 3],
    *const [f32; 3],
    *mut [f32; 3],
    *mut [f32; 3],
    *mut u8,
    *mut u8,
    *mut u8,
);

pub fn run(bench: &Bench) {
    let options = Options {
        size: [5, 5, 2],
        turned: true,
        corners: 6,
        open: 5,
        confused: false,
        straight: false,
    };
    let map = Map::new(&mut Rng(53), options);
    let center = &map.leafs[12].place.bounds;
    let eye: [f32; 3] = std::array::from_fn(|i| (center.mins[i] + center.maxs[i]) / 2.0);
    let (low, high) = (eye.map(|v| v - 500.0), eye.map(|v| v + 500.0));
    for (name, exact) in [("exact", 1), ("rooms only", 0)] {
        let mut searches = [c_Portal_Visibility, Portal_Visibility].map(|function: Function| {
            let mut lists = [vec![0; map.leafs.len()], vec![0; map.surfaces.len()]];
            let mut sets = [(); 5].map(|()| vec![0_u8; map.elements.len() + 64]);
            let (map, eye, low, high) = (&map, &eye, &low, &high);
            move || {
                let mut counts: [c_int; 2] = [0; 2];
                sets[0].fill(0);
                sets[1].fill(0);
                // SAFETY: a complete map, and buffers that are large enough.
                unsafe {
                    function(
                        map.model(),
                        eye,
                        lists[0].as_mut_ptr(),
                        sets[0].as_mut_ptr(),
                        &mut counts[0],
                        lists[1].as_mut_ptr(),
                        sets[1].as_mut_ptr(),
                        &mut counts[1],
                        ptr::null(),
                        0,
                        exact,
                        low,
                        high,
                        ptr::null_mut(),
                        ptr::null_mut(),
                        sets[2].as_mut_ptr(),
                        sets[3].as_mut_ptr(),
                        sets[4].as_mut_ptr(),
                    );
                }
                assert!(counts[0] > 10, "{counts:?}");
            }
        });
        let [c, rust] = &mut searches;
        bench.compare(&format!("Portal_Visibility, {name}"), c, rust);
    }
}
