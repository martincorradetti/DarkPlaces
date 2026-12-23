//! `cl_ents.c` against its Rust replacement: the same entities from the same messages.

use std::ffi::{CStr, c_int};
use std::ptr::null_mut;
use std::slice;
use std::sync::{Mutex, PoisonError};

use dp_ffi::cl_ents::*;
use dp_ffi::com_ents::{EntityFrame_AllocDatabase, EntityFrame_ClearDatabase};
use dp_ffi::com_ents::{EntityFrame_FetchFrame, EntityFrame_FreeDatabase};
use dp_ffi::database::Database;
use dp_ffi::message::Message;
use dp_net::entity::{EntityState, MAX_ENTITIES};
use dp_net::history::{FrameInfo, MAX_FRAMES, MAX_STATES};
use dp_net::update::part;
use dp_oracle::cl_ents_nq::*;
use dp_oracle::cl_ents5::oracle_view_skeletons;
use dp_oracle::com_ents4::{oracle_allocations, oracle_pool, oracle_set_verbosity};
use dp_oracle::com_msg::{oracle_catch, oracle_error, oracle_message, oracle_message_state};
use dp_oracle::{Rng, cl_ents::*, console};

/// How many entities there can be without making space for more.
const ENTITIES: usize = 256;
/// The counters and frames of a history, in front of the states.
const HEADER: usize = 24 + MAX_FRAMES * size_of::<FrameInfo>();
/// `PROTOCOL_DARKPLACES2`
const DP2: c_int = 7;
/// All `E_` flags with a meaning, without those that extend them.
const PARTS: u32 = 0x187f_7f7f;

fn state(rng: &mut Rng, number: usize) -> EntityState {
    let mut state = EntityState::DEFAULT;
    state.number = number as u16;
    state.active = [0, 1, 1, 1, 1, 1, 1, 2][rng.below(8)];
    state.origin = [(); 3].map(|()| rng.signed() as f32 * 5_000.0);
    state.angles = [(); 3].map(|()| rng.signed() as f32 * 180.0);
    state.effects = rng.bits() as i32;
    (state.model, state.frame) = (rng.bits() as u16, rng.bits() as u16);
    (state.skin, state.flags) = (rng.bits() as u8, rng.bits() as u8);
    state
}

/// How many bytes an entity with these parts has.
fn size(parts: u32, flags: u8, protocol: c_int) -> usize {
    let count = |mask: u32| (parts & mask).count_ones() as usize;
    let is_low = flags & 16 != 0;
    let origin = if is_low || protocol == DP2 { 2 } else { 4 };
    let angle = if (3..=4).contains(&protocol) && !is_low {
        2
    } else {
        1
    };
    let bytes = PARTS & !(7 | 7 << 3 | part::LIGHT | part::ATTACHMENT);
    count(7) * origin
        + count(7 << 3) * angle
        + count(bytes)
        + count(part::LIGHT) * 8
        + count(part::ATTACHMENT) * 3
}

/// An update with random contents.
fn update(rng: &mut Rng, number: usize, protocol: c_int, bytes: &mut Vec<u8>) {
    let mut parts = match rng.below(4) {
        0 => PARTS,
        1 => rng.bits() as u32 & PARTS,
        _ => (rng.bits() & rng.bits() & rng.bits()) as u32 & PARTS,
    };
    // Some always have a low precision, others never.
    let is_low = number % 3 == 0;
    let mut flags = rng.bits() as u8 & !16;
    if is_low {
        flags |= 16;
        parts |= part::FLAGS;
    }
    let mut extended = parts;
    for (limit, extend) in [(8, 1 << 7), (16, 1 << 15), (24, 1 << 23)] {
        if parts >> limit != 0 {
            extended |= extend;
        }
    }
    bytes.extend((number as u16).to_le_bytes());
    bytes.push(extended as u8);
    for (shift, extend) in [(8, 1 << 7), (16, 1 << 15), (24, 1 << 23)] {
        if extended & extend != 0 {
            bytes.push((extended >> shift) as u8);
        }
    }
    let fields = bytes.len();
    bytes.extend(rng.bytes(size(parts, flags, protocol)));
    if parts & part::FLAGS != 0 {
        // With DP2, they are in front of the attachment, light and so on.
        let place = if protocol == DP2 {
            size(
                parts
                    & !(part::FLAGS
                        | part::ATTACHMENT
                        | part::LIGHT
                        | part::LIGHT_STYLE
                        | part::LIGHT_FLAGS),
                flags,
                protocol,
            )
        } else {
            0
        };
        bytes[fields + place] = flags;
    }
    // Floats that aren't numbers are rare in a game.
    if protocol != DP2 && !is_low && rng.below(20) > 0 {
        let start = fields + usize::from(parts & part::FLAGS != 0);
        for i in 0..(parts & 7).count_ones() as usize {
            let x = rng.signed() as f32 * 5_000.0;
            bytes[start + i * 4..][..4].copy_from_slice(&x.to_le_bytes());
        }
    }
}

/// A frame with some updates.
fn frame(rng: &mut Rng, old: i32, number: i32, protocol: c_int, wild: bool) -> Vec<u8> {
    let mut bytes = old.to_le_bytes().to_vec();
    bytes.extend(number.to_le_bytes());
    for _ in 0..3 {
        bytes.extend((rng.signed() as f32 * 100.0).to_le_bytes());
    }
    let mut entity = 0;
    for _ in 0..rng.below(16) {
        entity = match rng.below(10_000) {
            0 => rng.below(MAX_ENTITIES),
            1..100 => rng.below(1_000),
            100..200 => ENTITIES,
            _ => entity + 1 + rng.below(12),
        };
        if rng.below(4) == 0 {
            // It is gone.
            bytes.extend((entity as u16 & 0x7fff | 0x8000).to_le_bytes());
        } else {
            update(rng, entity & 0x7fff, protocol, &mut bytes);
        }
    }
    bytes.extend([255, 255]);
    if wild {
        for _ in 0..rng.below(4) {
            let place = rng.below(bytes.len());
            bytes[place] = [rng.bits() as u8, 255][rng.below(2)];
        }
        if rng.below(2) == 0 {
            bytes.truncate(rng.below(bytes.len()));
        }
    }
    bytes
}

fn are_equal(a: &EntityState, b: &EntityState) -> bool {
    // NaN isn't equal to itself, and only these can be NaN.
    let split = |state: &EntityState| {
        let bits = [state.origin, state.angles].map(|x| x.map(f32::to_bits));
        let (origin, angles) = ([0.0; 3], [0.0; 3]);
        (
            bits,
            EntityState {
                origin,
                angles,
                ..*state
            },
        )
    };
    split(a) == split(b)
}

/// Everything that can be compared, except for states.
#[derive(Clone, Debug, PartialEq)]
struct Summary {
    error: Option<String>,
    printed: String,
    message: [c_int; 5],
    numbers: [c_int; 7],
    latest: c_int,
    /// The numbers of what was compared and what was read, and where the player is.
    frames: [(u64, i32, i32, [u32; 3]); 2],
}

struct Outcome {
    summary: Summary,
    history: Vec<u8>,
    states: Vec<EntityState>,
    active: Vec<u8>,
}

/// The history of the client. There must be one, which nothing changes.
unsafe fn header(d: *const Database) -> Vec<u8> {
    // SAFETY: the caller guarantees this.
    unsafe { slice::from_raw_parts(d.cast::<u8>(), HEADER).to_vec() }
}

/// Reads a message with one of the functions.
fn with_message(
    bytes: &[u8],
    function: extern "C" fn(*mut Message, u32, u64),
    rust: bool,
) -> Summary {
    let mut bytes = bytes.to_vec();
    let mut summary = Summary {
        error: None,
        printed: String::new(),
        message: [0; 5],
        numbers: [0; 7],
        latest: 0,
        frames: Default::default(),
    };
    // SAFETY: one thread uses the client, and the message has these bytes.
    unsafe {
        let message = &raw mut cl_message;
        let length = bytes.len() as c_int;
        oracle_message(message, bytes.as_mut_ptr(), length, false);
        (*message).size = length;
        if oracle_catch(function, message, rust.into(), 0) {
            summary.error = Some(CStr::from_ptr(oracle_error()).to_str().unwrap().to_owned());
        }
        oracle_message_state(message, &mut summary.message);
    }
    summary.printed = String::from_utf8(console()).unwrap();
    summary
}

fn read_frame(rust: bool, bytes: &[u8]) -> Outcome {
    extern "C" fn read(_: *mut Message, rust: u32, _: u64) {
        // SAFETY: the client is prepared.
        unsafe {
            if rust == 1 {
                EntityFrame_CL_ReadFrame();
            } else {
                c_EntityFrame_CL_ReadFrame();
            }
        }
    }
    let mut summary = with_message(bytes, read, rust);
    let mut active = vec![0; MAX_ENTITIES];
    // SAFETY: one thread uses the client, and there is enough space for everything.
    unsafe {
        let numbers = &mut summary.numbers;
        oracle_viewed(null_mut(), null_mut(), null_mut(), numbers.as_mut_ptr());
        let mut states = vec![[EntityState::DEFAULT; 3]; numbers[0] as usize];
        oracle_viewed(
            states.as_mut_ptr(),
            active.clone().as_mut_ptr(),
            active.as_mut_ptr(),
            numbers.as_mut_ptr(),
        );
        let d = oracle_history();
        summary.latest = if rust {
            EntityFrame_MostRecentlyRecievedFrameNum(d)
        } else {
            c_EntityFrame_MostRecentlyRecievedFrameNum(d)
        };
        let frames = [&(*d).delta_frame, &(*d).frame_data];
        summary.frames = frames.map(|frame| {
            let eye = frame.eye.map(f32::to_bits);
            (frame.time.to_bits(), frame.number, frame.count, eye)
        });
        let mut all = states.concat();
        for frame in frames {
            all.extend(frame.states());
        }
        Outcome {
            summary,
            history: header(d),
            states: all,
            active,
        }
    }
}

/// The client is the same for all threads.
static CLIENT: Mutex<()> = Mutex::new(());

#[test]
fn frames_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(36);
    let [mut expanded, mut moved, mut bad, mut unused] = [0; 4];
    let [mut cleared, mut found, mut unordered] = [0; 3];
    for case in 0..600 {
        let wild = rng.below(5) == 0;
        let protocol = [6 + rng.below(3), rng.below(16)][rng.below(6) / 5] as c_int;
        let count = 1 + rng.below(ENTITIES);
        let states: Vec<_> = (0..count)
            .map(|i| [EntityState::DEFAULT, state(&mut rng, i)])
            .collect();
        let active: Vec<_> = states.iter().map(|[_, state]| state.active).collect();
        // Sometimes the server doesn't notice that frames arrive, so there are many.
        let is_long = rng.below(60) == 0;
        let length = if is_long { 80 } else { 1 + rng.below(12) };
        let (mut number, mut old) = (rng.below(3) as i32, -1);
        let frames: Vec<_> = (0..length)
            .map(|_| {
                let bytes = frame(&mut rng, old, number, protocol, wild);
                if rng.below(3) > 0 && !(is_long && old > 0) {
                    old = number;
                }
                number += match rng.below(60) {
                    0 => 0,
                    1 => -2,
                    2 => 100,
                    _ => 1,
                };
                if rng.below(80) == 0 {
                    old = number - 5;
                }
                bytes
            })
            .collect();

        let mut outcomes = [false, true].map(|rust| {
            // SAFETY: one thread uses the client, and the states are as many as it says.
            unsafe {
                let before = oracle_allocations();
                let (count, space) = (count as c_int, ENTITIES as c_int);
                let marks = active.as_ptr();
                oracle_view(count, space, protocol, 2.0, states.as_ptr(), marks, marks);
                oracle_view_skeletons(1.0, false);
                oracle_set_verbosity([0, 2, 1][case % 3]);
                let read = |(i, frame): (usize, &Vec<u8>)| {
                    oracle_view_time(2.0 + i as f64);
                    read_frame(rust, frame)
                };
                let list: Vec<_> = frames.iter().enumerate().map(read).collect();
                oracle_set_verbosity(0);
                EntityFrame_FreeDatabase(oracle_take_history());
                assert_eq!(oracle_allocations(), before);
                list
            }
        });
        let [c, rust] = &mut outcomes;
        for (i, (c, rust)) in c.iter().zip(rust).enumerate() {
            let place = format!("case {case} frame {i}");
            assert_eq!(rust.summary, c.summary, "{place}");
            assert!(rust.history == c.history, "{place}: history");
            assert!(rust.active == c.active, "{place}: active");
            assert_eq!(rust.states.len(), c.states.len(), "{place}");
            for (j, (c, rust)) in c.states.iter().zip(&rust.states).enumerate() {
                assert!(are_equal(rust, c), "{place} state {j}: {rust:?}\n{c:?}");
            }
            let summary = &c.summary;
            assert_eq!(summary.error, None);
            expanded += summary.numbers[5];
            moved += summary.numbers[3] / 100;
            bad += summary.message[4];
            unused += i32::from(summary.printed.contains("REMOVE"));
            unordered += i32::from(summary.printed.contains("out of sequence"));
            // Nothing else changes the number of what was read.
            let [old, new] = summary.frames;
            cleared += i32::from(new.0 == 0);
            found += i32::from(old.2 > 0);
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
    let counts = [expanded, moved, bad, unused, cleared * 40, found, unordered];
    assert!(counts.iter().all(|&count| count > 60), "{counts:?}");
}

/// The fields of one entity, as `cl_ents4.c` reads them.
#[test]
fn fields_match() {
    extern "C" fn read(_: *mut Message, rust: u32, state: u64) {
        let state = state as *mut EntityState;
        // SAFETY: the client is prepared, and the caller has a state there.
        unsafe {
            if rust == 1 {
                EntityState_ReadFields(state, EntityState_ReadExtendBits() as u32);
            } else {
                c_EntityState_ReadFields(state, c_EntityState_ReadExtendBits() as u32);
            }
        }
    }
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(37);
    let mut lengths = [0; 2];
    for case in 0..40_000 {
        let protocol = rng.below(16) as c_int;
        let old = state(&mut rng, 5);
        let mut bytes = Vec::new();
        update(&mut rng, 5, protocol, &mut bytes);
        if rng.below(4) == 0 {
            bytes.truncate(2 + rng.below(bytes.len() - 1));
        }
        // SAFETY: one thread uses the client.
        unsafe {
            oracle_view(0, 1, protocol, 2.0, &[old; 2], &0, &0);
            oracle_set_verbosity(case % 3);
        }
        let [c, rust] = [false, true].map(|rust| {
            let mut state = old;
            let address = &raw mut state as u64;
            // The address of the state, hidden in the closure's place.
            let mut data = bytes[2..].to_vec();
            // SAFETY: as in `with_message`.
            let summary = unsafe {
                let message = &raw mut cl_message;
                let length = data.len() as c_int;
                oracle_message(message, data.as_mut_ptr(), length, false);
                (*message).size = length;
                assert!(!oracle_catch(read, message, rust.into(), address));
                let mut summary = [0; 5];
                oracle_message_state(message, &mut summary);
                summary
            };
            (state, summary, String::from_utf8(console()).unwrap())
        });
        assert_eq!((rust.1, &rust.2), (c.1, &c.2), "case {case}");
        assert!(are_equal(&rust.0, &c.0), "case {case}: {rust:?}\n{c:?}");
        lengths[usize::from(c.1[4] != 0)] += 1;
    }
    // SAFETY: nothing uses it any more.
    unsafe {
        oracle_set_verbosity(0);
        oracle_free_view();
    }
    assert!(lengths.iter().all(|&count| count > 5_000), "{lengths:?}");
}

/// Large frames, which wrap around in the history or don't fit.
#[test]
fn large_frames_match() {
    let mut rng = Rng(38);
    let states: Vec<_> = (0..MAX_STATES).map(|i| state(&mut rng, i)).collect();
    // SAFETY: the pool clears its memory.
    let both @ [c, rust] = [(); 2].map(|()| unsafe { EntityFrame_AllocDatabase(oracle_pool()) });
    let mut wrapped = 0;
    for case in 0..12 {
        let mut number = rng.below(5) as i32 - 3;
        for i in 0..30 {
            let limit = [10, 3_000, 40_000, MAX_STATES + 1][rng.below(4)];
            let count = rng.below(limit);
            let from = &states[rng.below(MAX_STATES - count + 1)..];
            let eye = [(); 3].map(|()| rng.signed() as f32);
            // SAFETY: there are this many states, and the histories are different.
            unsafe {
                let count = count as c_int;
                c_EntityFrame_AddFrame_Client(c, eye.as_ptr(), number, count, from.as_ptr());
                let printed = console();
                EntityFrame_AddFrame_Client(rust, &eye, number, count, from.as_ptr());
                assert_eq!(console(), printed);
                assert!(header(rust) == header(c), "case {case} frame {i}");
                let frames = both.map(|d| {
                    let frame = &raw mut (*d).frame_data;
                    EntityFrame_FetchFrame(d, number, frame);
                    &*frame
                });
                let [c, rust] = frames.map(|frame| (frame.number, frame.states()));
                assert!(rust == c, "case {case} frame {i}");
                let info: FrameInfo = both[0].cast::<u8>().add(24).cast::<FrameInfo>().read();
                wrapped += i32::from(info.end > MAX_STATES as i32);
                // Now and then, the player's messages arrive.
                if rng.below(3) == 0 {
                    for d in both {
                        (*d).history.acknowledge(number);
                    }
                }
            }
            number += [1, 1, 1, 1, 0, -2][rng.below(6)];
        }
        // SAFETY: they exist, and are cleared like at the start.
        unsafe {
            EntityFrame_ClearDatabase(c);
            EntityFrame_ClearDatabase(rust);
        }
    }
    assert!(wrapped > 20, "{wrapped}");
    // Two frames that need all of the space, and one more state.
    for count in [MAX_STATES - 9, MAX_STATES - 8] {
        // SAFETY: as above, and they are cleared before.
        unsafe {
            for d in both {
                EntityFrame_ClearDatabase(d);
            }
            let states = states.as_ptr();
            for (number, count) in [(1, 9), (2, count as c_int)] {
                c_EntityFrame_AddFrame_Client(c, [1.0; 3].as_ptr(), number, count, states);
                EntityFrame_AddFrame_Client(rust, &[1.0; 3], number, count, states);
            }
            assert!(header(rust) == header(c), "{count}");
        }
    }
    // SAFETY: nothing uses them any more.
    unsafe {
        EntityFrame_FreeDatabase(c);
        EntityFrame_FreeDatabase(rust);
    }
}

/// A frame can't have more entities than there is space for.
#[test]
fn too_many_entities_are_refused() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let states: Vec<_> = (0..MAX_STATES)
        .map(|i| EntityState {
            number: (i / 4) as u16,
            ..EntityState::DEFAULT
        })
        .collect();
    let refer = |entities: &[u8]| {
        let mut bytes = 5_i32.to_le_bytes().to_vec();
        bytes.extend(6_i32.to_le_bytes());
        bytes.extend([0; 12]);
        bytes.extend(entities);
        bytes.extend([255, 255]);
        bytes
    };
    // Nothing, an unknown entity in the middle or at the end, and one that is gone.
    let messages = [
        &[][..],
        &[9, 0, 0, 9, 0, 0, 9, 0, 0, 9, 0, 0, 9, 0, 0],
        &[0xff, 0x7f, 0],
        &[7, 128, 9, 0, 0, 9, 0, 0, 9, 0, 0, 9, 0, 0, 9, 0, 0],
    ];
    for (i, entities) in messages.into_iter().enumerate() {
        let [c, rust] = [false, true].map(|rust| {
            // SAFETY: one thread uses the client.
            unsafe {
                let old = [[EntityState::DEFAULT; 2]; 8];
                let marks = [0; 8].as_ptr();
                oracle_view(8, 32_768, 8, 2.0, old.as_ptr(), marks, marks);
                oracle_view_skeletons(1.0, false);
                read_frame(rust, &refer(&[])); // makes the history
                let d = oracle_history();
                EntityFrame_ClearDatabase(d);
                let count = states.len() as c_int;
                EntityFrame_AddFrame_Client(d, &[0.0; 3], 5, count, states.as_ptr());
                console();
                let outcome = read_frame(rust, &refer(entities));
                EntityFrame_FreeDatabase(oracle_take_history());
                outcome
            }
        });
        assert_eq!(rust.summary.error, c.summary.error, "{i}");
        assert!(rust.active == c.active, "{i}");
        assert_eq!(c.summary.error.is_some(), i == 1 || i == 2, "{i}");
        if i == 0 || i == 3 {
            assert_eq!(rust.summary, c.summary);
            assert!(rust.states == c.states && rust.history == c.history);
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
}
