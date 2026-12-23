//! `cl_ents_nq.c` against its Rust replacement: the same entities from the same messages.

use std::ffi::{CStr, CString, c_int};

use dp_ffi::cl_ents_nq::{EntityFrameQuake_ISeeDeadEntities, EntityFrameQuake_ReadEntity};
use dp_net::entity::{EntityState, MAX_ENTITIES};
use dp_net::message::Protocol;
use dp_net::netquake::Update;
use dp_oracle::com_msg::{oracle_catch, oracle_error, oracle_message, oracle_message_state};
use dp_oracle::{Rng, cl_ents_nq::*};

/// How many entities can come in a message without making space for more.
const ENTITIES: usize = 256;

/// A number that messages can have.
fn float(rng: &mut Rng) -> f32 {
    match rng.below(3) {
        0 => [0.0, -0.0, 1.0, 90.0][rng.below(4)],
        1 => (rng.below(2_000) as f32 - 1_000.0) / 8.0,
        _ => rng.signed() as f32 * 5_000.0,
    }
}

fn state(rng: &mut Rng, number: usize) -> EntityState {
    let mut state = EntityState::DEFAULT;
    state.number = number as u16;
    state.active = [0, 1, 1, 1, 2][rng.below(5)];
    state.time = [1.0, 2.0][rng.below(2)];
    if rng.below(4) == 0 {
        return state;
    }
    state.origin = [(); 3].map(|()| float(rng));
    state.angles = [(); 3].map(|()| float(rng));
    state.effects = (rng.bits() as i32) >> rng.below(32);
    let short = |rng: &mut Rng| (rng.bits() as u16) >> (rng.below(3) * 6);
    (state.model, state.frame, state.trail) = (short(rng), short(rng), short(rng));
    let [a, b, c, d, e, f, g, h, i, j, ..] = u128::from(rng.bits()).to_le_bytes();
    (state.colormap, state.skin, state.alpha, state.scale) = (a, b, c, d);
    (state.glow_size, state.glow_color, state.flags) = (e, f, g);
    state.color_mod = [h, i, j];
    state
}

/// The rest of an update after its first byte, which is returned separately.
fn update(rng: &mut Rng, protocol: Protocol, expected: usize) -> (c_int, Vec<u8>) {
    let number = match rng.below(1_000) {
        0 => rng.below(65_536),
        1..20 => rng.below(1_000),
        20..40 => 32_768 + rng.below(100),
        40..60 => 0,
        _ => expected,
    };
    if rng.below(3) > 0 {
        // As the server writes it.
        let baseline = state(rng, number);
        let mut new = if rng.below(2) == 0 {
            baseline
        } else {
            state(rng, number)
        };
        new.origin[rng.below(3)] = float(rng);
        let update = Update::new(&new, &baseline, protocol);
        let mut bytes = update.bytes().to_vec();
        let first = c_int::from(bytes.remove(0) & 127);
        // Our server never sends changes since the last update.
        if update.flags & (1 << 15) != 0 && protocol != Protocol::NEHAHRAMOVIE && rng.below(2) == 0
        {
            bytes[1] |= 1;
        }
        return (first, bytes);
    }

    // With any flags.
    let movie = protocol == Protocol::NEHAHRAMOVIE;
    let mut flags = rng.bits() as u32 & rng.bits() as u32 | 1;
    if number > 255 {
        flags |= 1 << 14;
    }
    let mut bytes = vec![(flags >> 8) as u8];
    if flags & 1 << 15 != 0 && !movie {
        bytes.push((flags >> 16) as u8);
        if flags & 1 << 23 != 0 {
            bytes.push((flags >> 24) as u8);
        }
    }
    bytes.push(number as u8);
    if flags & 1 << 14 != 0 {
        bytes.push((number >> 8) as u8);
    }
    if movie {
        // Only the length of what has a fixed place before the transparency matters.
        let mut parts = 0;
        for (bit, length) in [
            (10, 1),
            (6, 1),
            (11, 1),
            (12, 1),
            (13, 1),
            (1, 2),
            (2, 2),
            (3, 2),
            (4, 1),
            (8, 1),
            (9, 1),
        ] {
            parts += if flags >> bit & 1 != 0 { length } else { 0 };
        }
        bytes.extend((0..parts).map(|_| rng.bits() as u8));
        for numbers in [
            [2.0, 1.0, 2.9, 3.0, -1.0],
            [0.0, 1.0, 0.5, -0.1, 0.001],
            [0.0, 1.0, 0.5, -3.0, 9.0],
        ] {
            let number: f32 = numbers[rng.below(5)];
            bytes.extend(number.to_le_bytes());
        }
    } else {
        bytes.extend((0..rng.below(60)).map(|_| rng.bits() as u8));
    }
    ((flags & 127) as c_int, bytes)
}

/// Everything that can be compared, floats as their bits.
#[derive(Debug, PartialEq)]
struct Outcome {
    /// What was wrong with the messages.
    errors: Vec<CString>,
    /// How much was read, how often too much, and how often this left with an error.
    message: [c_int; 3],
    numbers: [c_int; 7],
    states: Vec<[(EntityState, [u32; 6]); 3]>,
    known: Vec<u8>,
    active: Vec<u8>,
}

fn outcome() -> Outcome {
    use std::ptr::null_mut;
    let mut known = vec![0; MAX_ENTITIES];
    let mut active = known.clone();
    let mut numbers = [0; 7];
    // SAFETY: one thread uses the client, and there is enough space.
    let states = unsafe {
        oracle_viewed(null_mut(), null_mut(), null_mut(), numbers.as_mut_ptr());
        let mut states = vec![[EntityState::DEFAULT; 3]; numbers[0] as usize];
        oracle_viewed(
            states.as_mut_ptr(),
            known.as_mut_ptr(),
            active.as_mut_ptr(),
            numbers.as_mut_ptr(),
        );
        states
    };
    let states = states.into_iter().map(|states| {
        states.map(|state| {
            let [a, b, c] = state.origin.map(f32::to_bits);
            let [d, e, f] = state.angles.map(f32::to_bits);
            let (origin, angles) = ([0.0; 3], [0.0; 3]);
            let rest = EntityState {
                origin,
                angles,
                ..state
            };
            (rest, [a, b, c, d, e, f])
        })
    });
    Outcome {
        errors: Vec::new(),
        message: [0; 3],
        numbers,
        states: states.collect(),
        known,
        active,
    }
}

extern "C" fn c_read(_: *mut dp_ffi::message::Message, bits: u32, _: u64) {
    // SAFETY: the client is prepared.
    unsafe { c_EntityFrameQuake_ReadEntity(bits as c_int) };
}

extern "C" fn rust_read(_: *mut dp_ffi::message::Message, bits: u32, _: u64) {
    // SAFETY: as above.
    unsafe { EntityFrameQuake_ReadEntity(bits as c_int) };
}

/// All in one test, because the client is the same for all threads.
#[test]
fn entities_match() {
    let mut rng = Rng(33);
    let (mut aborted, mut expanded, mut moved, mut forgotten, mut kept) = (0, 0, 0, 0, 0);
    for case in 0..6_000 {
        let protocol = Protocol(match rng.below(6) {
            0 => rng.below(18) as c_int,
            _ => 9 + rng.below(7) as c_int,
        });
        let count = 1 + rng.below(ENTITIES);
        let states: Vec<_> = (0..count)
            .map(|i| [state(&mut rng, i), state(&mut rng, i)])
            .collect();
        let known: Vec<_> = (0..count)
            .map(|i| u8::from(i > 0 && rng.below(3) == 0))
            .collect();
        let active: Vec<_> = (0..count).map(|_| u8::from(rng.below(4) > 0)).collect();
        // Two messages with some updates each.
        let messages = [(); 2].map(|()| {
            let mut number = 0;
            let updates = (0..rng.below(12)).map(|_| {
                number += 1 + rng.below(20);
                let (first, mut bytes) = update(&mut rng, protocol, number % ENTITIES);
                if rng.below(40) == 0 {
                    bytes.truncate(rng.below(bytes.len()));
                }
                (first, bytes)
            });
            updates.collect::<Vec<_>>()
        });

        let mut outcomes = Vec::new();
        for (read, forget) in [
            (
                c_read as extern "C" fn(_, _, _),
                c_EntityFrameQuake_ISeeDeadEntities as unsafe extern "C" fn(),
            ),
            (rust_read, EntityFrameQuake_ISeeDeadEntities),
        ] {
            let mut list = Vec::new();
            // SAFETY: the states are as many as it says, one thread uses the client, and
            // the message has the bytes.
            unsafe {
                oracle_view(
                    count as c_int,
                    ENTITIES as c_int,
                    protocol.0,
                    2.0,
                    states.as_ptr(),
                    known.as_ptr(),
                    active.as_ptr(),
                );
                for (time, updates) in [2.0, 3.0].into_iter().zip(&messages) {
                    oracle_view_time(time);
                    for (first, bytes) in updates {
                        let mut bytes = bytes.clone();
                        let message = &raw mut cl_message;
                        let length = bytes.len() as c_int;
                        oracle_message(message, bytes.as_mut_ptr(), length, false);
                        (*message).size = length;
                        let left = oracle_catch(read, message, *first as u32, 0);
                        let mut numbers = [0; 5];
                        oracle_message_state(message, &mut numbers);
                        let error = left.then(|| CStr::from_ptr(oracle_error()).to_owned());
                        list.push((error, numbers));
                    }
                    for forgets in [false, true] {
                        if forgets {
                            forget();
                        }
                        outcomes.push(outcome());
                    }
                }
            }
            outcomes.last_mut().unwrap().errors =
                list.iter().filter_map(|call| call.0.clone()).collect();
            outcomes.last_mut().unwrap().message = [
                list.iter().map(|call| call.1[3]).sum(),
                list.iter().map(|call| call.1[4]).sum(),
                list.iter().filter(|call| call.0.is_some()).count() as c_int,
            ];
        }
        let (c, rust) = outcomes.split_at(4);
        for (step, (rust, c)) in rust.iter().zip(c).enumerate() {
            assert_eq!(rust.numbers, c.numbers, "case {case} step {step}: numbers");
            assert_eq!(rust.message, c.message, "case {case} step {step}: message");
            assert_eq!(rust.errors, c.errors, "case {case} step {step}: error");
            assert!(rust.known == c.known, "case {case} step {step}: known");
            assert!(rust.active == c.active, "case {case} step {step}: active");
            for (i, (rust, c)) in rust.states.iter().zip(&c.states).enumerate() {
                assert_eq!(rust, c, "case {case} step {step} {protocol:?}: entity {i}");
            }
            assert_eq!(c.numbers[6], 0);
        }
        aborted += c[3].message[2];
        expanded += c[3].numbers[5];
        moved += c[3].numbers[3];
        let known = |i: usize| c[i].known.iter().filter(|&&known| known != 0).count();
        kept += known(3);
        forgotten += known(0) - known(1);
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
    let counts = [
        aborted as usize,
        expanded as usize,
        moved as usize,
        forgotten,
        kept,
    ];
    assert!(counts.iter().all(|&count| count > 500), "{counts:?}");
}
