use dp_ffi::phys::*;
use dp_oracle::phys::*;
use dp_oracle::sv_move::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    // In a landscape that is the same for both, and takes most of the time.
    let mut fields = [0.0; 2 * FIELDS];
    for entity in fields.chunks_exact_mut(FIELDS) {
        entity[MINS..][..3].copy_from_slice(&[-16.0, -16.0, -24.0]);
        entity[MAXS..][..3].copy_from_slice(&[16.0, 16.0, 32.0]);
    }
    let mut globals = [0.0; GLOBALS];
    // SAFETY: the program has these entities, and only this thread uses the engine.
    unsafe {
        let fields = (&raw mut fields).cast::<f32>();
        let program = oracle_walkers(2, fields, globals.as_mut_ptr());
        oracle_landscape(1, 18.0, 0, 0, true);
        oracle_stuck_worlds(1, 1, 1, 0.031_25, 0.031_25);
        let entity = oracle_walker(1);
        for (name, height) in [("free", 100.0), ("stuck", -20.0)] {
            let back = || {
                let origin = fields.add(FIELDS + ORIGIN);
                origin.cast::<[f32; 3]>().write([0.0, 0.0, height]);
            };
            bench.compare(
                &format!("PHYS_NudgeOutOfSolid, {name}"),
                &mut || {
                    back();
                    c_PHYS_NudgeOutOfSolid(program, entity);
                },
                &mut || {
                    back();
                    PHYS_NudgeOutOfSolid(program, entity);
                },
            );
        }
        let mut offset = [0.0; 3];
        let back = || {
            let origin = fields.add(FIELDS + ORIGIN);
            origin.cast::<[f32; 3]>().write([0.0, 0.0, -20.0]);
        };
        let to = &raw mut offset;
        bench.compare(
            "PHYS_UnstickEntityReturnOffset",
            &mut || {
                back();
                c_PHYS_UnstickEntityReturnOffset(program, entity, to);
            },
            &mut || {
                back();
                PHYS_UnstickEntityReturnOffset(program, entity, to);
            },
        );
    }
}
