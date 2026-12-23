//! `sv_ents4.c` against its Rust replacement: the same frames for a client, and the same
//! database afterwards, while frames arrive or get lost.

use std::ffi::c_int;
use std::mem::offset_of;
use std::ptr::null;

use dp_ffi::com_ents4::*;
use dp_ffi::database4::Commit;
use dp_ffi::message::Message;
use dp_ffi::sv_ents4::EntityFrame4_WriteFrame;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::*;
use dp_oracle::com_msg::{oracle_catch, oracle_message, oracle_message_state};
use dp_oracle::protocol::oracle_set_protocol;
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::world::{oracle_free_program, oracle_program};
use dp_oracle::{Rng, console, sv_ents4::*};

#[test]
fn layout_matches() {
    let mut c = [0; 16];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_database4_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Database>(),
        offset_of!(Database, reference.frame),
        offset_of!(Database, commits),
        size_of::<Commit>(),
        offset_of!(Commit, count),
        offset_of!(Commit, states),
        offset_of!(Database, current),
        offset_of!(Database, current_entity),
        offset_of!(Database, latest_frame),
    ];
    assert_eq!(c[..count], rust);
}

/// Changes a few things that are sent.
fn change(rng: &mut Rng, state: &mut EntityState) {
    for _ in 0..rng.below(4) {
        match rng.below(8) {
            0 => state.origin[rng.below(3)] = rng.signed() as f32 * 1_000.0,
            1 => state.angles[rng.below(3)] = rng.signed().abs() as f32 * 359.0,
            2 => state.frame = rng.below(400) as u16,
            3 => state.model = rng.below(400) as u16,
            4 => state.effects = rng.bits() as i32,
            5 => state.flags = rng.bits() as u8,
            6 => state.light[rng.below(4)] = rng.bits() as u16,
            _ => state.skin = rng.bits() as u8,
        }
    }
}

type Write = unsafe extern "C" fn(
    *mut Message,
    c_int,
    *mut Database,
    c_int,
    *const *const EntityState,
) -> bool;

/// The arguments of a call.
struct Call {
    write: Write,
    space: c_int,
    database: *mut Database,
    states: *const *const EntityState,
    count: usize,
    result: Option<bool>,
}

extern "C" fn write(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call;
    // SAFETY: the test passes a complete `Call`.
    unsafe {
        let Call {
            write,
            space,
            database,
            states,
            count,
            ..
        } = *call;
        let result = write(message, space, database, count as c_int, states);
        (*call).result = Some(result);
    }
}

/// What a commit contains.
fn commits(d: *const Database) -> Vec<(c_int, Vec<EntityState>)> {
    // SAFETY: a database, whose commits have as many states as they say.
    unsafe {
        let commits = &(*d).commits;
        commits
            .iter()
            .map(|commit| {
                let count = commit.count as usize;
                let states = (0..count).map(|i| *commit.states.add(i)).collect();
                (commit.frame, states)
            })
            .collect()
    }
}

/// All in one test, because the server is the same for all threads.
#[test]
fn frames_match() {
    let mut rng = Rng(4);
    // C reads the state behind the last one (bug 8 in `KNOWN_BUGS.md`). It gets this one,
    // which isn't any that it looks for. Rust gets a null pointer there.
    let nobody = EntityState::DEFAULT;
    let (mut frames, mut refused, mut partial) = (0, 0, 0);
    let (mut aborted, mut restarted, mut bytes, mut printed) = (0, 0, 0, 0);
    for case in 0..1_500 {
        let entities = [2, 1 + rng.below(20), 1 + rng.below(300)][rng.below(3)].max(1);
        // SAFETY: both databases and the program are made and freed here.
        unsafe {
            let before = oracle_allocations();
            let program = oracle_program(entities as c_int);
            oracle_use_program(program);
            let c = c_EntityFrame4_AllocDatabase(oracle_pool());
            let rust = EntityFrame4_AllocDatabase(oracle_pool());
            // DP4, or one that writes positions in another way.
            oracle_set_protocol([5, 7][rng.below(8) / 7]);
            let verbosity = [0, 2, 10][case % 3];
            let mut world: Vec<_> = (0..entities)
                .map(|number| {
                    // Some are sent in another way.
                    let send = c_int::from(rng.below(12) == 0);
                    let class = [0, 1, 9][rng.below(3)];
                    oracle_set_entity(number as c_int, send, class, &nobody);
                    EntityState {
                        number: number as u16,
                        active: 1,
                        ..EntityState::DEFAULT
                    }
                })
                .collect();
            let mut visible = vec![false; entities];
            // Whether the client gets nearly everything, or not much.
            let losses = [1, 4, 40][rng.below(3)];
            for step in 0..[10, 90][rng.below(2)] {
                let place = format!("case {case} step {step}");
                for (state, visible) in world.iter_mut().zip(&mut visible) {
                    if rng.below(4) == 0 {
                        change(&mut rng, state);
                    }
                    if rng.below(6) == 0 {
                        *visible = !*visible;
                    }
                    // Not controlled by the server, which counts as gone.
                    state.active = [1, 1, 1, 2][rng.below(40) / 13];
                }
                let states: Vec<_> = world
                    .iter()
                    .zip(&visible)
                    .filter(|(state, visible)| **visible && state.number > 0)
                    .map(|(state, _)| std::ptr::from_ref(state))
                    .collect();
                let list = |end| -> Vec<_> { states.iter().copied().chain([end]).collect() };
                let (c_states, rust_states) = (list(&raw const nobody), list(null()));

                let space = [30_000, rng.below(300)][rng.below(2)];
                let capacity = [30_000, rng.below(300)][usize::from(rng.below(12) == 0)];
                let overflow = rng.below(2) == 0;
                let used = rng.below(20).min(capacity);
                let mut outcomes = Vec::new();
                for (database, function, list) in [
                    (c, c_EntityFrame4_WriteFrame as Write, &c_states),
                    (rust, EntityFrame4_WriteFrame, &rust_states),
                ] {
                    let mut data = vec![0xaa; 30_000];
                    let mut call = Call {
                        write: function,
                        space: space as c_int,
                        database,
                        states: list.as_ptr(),
                        count: states.len(),
                        result: None,
                    };
                    let mut message = std::mem::zeroed();
                    let start = data.as_mut_ptr();
                    oracle_message(&mut message, start, capacity as c_int, overflow);
                    message.size = used as c_int;
                    oracle_set_verbosity(verbosity);
                    let left = oracle_catch(write, &mut message, 0, (&raw mut call) as u64);
                    oracle_set_verbosity(0);
                    let mut state = [0; 5];
                    oracle_message_state(&message, &mut state);
                    let numbers = [(*database).latest_frame, (*database).current_entity];
                    let current = (*database).current;
                    let current = if current.is_null() {
                        None
                    } else {
                        let commits = &raw const (*database).commits;
                        Some(current.cast_const().offset_from(commits.cast::<Commit>()))
                    };
                    let result = (left, call.result, state, numbers, current);
                    outcomes.push((result, console(), data));
                }
                let [c_out, rust_out] = &outcomes[..] else {
                    unreachable!()
                };
                assert_eq!(rust_out.0, c_out.0, "{place}: result");
                assert_eq!(rust_out.1, c_out.1, "{place}: console");
                let different = (0..30_000).find(|&i| rust_out.2[i] != c_out.2[i]);
                assert_eq!(different, None, "{place}: byte");
                let same = commits(c) == commits(rust);
                assert!(same, "{place}: commits");

                let (left, result, state, numbers, _) = c_out.0;
                frames += usize::from(result == Some(true));
                refused += usize::from(result == Some(false));
                partial += usize::from(result == Some(true) && numbers[1] < entities as c_int);
                aborted += usize::from(left);
                restarted += state[0] as usize;
                bytes += state[2] as usize;
                printed += c_out.1.len();
                if left {
                    // The engine would end the game.
                    break;
                }
                // The client has received this frame or an older one, or nothing.
                if rng.below(losses) == 0 {
                    let frame = numbers[0] - (rng.below(4) / 2) as c_int;
                    let result = c_EntityFrame4_AckFrame(c, frame, 1);
                    assert_eq!(EntityFrame4_AckFrame(rust, frame, 1), result, "{place}");
                }
            }
            oracle_use_program(program);
            c_EntityFrame4_FreeDatabase(c);
            EntityFrame4_FreeDatabase(rust);
            oracle_free_program(program);
            assert_eq!(oracle_allocations(), before);
        }
    }
    let counts = [
        frames / 10,
        refused,
        partial,
        aborted,
        restarted,
        bytes / 1_000,
        printed / 1_000,
    ];
    assert!(counts.iter().all(|&count| count > 300), "{counts:?}");
}
