//! `phys.c` against its Rust replacement, in the made-up landscape of `sv_move.rs`: the
//! same traces with the same numbers, and the same entities and results afterwards.

use std::ffi::c_int;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::message::Message;
use dp_ffi::phys::*;
use dp_ffi::program::Program;
use dp_oracle::com_msg::oracle_catch;
use dp_oracle::{Rng, console, phys::*, sv_move::*};

/// The programs and worlds are the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

const COUNT: usize = 3;
type Fields = [f32; COUNT * FIELDS];

#[derive(Clone, Copy, Debug)]
enum Action {
    Test([f32; 3]),
    Search,
    Nudge,
}

/// Which worlds there are, see `oracle_stuck_worlds`.
#[derive(Clone, Copy, Debug)]
struct Setup {
    seed: u32,
    /// 0 for the server, 1 for the client, 2 for the menu.
    program: c_int,
    worlds: [c_int; 2],
    clip_nodes: c_int,
    spaces: [f32; 2],
}

struct Call {
    program: *mut Program,
    action: Action,
    rust: bool,
    result: c_int,
    offset: [f32; 3],
}

extern "C" fn run(_: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call;
    // SAFETY: the test passes a complete `Call`, and the program has the entity 1.
    unsafe {
        let Call {
            program,
            action,
            rust,
            ..
        } = *call;
        let entity = oracle_walker(1);
        let offset = &raw mut (*call).offset;
        let side = usize::from(rust);
        (*call).result = match action {
            Action::Test(offset) => {
                let test = [c_PHYS_TestEntityPosition, PHYS_TestEntityPosition][side];
                test(program, entity, &offset).into()
            }
            Action::Search => [
                c_PHYS_UnstickEntityReturnOffset,
                PHYS_UnstickEntityReturnOffset,
            ][side](program, entity, offset),
            Action::Nudge => [c_PHYS_NudgeOutOfSolid, PHYS_NudgeOutOfSolid][side](program, entity),
        };
    }
}

/// The calls, whether the engine was ended, the result, the offset, and all numbers of
/// the entities.
type Outcome = (String, bool, c_int, Vec<u32>, Vec<u32>);

fn act(fields: &Fields, setup: Setup, action: Action, rust: bool) -> Outcome {
    let mut fields = *fields;
    let mut globals = [0.0; GLOBALS];
    let mut call = Call {
        program: null_mut(),
        action,
        rust,
        result: 99,
        offset: [7.0; 3],
    };
    // SAFETY: only this thread uses the engine, and the memory is there long enough.
    let stopped = unsafe {
        let count = COUNT as c_int;
        let server = oracle_walkers(count, fields.as_mut_ptr(), globals.as_mut_ptr());
        oracle_landscape(setup.seed, 18.0, 0, 0, false);
        call.program = match setup.program {
            0 => server,
            other => oracle_share_program(other),
        };
        let ([server, client], [server_space, client_space]) = (setup.worlds, setup.spaces);
        oracle_stuck_worlds(server, client, setup.clip_nodes, server_space, client_space);
        oracle_catch(run, null_mut(), 0, &raw mut call as u64)
    };
    // Different kinds of what isn't a number don't matter.
    let calls = String::from_utf8(console()).unwrap();
    let calls = calls.replace("-nan", "nan").replace("nan(ind)", "nan");
    let bits = |numbers: &[f32]| -> Vec<u32> {
        let numbers = numbers.iter();
        numbers
            .map(|x| if x.is_nan() { f32::NAN } else { *x }.to_bits())
            .collect()
    };
    let offset = bits(&call.offset);
    (calls, stopped, call.result, offset, bits(&fields))
}

fn compare(fields: &Fields, setup: Setup, action: Action) -> Outcome {
    let c = act(fields, setup, action, false);
    let rust = act(fields, setup, action, true);
    assert_eq!(c.0, rust.0, "{action:?} {setup:?}");
    assert!(c == rust, "{action:?} {setup:?}\n{c:?}\n{rust:?}");
    rust
}

fn some_fields(rng: &mut Rng) -> Fields {
    let mut fields = [0.0; COUNT * FIELDS];
    for entity in fields.chunks_exact_mut(FIELDS) {
        for i in 0..2 {
            entity[ORIGIN + i] = (rng.signed() * 200.0) as f32;
        }
        entity[ORIGIN + 2] = (rng.signed() * 40.0) as f32 + 20.0;
        let width = [0.0, 0.01, 4.0, 16.0, 32.0][rng.below(5)];
        entity[MINS..][..2].fill(-width);
        entity[MAXS..][..2].fill(width);
        if width > 0.0 {
            entity[MINS + 2] = [-24.0, 0.0][rng.below(2)];
            entity[MAXS + 2] = [0.03, 6.0, 32.0, 80.0][rng.below(4)];
        }
        entity[MOVE_TYPE] = [0.0, 3.0, 33.0][rng.below(3)];
    }
    fields
}

fn some_setup(rng: &mut Rng) -> Setup {
    let mut world = || [0, 1, 1, 1, 2, 2][rng.below(6)];
    let worlds = [world(), world()];
    Setup {
        seed: rng.bits() as u32,
        program: rng.below(2) as c_int,
        worlds,
        clip_nodes: rng.below(2) as c_int,
        spaces: [(); 2].map(|()| [0.031_25, 0.031_25, 0.0, 2.0, -1.0][rng.below(5)]),
    }
}

fn some_action(rng: &mut Rng) -> Action {
    match rng.below(4) {
        0 => Action::Test([(); 3].map(|()| [0.0, 1.0, -1.0, 0.005, 20.0][rng.below(5)])),
        1 => Action::Search,
        _ => Action::Nudge,
    }
}

#[test]
fn getting_out_matches() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(21);
    // For searching and nudging: stuck, free and freed. Then traces that ended in
    // something solid, and nudging in the second round.
    let mut counts = [[0; 3]; 2];
    let [mut bad_ends, mut second_round, mut refused] = [0; 3];
    for _ in 0..150_000 {
        let fields = some_fields(&mut rng);
        let setup = some_setup(&mut rng);
        let action = some_action(&mut rng);
        let used = setup.worlds[setup.program as usize];
        let searches = !matches!(action, Action::Nudge) || used == 2;
        if searches && setup.worlds[0] == 0 {
            // C looks into the server's world, which isn't there (bug 43 in
            // `KNOWN_BUGS.md`). Rust only has to come back.
            act(&fields, setup, action, true);
            refused += 1;
            continue;
        }
        let (calls, stopped, result, ..) = compare(&fields, setup, action);
        assert!(!stopped);
        let kind = match action {
            Action::Test(_) => continue,
            Action::Search => 0,
            Action::Nudge => 1,
        };
        counts[kind][[1, 0, 2][(result + 1) as usize]] += 1;
        bad_ends += usize::from(calls.contains("NOT using it"));
        second_round += usize::from(kind == 1 && !searches && calls.contains(", 3 1 1001"));
    }
    // The comparison is only worth something if these happened.
    let all = counts.as_flattened();
    assert!(
        all.iter().all(|&count| count > 1_000),
        "stuck, free, freed: {counts:?}"
    );
    let others = [bad_ends, second_round, refused];
    assert!(
        others.iter().all(|&count| count > 500),
        "bad end, second round, no server: {others:?}"
    );
}

/// Numbers that are too large, infinite, or aren't any.
#[test]
fn strange_numbers_match() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(22);
    let strange = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e5, -0.0];
    for _ in 0..20_000 {
        let mut fields = some_fields(&mut rng);
        let mut setup = some_setup(&mut rng);
        setup.worlds[0] = 1 + rng.below(2) as c_int;
        for _ in 0..1 + rng.below(2) {
            // Not heights, because C searches up to a third of them.
            let places = [
                MINS,
                MAXS,
                MAXS + 1,
                ORIGIN,
                ORIGIN + 1,
                ORIGIN + 2,
                MOVE_TYPE,
            ];
            fields[FIELDS + places[rng.below(places.len())]] = strange[rng.below(6)];
        }
        compare(&fields, setup, some_action(&mut rng));
    }
}

#[test]
fn other_programs_are_refused() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(23);
    let setup = Setup {
        program: 2,
        ..some_setup(&mut rng)
    };
    let (message, stopped, ..) = compare(&some_fields(&mut rng), setup, Action::Nudge);
    assert!(stopped && message.contains("cannot be called from menu VM"));
}
