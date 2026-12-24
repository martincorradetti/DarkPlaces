//! `cl_ents4.c` against its Rust replacement: the same entities from the same messages.

use std::ffi::{CStr, c_int};
use std::ptr::null_mut;

use dp_ffi::cl_ents4::EntityFrame4_CL_ReadFrame;
use dp_ffi::com_ents4::{Database, EntityFrame4_FreeDatabase};
use dp_ffi::message::Message;
use dp_net::entity::{EntityState, MAX_ENTITIES};
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents5::oracle_view_skeletons;
use dp_oracle::com_ents4::{oracle_allocations, oracle_set_verbosity};
use dp_oracle::com_msg::{oracle_catch, oracle_error, oracle_message, oracle_message_state};
use dp_oracle::updates::{are_equal, update};
use dp_oracle::{Rng, cl_ents4::*, console};

/// How many entities there can be without making space for more.
const ENTITIES: usize = 256;
/// `PROTOCOL_DARKPLACES4`
const DP4: c_int = 5;

fn state(rng: &mut Rng, number: usize) -> EntityState {
    EntityState {
        number: number as u16,
        active: [0, 1, 1, 1, 1, 1, 1, 2][rng.below(8)],
        origin: [(); 3].map(|()| rng.signed() as f32 * 5_000.0),
        effects: rng.bits() as i32,
        model: rng.bits() as u16,
        flags: rng.bits() as u8,
        ..EntityState::DEFAULT
    }
}

/// What the server knows about the client.
struct Server {
    /// The last frame that has arrived, or -1.
    reference: i32,
    /// Those that may have arrived.
    sent: Vec<i32>,
    latest: i32,
}

/// A frame for a range of entities.
fn frame(rng: &mut Rng, server: &mut Server, count: usize, complete: bool) -> Vec<u8> {
    server.latest += 1;
    let mut bytes = server.reference.to_le_bytes().to_vec();
    bytes.extend(server.latest.to_le_bytes());
    let first = if rng.below(4) == 0 {
        rng.below(count)
    } else {
        1
    };
    bytes.extend((first as u16).to_le_bytes());
    let mut number = first.max(1) - 1;
    for _ in 0..rng.below(16) {
        number += match rng.below(20_000) {
            0 => rng.below(MAX_ENTITIES - 1 - number),
            1..200 => rng.below(300),
            200..600 => 1 + ENTITIES.saturating_sub(number + 1),
            _ => 1 + rng.below(12),
        };
        number = number.clamp(1, MAX_ENTITIES - 1);
        if rng.below(4) == 0 {
            bytes.extend((number as u16 | 0x8000).to_le_bytes());
        } else if complete {
            // With flags, the length doesn't depend on the entity.
            let start = bytes.len();
            while bytes.len() == start || !has_flags(&bytes[start + 2..]) {
                bytes.truncate(start);
                update(rng, number, DP4, &mut bytes);
            }
        } else {
            update(rng, number, DP4, &mut bytes);
        }
    }
    let end = (number + 1).max(count) + rng.below(4);
    bytes.extend([0, 0x80]);
    bytes.extend((end.min(MAX_ENTITIES - 1) as u16).to_le_bytes());
    server.sent.push(server.latest);
    bytes
}

fn has_flags(update: &[u8]) -> bool {
    update[0] & 0x80 != 0 && update[1] & 0x40 != 0
}

/// Everything that can be compared, except for states.
#[derive(Debug, PartialEq)]
struct Summary {
    error: Option<String>,
    printed: String,
    message: [c_int; 5],
    numbers: [c_int; 7],
    reference: [c_int; 2],
    /// The number and the size of each commit.
    commits: Vec<[c_int; 2]>,
    has_current: bool,
}

struct Outcome {
    summary: Summary,
    states: Vec<EntityState>,
    active: Vec<u8>,
}

fn read_frame(rust: bool, bytes: &[u8]) -> Outcome {
    extern "C" fn read(_: *mut Message, rust: u32, _: u64) {
        // SAFETY: the client is prepared.
        unsafe {
            if rust == 1 {
                EntityFrame4_CL_ReadFrame();
            } else {
                c_EntityFrame4_CL_ReadFrame();
            }
        }
    }
    let mut bytes = bytes.to_vec();
    let mut message_state = [0; 5];
    let mut numbers = [0; 7];
    let mut active = vec![0; MAX_ENTITIES];
    // SAFETY: one thread uses the client, the message has these bytes, and there is enough
    // space for everything. The lists of a database have as many states as it says.
    unsafe {
        let message = &raw mut cl_message;
        let length = bytes.len() as c_int;
        oracle_message(message, bytes.as_mut_ptr(), length, false);
        (*message).size = length;
        let left = oracle_catch(read, message, rust.into(), 0);
        let error = left.then(|| CStr::from_ptr(oracle_error()).to_str().unwrap().to_owned());
        oracle_message_state(message, &mut message_state);
        oracle_viewed(null_mut(), null_mut(), null_mut(), numbers.as_mut_ptr());
        let mut states = vec![[EntityState::DEFAULT; 3]; numbers[0] as usize];
        oracle_viewed(
            states.as_mut_ptr(),
            active.clone().as_mut_ptr(),
            active.as_mut_ptr(),
            numbers.as_mut_ptr(),
        );
        let d: &Database = &*oracle_history4();
        let mut states = states.concat();
        let reference = &d.reference;
        let lists = d.commits.iter().map(|commit| (commit.states, commit.count));
        for (list, count) in lists.chain([(reference.states, reference.capacity)]) {
            states.extend((0..count as usize).map(|i| *list.add(i)));
        }
        let commits = d.commits.iter().map(|commit| [commit.frame, commit.count]);
        Outcome {
            summary: Summary {
                error,
                printed: String::from_utf8(console()).unwrap(),
                message: message_state,
                numbers,
                reference: [reference.frame, reference.capacity],
                commits: commits.collect(),
                has_current: !d.current.is_null(),
            },
            states,
            active,
        }
    }
}

/// All in one test, because the client is the same for all threads.
#[test]
fn frames_match() {
    let mut rng = Rng(37);
    let [mut expanded, mut moved, mut bad, mut skipped, mut full] = [0; 5];
    let mut printed = 0;
    for case in 0..500 {
        // Three kinds: the last frame is damaged, frames are missing or there are too many,
        // or everything is as it should be.
        let kind = rng.below(6);
        let (is_damaged, has_losses) = (kind == 0, kind == 1);
        let count = 2 + rng.below([ENTITIES - 1, 3][usize::from(case % 4 == 0)]);
        let old: Vec<_> = (0..count)
            .map(|i| [EntityState::DEFAULT, state(&mut rng, i)])
            .collect();
        let active: Vec<_> = old.iter().map(|[_, state]| state.active).collect();
        let is_long = has_losses && rng.below(4) == 0;
        let length = if is_long { 80 } else { 1 + rng.below(12) };
        let mut server = Server {
            reference: -1,
            sent: Vec::new(),
            latest: rng.below(3) as i32,
        };
        let mut frames = Vec::new();
        for i in 0..length {
            let mut bytes = frame(&mut rng, &mut server, count, has_losses);
            if is_damaged && i + 1 == length {
                for _ in 0..rng.below(4) {
                    let place = 8 + rng.below(bytes.len() - 8);
                    bytes[place] = [rng.bits() as u8, 255][rng.below(2)];
                }
                if rng.below(2) == 0 {
                    bytes.truncate(rng.below(bytes.len()));
                }
            }
            frames.push(bytes);
            // The client forgets everything when the reference is -1.
            if server.reference == -1 {
                server.sent = vec![server.latest];
            }
            if is_long && i > 3 {
                continue; // no message from the client arrives any more
            }
            if has_losses && rng.below(6) == 0 {
                server.reference = server.latest - 3 + rng.below(8) as i32;
            } else if rng.below(3) > 0 {
                let place = rng.below(server.sent.len());
                server.reference = server.sent[place];
                server.sent.drain(..=place);
                if server.sent.is_empty() {
                    server.sent.push(server.reference);
                }
            }
            if rng.below(30) == 0 {
                server.reference = -1;
            }
        }

        let [c, rust] = [false, true].map(|rust| {
            // SAFETY: one thread uses the client, and the states are as many as it says.
            unsafe {
                let before = oracle_allocations();
                let marks = active.as_ptr();
                let (count, space) = (count as c_int, ENTITIES as c_int);
                oracle_view(count, space, DP4, 2.0, old.as_ptr(), marks, marks);
                oracle_view_skeletons(1.0, false);
                // Single updates are only printed when nothing gets lost.
                let verbosity = if has_losses {
                    case % 2
                } else {
                    [0, 2, 3, 4, 9, 10][case % 6]
                };
                oracle_set_verbosity(verbosity as c_int);
                let read = |(i, frame): (usize, &Vec<u8>)| {
                    oracle_view_time(2.0 + i as f64);
                    read_frame(rust, frame)
                };
                let list: Vec<_> = frames.iter().enumerate().map(read).collect();
                oracle_set_verbosity(0);
                EntityFrame4_FreeDatabase(oracle_take_history4());
                assert_eq!(oracle_allocations(), before);
                list
            }
        });
        for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
            let place = format!("case {case} frame {i}");
            assert_eq!(rust.summary, c.summary, "{place}");
            assert!(rust.active == c.active, "{place}: active");
            assert_eq!(rust.states.len(), c.states.len(), "{place}");
            for (j, (c, rust)) in c.states.iter().zip(&rust.states).enumerate() {
                assert!(are_equal(rust, c), "{place} state {j}: {rust:?}\n{c:?}");
            }
            let summary = &c.summary;
            assert_eq!(summary.error, None);
            let is_skipped = summary.printed.contains("reference frame invalid");
            assert!(has_losses || is_damaged || !is_skipped, "{place}");
            expanded += summary.numbers[5];
            moved += summary.numbers[3] / 100;
            bad += summary.message[4] * 2;
            skipped += i32::from(is_skipped);
            full += i32::from(summary.printed.contains("database full"));
            printed += summary.printed.len() / 10_000;
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
    let counts = [expanded, moved, bad, skipped, full * 10, printed as i32];
    assert!(counts.iter().all(|&count| count > 60), "{counts:?}");
}
