use dp_ffi::com_ents4::*;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    // One frame with 200 entities: committed, then acknowledged.
    // SAFETY: the pool is one of the engine's stand-ins.
    let [c, rust] = unsafe {
        [
            c_EntityFrame4_AllocDatabase(oracle_pool()),
            EntityFrame4_AllocDatabase(oracle_pool()),
        ]
    };
    let states: Vec<_> = (0..200)
        .map(|number| EntityState {
            number,
            ..EntityState::DEFAULT
        })
        .collect();
    let (mut c_frame, mut rust_frame) = (0, 0);
    bench.compare(
        "EntityFrame4 commit and ack 200",
        // SAFETY: the database is valid, and the commit begun before adding to it.
        &mut || unsafe {
            c_frame += 1;
            oracle_begin_commit(c, 0, c_frame);
            for state in &states {
                c_EntityFrame4_AddCommitEntity(c, state);
            }
            c_EntityFrame4_AckFrame(c, c_frame, 1);
        },
        // SAFETY: as above.
        &mut || unsafe {
            rust_frame += 1;
            oracle_begin_commit(rust, 0, rust_frame);
            for state in &states {
                EntityFrame4_AddCommitEntity(rust, state);
            }
            EntityFrame4_AckFrame(rust, rust_frame, 1);
        },
    );
    // SAFETY: allocated above and not used again.
    unsafe {
        c_EntityFrame4_FreeDatabase(c);
        EntityFrame4_FreeDatabase(rust);
    }
}
