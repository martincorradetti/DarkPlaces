use std::ffi::c_int;
use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::program::Program;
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

    // SAFETY: two worlds with their own entities, which nothing else uses.
    unsafe {
        oracle_set_cell_size(128.0);
        let new = || (oracle_world(), oracle_program(ENTITIES as c_int));
        let (c, rust) = (new(), new());
        let (mins, maxs) = ([-3000.0; 3], [3000.0; 3]);
        c_World_SetSize(c.0, c"".as_ptr(), &mins, &maxs, c.1);
        World_SetSize(rust.0, c"".as_ptr(), &mins, &maxs, rust.1);

        type Function = unsafe extern "C" fn(
            *mut World,
            *mut dp_ffi::program::Entity,
            *const Vec3,
            *const Vec3,
            bool,
        );
        let link = |function: Function, (world, program): (*mut World, *mut Program)| {
            for (i, [mins, maxs]) in objects.iter().enumerate().skip(1) {
                function(world, (*program).entities.add(i), mins, maxs, false);
            }
        };
        for (program, _) in [(c.1, ()), (rust.1, ())] {
            for i in 0..ENTITIES {
                *(*(*program).entities.add(i)).fields.add(3) = 2.0;
            }
        }
        link(c_World_LinkEdict, c);
        link(World_LinkEdict, rust);
        bench.compare(
            "World_LinkEdict, 511",
            &mut || link(c_World_LinkEdict, c),
            &mut || link(World_LinkEdict, rust),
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
                        black_box(c_World_EntitiesInBox(c.0, mins, maxs, 512, list));
                    }
                },
                &mut || {
                    for [mins, maxs] in boxes {
                        let list = rust_list.as_mut_ptr();
                        black_box(World_EntitiesInBox(rust.0, mins, maxs, 512, list));
                    }
                },
            );
        }
        for (world, program) in [c, rust] {
            oracle_free_world(world);
            oracle_free_program(program);
        }
    }
}
