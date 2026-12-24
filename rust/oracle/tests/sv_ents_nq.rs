//! `sv_ents_nq.c` against its Rust replacement: the same frames for a client.

use std::ffi::c_int;
use std::mem::offset_of;

use dp_ffi::message::Message;
use dp_ffi::program::{ARGUMENT, Field, Global, Private, Program, RETURN};
use dp_ffi::sv_ents_nq::EntityFrameQuake_WriteFrame;
use dp_net::entity::EntityState;
use dp_oracle::com_ents4::oracle_set_verbosity;
use dp_oracle::com_msg::{oracle_catch, oracle_message, oracle_message_state};
use dp_oracle::protocol::oracle_set_protocol;
use dp_oracle::world::{oracle_free_program, oracle_program};
use dp_oracle::{Rng, console, sv_ents_nq::*};

const ENTITIES: usize = 600;

#[test]
fn layout_matches() {
    let mut c = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_server_program_layout(c.as_mut_ptr()) };
    let place = |field: Field| offset_of!(Program, fields) + field as usize * size_of::<c_int>();
    let global =
        |global: Global| offset_of!(Program, global_places) + global as usize * size_of::<c_int>();
    let rust = [
        0, // the first in the list
        place(Field::SendEntity),
        place(Field::ClassName),
        offset_of!(Private, baseline),
        offset_of!(Private, skeleton),
        place(Field::Angles),
        place(Field::Enemy),
        place(Field::Flags),
        place(Field::Goal),
        place(Field::Ground),
        place(Field::IdealYaw),
        place(Field::Maxs),
        place(Field::Mins),
        place(Field::Origin),
        place(Field::MoveType),
        offset_of!(Program, global_places),
        global(Global::Current),
        offset_of!(Program, globals),
        offset_of!(Program, argument_count),
        offset_of!(Program, error),
        RETURN,
        ARGUMENT,
        place(Field::Velocity),
        place(Field::ViewOffset),
        place(Field::DeadFlag),
        place(Field::Message),
        global(Global::Intermission),
        global(Global::KilledMonsters),
        global(Global::TotalMonsters),
        offset_of!(Program, entity_size),
        offset_of!(Program, string_buffers),
    ];
    assert_eq!(c[..count], rust);
}

/// A number of any size that occurs in a map, often one that is easy to repeat.
fn float(rng: &mut Rng) -> f32 {
    match rng.below(4) {
        0 => [0.0, -0.0, 1.0, 90.0][rng.below(4)],
        1 => rng.signed() as f32 * 100_000.0,
        2 => (rng.below(2_000) as f32 - 1_000.0) / 16.0,
        _ => rng.signed() as f32 * 500.0,
    }
}

/// Changes some fields of a state. Those that aren't sent change too.
fn change(rng: &mut Rng, state: &mut EntityState) {
    // From nearly nothing to nearly everything.
    let rare = 1 + rng.below(8);
    let maybe = |rng: &mut Rng| rng.below(rare) == 0;
    for i in 0..3 {
        if maybe(rng) {
            state.origin[i] = float(rng);
        }
        if maybe(rng) {
            state.angles[i] = float(rng);
        }
        if maybe(rng) {
            state.color_mod[i] = [rng.below(256), rng.below(40)][rng.below(2)] as u8;
        }
    }
    for number in [&mut state.model, &mut state.frame, &mut state.tag_entity] {
        if maybe(rng) {
            *number = (rng.bits() as u16) >> (rng.below(3) * 6);
        }
    }
    if maybe(rng) {
        state.effects = (rng.bits() as i32) >> rng.below(32);
    }
    for byte in [
        &mut state.colormap,
        &mut state.skin,
        &mut state.alpha,
        &mut state.scale,
        &mut state.glow_size,
        &mut state.glow_color,
        &mut state.flags,
        &mut state.light_style,
    ] {
        if maybe(rng) {
            *byte = [0, 255, rng.bits() as u8][rng.below(3)];
        }
    }
}

/// The arguments of a call.
struct Call {
    space: c_int,
    states: Vec<*const EntityState>,
    result: Option<bool>,
}

extern "C" fn c_write(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call;
    // SAFETY: the test passes a `Call`, and one state more than it says.
    unsafe {
        let count = (*call).states.len() as c_int - 1;
        let states = (*call).states.as_ptr();
        let result = c_EntityFrameQuake_WriteFrame(message, (*call).space, count, states);
        (*call).result = Some(result);
    }
}

extern "C" fn rust_write(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call;
    // SAFETY: as above.
    unsafe {
        let count = (*call).states.len() as c_int - 1;
        let states = (*call).states.as_ptr();
        let result = EntityFrameQuake_WriteFrame(message, (*call).space, count, states);
        (*call).result = Some(result);
    }
}

/// All in one test, because the server is the same for all threads.
#[test]
fn frames_match() {
    let mut rng = Rng(15);
    let (mut full, mut aborted, mut restarted, mut empty) = (0, 0, 0, 0);
    let (mut bytes, mut printed) = (0, 0);
    // SAFETY: no conditions. It is freed at the end.
    let program = unsafe { oracle_program(ENTITIES as c_int) };
    for case in 0..30_000 {
        let protocol = if rng.below(6) == 0 {
            rng.below(18) as c_int
        } else {
            9 + rng.below(7) as c_int
        };
        // Entities by ascending number, as the engine has them.
        let mut number = 0;
        let states: Vec<_> = (0..rng.below(12))
            .map(|_| {
                number += 1 + rng.below(ENTITIES / 12);
                number %= ENTITIES;
                let mut baseline = EntityState::DEFAULT;
                if rng.below(3) > 0 {
                    change(&mut rng, &mut baseline);
                }
                let mut state = EntityState {
                    number: number as u16,
                    ..baseline
                };
                change(&mut rng, &mut state);
                let send = c_int::from(rng.below(10) == 0);
                let class = [0, 1, 9][rng.below(3)];
                // SAFETY: the program has this entity, and one thread uses it.
                unsafe {
                    oracle_use_program(program);
                    oracle_set_entity(number as c_int, send, class, &baseline);
                }
                state
            })
            .collect();
        // One more than there are, which nothing may read.
        let pointers = states.iter().map(std::ptr::from_ref);
        let pointers: Vec<_> = pointers.chain([std::ptr::null()]).collect();

        // Messages with too little space stop at `space`. If the message itself is
        // smaller, it starts again or raises an error.
        let space = [8_000, rng.below(200)][rng.below(2)];
        let capacity = [8_000, 64 + rng.below(136)][rng.below(2)];
        let overflow = rng.below(2) == 0;
        let before = rng.below(20);
        let mut outcomes = Vec::new();
        for write in [c_write, rust_write] {
            let mut data = vec![0xaa; 8_000];
            let mut call = Call {
                space: space as c_int,
                states: pointers.clone(),
                result: None,
            };
            // SAFETY: the message has this much space, and the call is as expected.
            unsafe {
                oracle_set_protocol(protocol);
                oracle_set_verbosity(1 + (case % 3) / 2);
                let mut message = std::mem::zeroed();
                oracle_message(&mut message, data.as_mut_ptr(), capacity as c_int, overflow);
                message.size = before as c_int;
                let left = oracle_catch(write, &mut message, 0, (&raw mut call) as u64);
                let mut state = [0; 5];
                oracle_message_state(&message, &mut state);
                outcomes.push((left, call.result, state, console(), data));
            }
        }
        let [c, rust] = &outcomes[..] else {
            unreachable!()
        };
        assert_eq!(rust.0, c.0, "case {case}: error");
        assert_eq!(rust.1, c.1, "case {case}: result");
        assert_eq!(rust.2, c.2, "case {case}: message");
        assert_eq!(rust.3, c.3, "case {case}: console");
        let different = (0..8_000).find(|&i| rust.4[i] != c.4[i]);
        assert_eq!(different, None, "case {case} protocol {protocol}: byte");
        aborted += usize::from(c.0);
        empty += usize::from(c.1 == Some(false));
        restarted += c.2[0] as usize;
        full += usize::from(space < 200 && c.1 == Some(true));
        bytes += c.2[2] as usize;
        printed += c.3.len();
    }
    // SAFETY: made above.
    unsafe { oracle_free_program(program) };
    let counts = [
        full,
        aborted,
        restarted,
        empty,
        bytes / 1_000,
        printed / 1_000,
    ];
    assert!(counts.iter().all(|&count| count > 500), "{counts:?}");
}
