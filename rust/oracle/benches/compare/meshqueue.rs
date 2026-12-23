use std::ffi::{c_int, c_void};
use std::hint::black_box;
use std::ptr::{null, without_provenance};

use dp_ffi::meshqueue::*;
use dp_oracle::{Rng, meshqueue::*};

use crate::Bench;

unsafe extern "C" fn draw(
    _entity: *const c_void,
    _light: *const c_void,
    count: c_int,
    _surfaces: *mut c_int,
) {
    black_box(count);
}

pub fn run(bench: &Bench) {
    let mut rng = Rng(62);
    for count in [20, 2_000] {
        // Particles and the like: one function, each at its own place.
        let places: Vec<_> = (0..count)
            .map(|_| [0; 3].map(|_| (rng.signed() * 2_000.0) as f32))
            .collect();
        // SAFETY: the pointers are only compared and passed on.
        unsafe {
            oracle_set_view(&[10.0, 20.0, 30.0], &[1.0, 0.0, 0.0]);
            oracle_set_sorting(0, 4_096, 0, 32_768);
        }
        bench.compare(
            &format!("R_MeshQueue scene {count}"),
            // SAFETY: as above.
            &mut || unsafe {
                c_R_MeshQueue_BeginScene();
                for (i, place) in places.iter().enumerate() {
                    let entity = without_provenance(8 * (i / 10 % 3));
                    c_R_MeshQueue_AddTransparent(1, place, draw, entity, i as c_int, null());
                }
                c_R_MeshQueue_RenderTransparent();
            },
            // SAFETY: as above.
            &mut || unsafe {
                R_MeshQueue_BeginScene();
                for (i, place) in places.iter().enumerate() {
                    let entity = without_provenance(8 * (i / 10 % 3));
                    R_MeshQueue_AddTransparent(1, place, draw, entity, i as c_int, null());
                }
                R_MeshQueue_RenderTransparent();
            },
        );
    }
}
