use std::ffi::c_int;
use std::hint::black_box;
use std::ptr::null_mut;

use dp_ffi::cl_collision::*;
use dp_ffi::collision::{Collision_Cache_Reset, Collision_Init};
use dp_math::vector::Vec3;
use dp_oracle::cl_collision::*;
use dp_oracle::cl_ents_nq::oracle_free_view;
use dp_oracle::collision::{c_Collision_Cache_Reset, c_Collision_Init};
use dp_oracle::{Rng, console};

use crate::Bench;

const TRACES: usize = 64;

/// A map with doors, players, and entities of the client's program. All of them are boxes,
/// which costs the same for both versions.
pub fn run(bench: &Bench) {
    let mut rng = Rng(82);
    let mut place = |size: f64| -> Vec3 { std::array::from_fn(|_| (rng.signed() * size) as f32) };
    let brick = |size: f32| Brick {
        bounds: [[[-size; 3], [size; 3]]; 3],
        contents: 1,
        functions: 15,
    };
    let bricks = [brick(8.0), brick(32.0)];
    let players = 8;
    let things: Vec<_> = (0..40)
        .map(|i| Thing {
            model: 1,
            origin: place(1000.0),
            angles: [0.0; 3],
            alpha: 1.0,
            effects: 0,
            flags: 0,
            sent_effects: 0,
            frame: 0,
            points: 0,
            active: true,
            map: i > players,
            named: true,
        })
        .collect();
    let body = Body {
        frame: 0,
        weight: 1.0,
        bones: 0,
        free: false,
    };
    let bodies = [body; BODIES];
    let mut fields = vec![0.0; BODIES * place::COUNT];
    for (i, body) in fields.chunks_exact_mut(place::COUNT).enumerate() {
        // Every fourth has a model.
        body[place::SOLID] = if i % 4 == 0 { 4.0 } else { 3.0 };
        body[place::MODEL] = 2.0;
        body[place::MINS..][..3].fill(-16.0);
        body[place::MAXS..][..3].fill(16.0);
        body[place::ORIGIN..][..3].copy_from_slice(&place(1000.0));
    }
    let scene = Scene {
        world: 0,
        things: things.len() as c_int,
        bodies: BODIES as c_int,
        players,
        this_player: 1,
        game: 0,
        debug: 0,
        chase: 0,
        link_all: 1,
        patience: 0,
        quiet: true,
        player: [[-16.0; 3], [16.0; 3]],
    };
    let starts = [(); TRACES].map(|()| place(1000.0));
    let ends = [(); TRACES].map(|()| place(1000.0));
    let near: [Vec3; TRACES] =
        std::array::from_fn(|i| std::array::from_fn(|j| starts[i][j] + ends[i][j] / 20.0));

    // SAFETY: nothing else uses the client, and everything exists until the end.
    unsafe {
        c_Collision_Init();
        Collision_Init();
        oracle_scene_models(bricks.as_ptr(), bricks.len() as c_int);
        let program = oracle_scene(
            &scene,
            things.as_ptr(),
            bodies.as_ptr(),
            fields.as_mut_ptr(),
        );
        c_Collision_Cache_Reset(true);
        Collision_Cache_Reset(true);
        console();
        let entities = (*program).entities;
        let link = |function: unsafe extern "C" fn(*mut dp_ffi::program::Entity)| {
            for i in 1..BODIES {
                function(entities.add(i));
            }
        };
        link(CL_LinkEdict);
        bench.compare(
            "CL_LinkEdict, 63",
            &mut || link(c_CL_LinkEdict),
            &mut || link(CL_LinkEdict),
        );
        let mut hit = 0;
        let hit = &raw mut hit;
        let (all, body, extend) = (0x21, entities.add(1), 16.0);
        bench.compare(
            "CL_TracePoint, 64",
            &mut || {
                for start in &starts {
                    let trace = c_CL_TracePoint;
                    black_box(trace(start, 0, body, all, 0, 0, true, true, hit, true));
                }
            },
            &mut || {
                for start in &starts {
                    let trace = CL_TracePoint;
                    black_box(trace(start, 0, body, all, 0, 0, true, true, hit, true));
                }
            },
        );
        for (name, ends) in [("near", &near), ("far", &ends)] {
            let line = |trace: TraceLine| {
                for (start, end) in starts.iter().zip(ends) {
                    black_box(trace(
                        start, end, 0, body, all, 0, 0, extend, true, true, hit, true, false,
                    ));
                }
            };
            bench.compare(
                &format!("CL_TraceLine, {name}, 64"),
                &mut || line(c_CL_TraceLine),
                &mut || line(CL_TraceLine),
            );
            let (mins, maxs) = ([-16.0; 3], [16.0; 3]);
            let sweep = |trace: TraceBox| {
                for (start, end) in starts.iter().zip(ends) {
                    black_box(trace(
                        start, &mins, &maxs, end, 0, body, all, 0, 0, extend, true, true, hit, true,
                    ));
                }
            };
            bench.compare(
                &format!("CL_TraceBox, {name}, 64"),
                &mut || sweep(c_CL_TraceBox),
                &mut || sweep(CL_TraceBox),
            );
        }
        bench.compare(
            "CL_Cache_TraceLineSurfaces, 64",
            &mut || {
                for (start, end) in starts.iter().zip(&near) {
                    black_box(c_CL_Cache_TraceLineSurfaces(start, end, 0, 1, 0, 0));
                }
            },
            &mut || {
                for (start, end) in starts.iter().zip(&near) {
                    black_box(CL_Cache_TraceLineSurfaces(start, end, 0, 1, 0, 0));
                }
            },
        );
        let (mut impact, none) = ([0.0; 3], null_mut());
        let impact = &raw mut impact;
        bench.compare(
            "CL_SelectTraceLine, 64",
            &mut || {
                for (start, end) in starts.iter().zip(&ends) {
                    black_box(c_CL_SelectTraceLine(
                        start,
                        end,
                        impact,
                        none,
                        hit,
                        none.cast(),
                    ));
                }
            },
            &mut || {
                for (start, end) in starts.iter().zip(&ends) {
                    black_box(CL_SelectTraceLine(
                        start,
                        end,
                        impact,
                        none,
                        hit,
                        none.cast(),
                    ));
                }
            },
        );
        oracle_free_view();
    }
}
