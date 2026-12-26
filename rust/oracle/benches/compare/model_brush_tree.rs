//! The search trees of a model.

use std::ffi::c_int;
use std::hint::black_box;
use std::mem::zeroed;

use dp_ffi::model::{Bih, Surface};
use dp_ffi::model_brush_tree::Mod_MakeCollisionBIH;
use dp_oracle::Rng;
use dp_oracle::model_brush_tree::c_Mod_MakeCollisionBIH;
use dp_oracle::model_shared_geometry::oracle_load_geometry;
use dp_oracle::prvm_edict_loader::{oracle_loader_pool, oracle_program_memory};
use dp_oracle::solids::{Options, Solids};

use crate::Bench;

pub fn run(bench: &Bench) {
    // As much as in a map.
    let options = Options {
        size: 3000.0,
        brushes: 3000,
        triangles: [6000, 40_000],
        odd: false,
    };
    let mut solids = Solids::new(&mut Rng(5), &options);
    let model = solids.model();
    // SAFETY: the model is complete, and all zeros are a valid surface.
    let surfaces: Vec<Surface> = unsafe {
        let textures = (*model).texture_list;
        let brushes = (*model).brush.brushes.cast_mut();
        for i in 0..options.brushes {
            (*brushes.add(i)).texture = textures;
        }
        (0..2000)
            .map(|i| {
                let mut surface: Surface = zeroed();
                surface.first_triangle = i * 20;
                surface.triangle_count = 20;
                surface.collision = [i * 3, 3, 9];
                surface.texture = textures.add(i as usize % 8);
                surface
            })
            .collect()
    };
    // SAFETY: as above.
    unsafe {
        (*model).surfaces = surfaces.as_ptr();
        (*model).surface_count = surfaces.len() as c_int;
        (*model).submodel_surfaces = [0, surfaces.len() as c_int];
        (*model).first_brush = 0;
        (*model).brush_count = options.brushes as c_int;
        (*model).pool = oracle_loader_pool(0);
        oracle_load_geometry(model, false, false);
    }
    for (name, visible) in [
        ("Mod_MakeCollisionBIH, 40000 triangles", true),
        ("Mod_MakeCollisionBIH, 9000 for collisions", false),
    ] {
        let run = |make: unsafe extern "C" fn(_, _, _) -> _| {
            // SAFETY: as above. The memory isn't used anymore.
            unsafe {
                let mut tree: Bih = zeroed();
                black_box(make(model, visible, &raw mut tree));
                oracle_program_memory(0, &mut 0, true);
            }
        };
        bench.compare(name, &mut || run(c_Mod_MakeCollisionBIH), &mut || {
            run(Mod_MakeCollisionBIH)
        });
    }
}
