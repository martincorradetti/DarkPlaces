//! `com_ents4.c` against its Rust replacement.

use dp_ffi::com_ents4::*;
use dp_net::entity::EntityState;
use dp_oracle::{Rng, com_ents4::*, console};

/// An entity with values in fields of each kind. Both sides copy whole states.
fn random_state(rng: &mut Rng, number: usize) -> EntityState {
    let mut state = EntityState::DEFAULT;
    state.number = number as u16;
    state.time = rng.signed();
    state.origin = [0; 3].map(|_| rng.signed() as f32);
    state.model = rng.bits() as u16;
    state.active = rng.below(3) as u8;
    state.blend[3].weight = rng.signed() as f32;
    state.skeleton[1] = rng.bits() as usize;
    state
}

#[test]
fn layout_and_default_match() {
    // SAFETY: a constant, and a function without arguments.
    let (default, size) = unsafe { (c_defaultstate, oracle_database4_size()) };
    assert_eq!(EntityState::DEFAULT, default);
    assert_eq!(size_of::<Database>(), size);
}

/// All in one test, because the verbosity applies to all threads.
#[test]
fn updates_match() {
    let mut rng = Rng(29);
    let mut found = [0; 2];
    let mut messages = 0;
    for case in 0..2_000 {
        // SAFETY: both databases are made and freed here, and used as the engine
        // does: states are only added to a commit that was begun.
        unsafe {
            oracle_set_verbosity([0, 1, 3][case % 3]);
            let before = oracle_allocations();
            let c = c_EntityFrame4_AllocDatabase(oracle_pool());
            let rust = EntityFrame4_AllocDatabase(oracle_pool());
            let mut frame = 0;
            let entities = [5, 40, 700][rng.below(3)];
            for step in 0..60 {
                let used = oracle_commits(c);
                assert_eq!(oracle_commits(rust), used, "case {case} step {step}");
                match rng.below(8) {
                    0..4 if used != u64::MAX => {
                        // Sometimes the engine takes the first free one, sometimes
                        // the last.
                        let commit = if rng.below(2) == 0 {
                            used.trailing_ones()
                        } else {
                            63 - used.leading_ones()
                        };
                        frame += 1 + rng.below(2) as i32;
                        for d in [c, rust] {
                            oracle_begin_commit(d, commit as i32, frame);
                        }
                        let mut number = rng.below(3);
                        for _ in 0..rng.below(40) {
                            let state = random_state(&mut rng, number);
                            c_EntityFrame4_AddCommitEntity(c, &state);
                            EntityFrame4_AddCommitEntity(rust, &state);
                            number += 1 + rng.below(entities / 5);
                        }
                    }
                    0..6 => {
                        let old = frame - rng.below(6) as i32;
                        let acked = if rng.below(8) == 0 { -1 } else { old };
                        let result = c_EntityFrame4_AckFrame(c, acked, 1);
                        let printed = console();
                        assert_eq!(EntityFrame4_AckFrame(rust, acked, 1), result);
                        assert_eq!(console(), printed, "case {case} step {step}");
                        found[result as usize] += 1;
                        messages += printed.len();
                    }
                    6 => {
                        let number = rng.below(entities) as i32;
                        let expected = *c_EntityFrame4_GetReferenceEntity(c, number);
                        assert_eq!(*EntityFrame4_GetReferenceEntity(rust, number), expected);
                    }
                    _ if rng.below(8) == 0 => {
                        c_EntityFrame4_ResetDatabase(c);
                        EntityFrame4_ResetDatabase(rust);
                    }
                    _ => {}
                }
            }
            for number in 0..entities as i32 {
                let expected = *c_EntityFrame4_GetReferenceEntity(c, number);
                let state = *EntityFrame4_GetReferenceEntity(rust, number);
                assert_eq!(state, expected, "case {case} entity {number}");
            }
            c_EntityFrame4_FreeDatabase(c);
            assert!(oracle_allocations() > before);
            EntityFrame4_FreeDatabase(rust);
            assert_eq!(oracle_allocations(), before);
        }
    }
    assert!(found[0] > 1_000 && found[1] > 1_000, "{found:?}");
    assert!(messages > 100_000, "{messages}");
}
