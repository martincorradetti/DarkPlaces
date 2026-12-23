use std::ffi::c_int;
use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::world::*;
use dp_math::vector::Vec3;
use dp_oracle::{Rng, world::*};

use crate::Bench;

const ENTITIES: usize = 512;

pub fn run(bench: &Bench) {
    let mut rng = Rng(81);
    let mut boxes = |count: usize, size: f32| -> Vec<[Vec3; 2]> {
        (0..count)
            .map(|_| {
                let mins = [(); 3].map(|()| (rng.signed() * 2000.0) as f32);
                [mins, mins.map(|v| v + size)]
            })
            .collect()
    };
    let objects = boxes(ENTITIES, 48.0);
    let small = boxes(64, 80.0);
    let large = boxes(64, 1000.0);

    // SAFETY: a world with its entities, which nothing else uses. Both versions work on
    // the same one, because where it is in memory makes more of a difference than they do.
    unsafe {
        oracle_set_cell_size(128.0);
        let world = oracle_world();
        let program = oracle_program(ENTITIES as c_int);
        let (mins, maxs) = ([-3000.0; 3], [3000.0; 3]);
        World_SetSize(world, c"".as_ptr(), &mins, &maxs, program);

        type Function = unsafe extern "C" fn(
            *mut World,
            *mut dp_ffi::program::Entity,
            *const Vec3,
            *const Vec3,
            bool,
        );
        let link = |function: Function| {
            for (i, [mins, maxs]) in objects.iter().enumerate().skip(1) {
                function(world, (*program).entities.add(i), mins, maxs, true);
            }
        };
        link(World_LinkEdict);
        bench.compare(
            "World_LinkEdict, 511",
            &mut || link(c_World_LinkEdict),
            &mut || link(World_LinkEdict),
        );
        for (name, boxes) in [
            ("World_EntitiesInBox, small, 64", &small),
            ("World_EntitiesInBox, large, 64", &large),
        ] {
            let mut lists = [[null_mut(); ENTITIES]; 2];
            let [c_list, rust_list] = &mut lists;
            bench.compare(
                name,
                &mut || {
                    for [mins, maxs] in boxes {
                        let list = c_list.as_mut_ptr();
                        black_box(c_World_EntitiesInBox(world, mins, maxs, 512, list));
                    }
                },
                &mut || {
                    for [mins, maxs] in boxes {
                        let list = rust_list.as_mut_ptr();
                        black_box(World_EntitiesInBox(world, mins, maxs, 512, list));
                    }
                },
            );
        }
        oracle_free_world(world);
        oracle_free_program(program);
    }
}
