//! `cl_ents5.c` against its Rust replacement: the same entities from the same messages.

use std::ffi::{CStr, c_int};
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::cl_ents5::{EntityFrame5_CL_ReadFrame, Skeleton};
use dp_ffi::message::Message;
use dp_ffi::model::Model;
use dp_math::matrix::Matrix;
use dp_net::entity::{EntityState, MAX_ENTITIES};
use dp_net::update5::{Scene, describe};
use dp_oracle::cl_ents_nq::*;
use dp_oracle::com_ents4::{oracle_allocations, oracle_set_verbosity};
use dp_oracle::com_msg::{oracle_catch, oracle_error, oracle_message, oracle_message_state};
use dp_oracle::sv_ents5::oracle_animated_models;
use dp_oracle::{Rng, cl_ents5::*, console};

/// How many entities there can be without making space for more.
const ENTITIES: usize = 256;

fn state(rng: &mut Rng, number: usize) -> EntityState {
    let float = |rng: &mut Rng| match rng.below(3) {
        0 => [0.0, -0.0, 1.0, 90.0][rng.below(4)],
        1 => (rng.below(2_000) as f32 - 1_000.0) / 8.0,
        _ => rng.signed() as f32 * 5_000.0,
    };
    let mut state = EntityState::DEFAULT;
    state.number = number as u16;
    state.active = [0, 1, 1, 1, 1, 1, 1, 2][rng.below(8)];
    state.origin = [(); 3].map(|()| float(rng));
    state.angles = [(); 3].map(|()| float(rng));
    state.effects = (rng.bits() as i32) >> rng.below(32);
    let short = |rng: &mut Rng| (rng.bits() as u16) >> (rng.below(3) * 6);
    (state.model, state.frame, state.trail) = (short(rng), short(rng), short(rng));
    state.tag_entity = short(rng);
    state.light = [(); 4].map(|()| short(rng));
    let [a, b, c, d, e, f, g, h, ..] = rng.bits().to_le_bytes();
    (state.colormap, state.skin, state.alpha, state.scale) = (a, b, c, d);
    (state.glow_size, state.glow_color, state.flags) = (e, f, g);
    state.tag = h;
    let [a, b, c, d, e, f, g, h, ..] = rng.bits().to_le_bytes();
    (state.color_mod, state.glow_mod) = ([a, b, c], [d, e, f]);
    (state.light_style, state.light_flags) = (g, h);
    for blend in &mut state.blend {
        blend.frame = i32::from(short(rng) as i16);
        blend.weight = [0.0, 0.0, 0.3, 1.0][rng.below(4)];
        blend.start = rng.signed() * 100.0;
    }
    state
}

/// A frame with some updates.
fn frame(rng: &mut Rng, has_moves: bool, wild: bool) -> Vec<u8> {
    let mut bytes = (rng.bits() as i32).to_le_bytes().to_vec();
    if has_moves {
        bytes.extend((rng.bits() as u32).to_le_bytes());
    }
    let mut number = 0;
    for _ in 0..rng.below(12) {
        number = match rng.below(1_000) {
            0 => rng.below(MAX_ENTITIES),
            1..20 => 1 + rng.below(1_000),
            _ => (number + rng.below(20)) % ENTITIES,
        };
        if number == 0 {
            number = 1; // a removal would end the list
        }
        let state = state(rng, number);
        // The model with this number has as many bones. All without a model have 3, because
        // C writes behind the end if there are more than before (bug 56 in
        // `KNOWN_BUGS.md`).
        let bones = [3, 0, 0, 5, 9][usize::from(state.model % 5)];
        let bones: Vec<_> = (0..bones)
            .map(|_| {
                let origin = [(); 3].map(|()| rng.signed() * 100.0);
                let turn = [(); 3].map(|()| rng.signed() * 180.0);
                Matrix::entity(origin, turn, 1.0)
            })
            .collect();
        // Any combination of changes, or few of them, or everything.
        let changes = match rng.below(4) {
            0 => 0x747_477f,
            1 => rng.bits() as u32 & 0x747_477f,
            _ => (rng.bits() & rng.bits() & rng.bits()) as u32 & 0x747_477f,
        };
        let scene = Scene {
            players: 4,
            time: 100.0,
            duration: |_, _| 0.1,
            bones: (rng.below(3) == 0).then_some(&bones[..]),
        };
        let update = describe(&state, changes, &scene);
        // More than 8 bones don't fit, if there is something else.
        bytes.extend(update.bytes().unwrap_or(&[7, 0x80]));
    }
    bytes.extend([0, 0x80]);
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

/// What an entity knows, with the poses of the bones instead of their address.
#[derive(Debug)]
struct Known {
    state: EntityState,
    bones: Option<Vec<Matrix>>,
}

impl PartialEq for Known {
    fn eq(&self, other: &Self) -> bool {
        let bits = |state: &EntityState| [state.origin, state.angles].map(|x| x.map(f32::to_bits));
        // NaN isn't equal to itself.
        let same = self.state == other.state && bits(&self.state) == bits(&other.state)
            || format!("{:?}", self.state) == format!("{:?}", other.state);
        same && self.bones == other.bones
    }
}

/// Everything that can be compared.
#[derive(Debug)]
struct Outcome {
    error: Option<String>,
    printed: String,
    message: [c_int; 5],
    numbers: [c_int; 7],
    moves: u32,
    entities: Vec<[Known; 2]>,
    active: Vec<u8>,
}

fn known(state: EntityState) -> Known {
    let [model, bones] = state.skeleton;
    let bones = (model != 0 && bones != 0).then(|| {
        // SAFETY: the current skeleton of an entity exists.
        unsafe {
            let count = (*(model as *const Model)).bone_count;
            let bones = bones as *const Matrix;
            (0..count as usize).map(|i| *bones.add(i)).collect()
        }
    });
    let skeleton = [model, 0];
    let state = EntityState { skeleton, ..state };
    Known { state, bones }
}

fn read_frame(rust: bool, bytes: &[u8]) -> Outcome {
    extern "C" fn read(_: *mut Message, rust: u32, _: u64) {
        // SAFETY: the client is prepared.
        unsafe {
            if rust == 1 {
                EntityFrame5_CL_ReadFrame();
            } else {
                c_EntityFrame5_CL_ReadFrame();
            }
        }
    }
    let mut bytes = bytes.to_vec();
    let mut message_state = [0; 5];
    let mut numbers = [0; 7];
    let mut active = vec![0; MAX_ENTITIES];
    // SAFETY: one thread uses the client, the message has these bytes, and there is enough
    // space for everything.
    unsafe {
        let message = &raw mut cl_message;
        let length = bytes.len() as c_int;
        oracle_message(message, bytes.as_mut_ptr(), length, false);
        (*message).size = length;
        let left = oracle_catch(read, message, rust.into(), 0);
        oracle_message_state(message, &mut message_state);
        let error = CStr::from_ptr(oracle_error()).to_str().unwrap().to_owned();
        oracle_viewed(null_mut(), null_mut(), null_mut(), numbers.as_mut_ptr());
        let mut states = vec![[EntityState::DEFAULT; 3]; numbers[0] as usize];
        oracle_viewed(
            states.as_mut_ptr(),
            active.clone().as_mut_ptr(),
            active.as_mut_ptr(),
            numbers.as_mut_ptr(),
        );
        let entities = states.into_iter().map(|[_, previous, current]| {
            // The previous bones may be gone, and nothing uses them.
            let previous = EntityState {
                skeleton: [previous.skeleton[0], 0],
                ..previous
            };
            [known(previous), known(current)]
        });
        Outcome {
            error: left.then_some(error),
            printed: String::from_utf8(console()).unwrap(),
            message: message_state,
            numbers,
            moves: oracle_move_sequence(),
            entities: entities.collect(),
            active,
        }
    }
}

/// The client is the same for all threads.
static CLIENT: Mutex<()> = Mutex::new(());

#[test]
fn entities_match() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(35);
    let [mut aborted, mut expanded, mut moved, mut with_bones] = [0; 4];
    let [mut bad, mut printed, mut unknown] = [0; 3];
    for case in 0..2_500 {
        let wild = rng.below(5) == 0;
        let protocol = [1 + rng.below(4), rng.below(16)][rng.below(8) / 7] as c_int;
        // As in protocol.h.
        let has_moves = protocol <= 2 || protocol >= 12;
        let count = 1 + rng.below(ENTITIES);
        let states: Vec<_> = (0..count)
            .map(|i| [EntityState::DEFAULT, state(&mut rng, i)])
            .collect();
        let active: Vec<_> = states.iter().map(|[_, state]| state.active).collect();
        let frames: Vec<_> = (0..1 + rng.below(6))
            .map(|_| frame(&mut rng, has_moves, wild))
            .collect();
        let time = 50.0 + rng.signed() * 50.0;

        let mut outcomes = [false, true].map(|rust| {
            // SAFETY: one thread uses the client, and the states are as many as it says.
            unsafe {
                let before = oracle_allocations();
                oracle_animated_models(5, 9, 0.0);
                oracle_view(
                    count as c_int,
                    ENTITIES as c_int,
                    protocol,
                    2.0,
                    states.as_ptr(),
                    active.as_ptr(),
                    active.as_ptr(),
                );
                oracle_view_skeletons(time, wild);
                oracle_set_verbosity([0, 2, 10][case % 3]);
                let mut list = Vec::new();
                for (i, frame) in frames.iter().enumerate() {
                    oracle_view_time(2.0 + i as f64);
                    let outcome = read_frame(rust, frame);
                    let stops = outcome.error.is_some();
                    list.push(outcome);
                    if stops {
                        break; // the engine would leave the game
                    }
                }
                oracle_set_verbosity(0);
                let place = if rust { offset_of!(Skeleton, bones) } else { 8 };
                oracle_free_skeletons(place);
                assert_eq!(oracle_allocations(), before);
                list
            }
        });
        let [c, rust] = &mut outcomes;
        assert_eq!(c.len(), rust.len(), "case {case}");
        for (i, (c, rust)) in c.iter().zip(rust).enumerate() {
            let place = format!("case {case} frame {i}");
            let general = |outcome: &Outcome| {
                let Outcome { error, printed, .. } = outcome;
                (
                    error.clone(),
                    printed.clone(),
                    outcome.message,
                    outcome.numbers,
                )
            };
            assert_eq!(general(rust), general(c), "{place}");
            assert_eq!((rust.moves, &rust.active), (c.moves, &c.active), "{place}");
            for (j, (c, rust)) in c.entities.iter().zip(&rust.entities).enumerate() {
                assert_eq!(rust, c, "{place} entity {j}");
            }
            let error = c.error.as_deref().unwrap_or_default();
            aborted += usize::from(error.contains("bones"));
            unknown += usize::from(error.contains("unknown"));
            expanded += c.numbers[5] as usize;
            moved += c.numbers[3] as usize;
            with_bones += c
                .entities
                .iter()
                .filter(|[_, now]| now.bones.is_some())
                .count();
            bad += usize::from(c.message[4] != 0);
            printed += c.printed.len();
        }
    }
    // SAFETY: nothing uses it any more.
    unsafe { oracle_free_view() };
    let counts = [
        aborted * 10,
        unknown,
        expanded,
        moved / 100,
        with_bones,
        bad,
        printed / 1_000,
    ];
    assert!(counts.iter().all(|&count| count > 100), "{counts:?}");
}

/// A server can say that something has a model that the client doesn't have, and then more
/// bones than before. C writes them behind the end of its memory (bug 56 in
/// `KNOWN_BUGS.md`).
#[test]
fn bones_without_a_model_have_space() {
    let _lock = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let states = [[EntityState::DEFAULT; 2]; 8];
    let mut bytes = vec![0; 8]; // the numbers of the frame and of the last movement
    for count in [1, 255, 40_u8] {
        // Entity 5, whose third byte of flags says that there is another, for an animation.
        bytes.extend([5, 0, 0x81, 0x80, 0x80, 2, 4, 0, 0, count]);
        bytes.extend((0..usize::from(count) * 14).map(|i| i as u8));
    }
    bytes.extend([0, 0x80]);
    // SAFETY: one thread uses the client, and the states are as many as it says.
    unsafe {
        let before = oracle_allocations();
        let active = [0; 8].as_ptr();
        oracle_view(8, 256, 2, 2.0, states.as_ptr(), active, active);
        oracle_view_skeletons(1.0, false);
        let outcome = read_frame(true, &bytes);
        assert_eq!((outcome.error, outcome.message[4]), (None, 0));
        assert_eq!(outcome.message[3], bytes.len() as c_int);
        assert_eq!(oracle_allocations(), before + 2);
        assert_eq!(size_of::<Skeleton>(), 16);
        oracle_free_skeletons(offset_of!(Skeleton, bones));
        oracle_free_view();
        assert_eq!(oracle_allocations(), before);
    }
}
