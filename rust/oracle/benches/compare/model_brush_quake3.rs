//! Loading maps for Quake 3.

use std::ffi::c_int;
use std::hint::black_box;
use std::mem::zeroed;

use dp_ffi::model::Model;
use dp_ffi::model_brush_quake3::Mod_Q3BSP_Load;
use dp_oracle::model_alias::Load;
use dp_oracle::model_brush_quake3::{c_Mod_Q3BSP_Load, oracle_load_map, oracle_set_map_loader};
use dp_oracle::prvm_edict_loader::oracle_program_memory;
use dp_oracle::quake3::{Map, Options};
use dp_oracle::{Rng, console};

use crate::Bench;

pub fn run(bench: &Bench) {
    let options = Options {
        version: 46,
        depth: 11,
        brushes: 3000,
        faces: 5000,
        curves: 200,
        lightmaps: 20,
        directions: true,
        odd: false,
        entities: b"{}".to_vec(),
        cell: [64.0, 64.0, 128.0],
        samples: Some(0),
        visibility: true,
    };
    let file = Map::new(&mut Rng(9), &options).file();
    // SAFETY: all zeros are a model without anything.
    let mut models: Vec<Model> = (0..10).map(|_| unsafe { zeroed() }).collect();
    for (name, makes_portals) in [
        ("Mod_Q3BSP_Load, 35000 vertices", 0.0),
        ("Mod_Q3BSP_Load with portals", 1.0),
    ] {
        // The settings of the engine at its start, in the order that engine.c lists.
        let settings: [f32; 28] = [
            makes_portals,
            1.0,
            0.0,
            0.0,
            4.0,
            1.0,
            0.0,
            1024.0,
            4225.0,
            15.0,
            0.0,
            1024.0,
            65536.0,
            4.0,
            1.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
            4096.0,
            32.0,
            0.0,
            0.0,
            1.0,
        ];
        let mut run = |version: c_int, load: Load| {
            // The C version changes the file.
            let mut file = file.clone();
            let place = file.as_mut_ptr();
            let [model, parts @ ..] = &mut models[..] else {
                unreachable!()
            };
            // SAFETY: the file and all models exist, and nothing uses the memory anymore.
            unsafe {
                oracle_set_map_loader(settings.as_ptr());
                let failed = oracle_load_map(
                    load,
                    model,
                    version,
                    c"maps/bench.bsp".as_ptr(),
                    place.cast(),
                    place.add(file.len()).cast(),
                    parts.as_mut_ptr(),
                );
                assert!(!black_box(failed));
                oracle_program_memory(version, &mut 0, true);
            }
            console();
        };
        let run = std::cell::RefCell::new(&mut run);
        bench.compare(
            name,
            &mut || run.borrow_mut()(0, c_Mod_Q3BSP_Load),
            &mut || run.borrow_mut()(1, Mod_Q3BSP_Load),
        );
    }
}
