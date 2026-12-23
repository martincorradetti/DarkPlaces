use dp_ffi::program::ARGUMENT;
use dp_ffi::sv_move::*;
use dp_oracle::sv_move::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    // The entities 1 to 3 walk to 4. The landscape itself takes most of the time, but it is
    // the same for both.
    let mut fields = [0.0; 5 * FIELDS];
    for (number, entity) in fields.chunks_exact_mut(FIELDS).enumerate() {
        entity[ORIGIN] = number as f32 * 100.0;
        entity[MINS..][..2].fill(-16.0);
        entity[MAXS..][..3].copy_from_slice(&[16.0, 16.0, 40.0]);
        entity[FLAGS] = 512.0;
        entity[GOAL] = f32::from_bits(4);
        entity[YAW_SPEED] = 90.0;
    }
    let mut globals = [0.0; GLOBALS];
    globals[ARGUMENT] = 8.0;
    globals[CURRENT] = f32::from_bits(1);
    let start = fields;
    // SAFETY: the program has these entities, and only this thread uses the server.
    unsafe {
        let (fields, globals) = ((&raw mut fields).cast::<f32>(), (&raw mut globals).cast());
        let program = oracle_walkers(5, fields, globals);
        oracle_landscape(1, 18.0, 0, 0, true);
        let entity = oracle_walker(1);
        bench.compare(
            "SV_CheckBottom",
            &mut || _ = c_SV_CheckBottom(entity),
            &mut || _ = SV_CheckBottom(entity),
        );
        let step = [0.5, 0.0, 0.0];
        let back = || fields.copy_from(start.as_ptr(), start.len());
        bench.compare(
            "SV_movestep",
            &mut || {
                back();
                c_SV_movestep(entity, &step, true, false, false);
            },
            &mut || {
                back();
                SV_movestep(entity, &step, true, false, false);
            },
        );
        bench.compare(
            "VM_SV_MoveToGoal",
            &mut || {
                back();
                c_VM_SV_MoveToGoal(program);
            },
            &mut || {
                back();
                VM_SV_MoveToGoal(program);
            },
        );
    }
}
