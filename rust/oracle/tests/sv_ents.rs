//! `sv_ents.c` against its Rust replacement: the same updates and frames of the protocols DP1
//! to DP3, and the same choice of entities for a client with each protocol.

use std::ffi::c_int;
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::cl_ents::EntityFrame_AddFrame_Client;
use dp_ffi::com_ents::*;
use dp_ffi::com_ents4::{
    EntityFrame4_AckFrame, EntityFrame4_AllocDatabase, EntityFrame4_FreeDatabase,
};
use dp_ffi::message::Message;
use dp_ffi::server::{Client, ServerStatic};
use dp_ffi::sv_ents::*;
use dp_ffi::sv_ents5::{
    Database as Database5, EntityFrame5_AckFrame, EntityFrame5_AllocDatabase,
    EntityFrame5_FreeDatabase,
};
use dp_net::entity::{ACTIVE_NETWORK, ACTIVE_SHARED, EntityState, MAX_ENTITIES};
use dp_net::history::{Frame, MAX_STATES};
use dp_net::stats::COUNT;
use dp_oracle::cl_ents::c_EntityFrame_AddFrame_Client;
use dp_oracle::com_ents::{c_EntityFrame_AckFrame, c_EntityFrame_FetchFrame};
use dp_oracle::com_ents4::{
    c_EntityFrame4_AckFrame, c_EntityFrame4_AllocDatabase, c_EntityFrame4_FreeDatabase,
    oracle_allocations, oracle_pool, oracle_set_verbosity,
};
use dp_oracle::com_msg::{oracle_catch, oracle_message, oracle_message_state};
use dp_oracle::protocol::{
    oracle_client, oracle_free_client, oracle_set_protocol, oracle_use_client,
};
use dp_oracle::sv_ents_csqc::{oracle_clients, oracle_free_clients, oracle_share};
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::sv_ents5::{
    c_EntityFrame5_AckFrame, c_EntityFrame5_AllocDatabase, c_EntityFrame5_FreeDatabase,
    oracle_animated_models,
};
use dp_oracle::world::{oracle_free_program, oracle_program};
use dp_oracle::{Rng, console, sv_ents::*};

unsafe extern "C" {
    fn srand(seed: u32);
}

/// The server is the same for all threads.
static SERVER: Mutex<()> = Mutex::new(());

#[test]
fn layout_matches() {
    let mut c = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_sight_layout(c.as_mut_ptr()) };
    let databases = offset_of!(Client, databases);
    let latest = offset_of!(Database, history.latest);
    let states = size_of::<EntityState>() * MAX_STATES;
    let rust = [
        size_of::<Client>(),
        offset_of!(Client, move_sequence),
        offset_of!(Client, ping),
        offset_of!(Client, names),
        offset_of!(Client, camera),
        databases,
        databases + 8,
        databases + 16,
        offset_of!(Client, skipped_frames),
        offset_of!(Client, answered_move),
        offset_of!(ServerStatic, clients),
        latest,
        offset_of!(Database, history.acknowledged),
        latest + 20,
        offset_of!(Database, delta_frame) - states,
        offset_of!(Database, delta_frame),
        offset_of!(Database5, latest_frame),
        1,
        ACTIVE_NETWORK.into(),
        ACTIVE_SHARED.into(),
        MAX_ENTITIES,
    ];
    assert_eq!(c[..count], rust);
}

/// An angle that fits into a byte, as part of 256. What C does with others depends on the
/// compiler.
fn angle(rng: &mut Rng) -> f32 {
    [0.0, 90.0, rng.signed().abs() as f32 * 359.9][rng.below(3)]
}

/// Changes some of what is sent. `rare` is how seldom each part changes.
fn change(rng: &mut Rng, state: &mut EntityState, rare: usize) {
    let maybe = |rng: &mut Rng| rng.below(rare) == 0;
    for i in 0..3 {
        if maybe(rng) {
            // Some of these are too small to be sent.
            state.origin[i] += [1.0, -500.0, 1.0 / 256.0, 1.0 / 255.0][rng.below(4)];
        }
        if maybe(rng) {
            state.origin[i] = rng.signed() as f32 * [100.0, 30_000.0, 100_000.0][rng.below(3)];
        }
        if maybe(rng) {
            state.angles[i] = angle(rng);
        }
    }
    if rng.below(rare * 40) == 0 {
        state.origin[rng.below(3)] = [f32::NAN, f32::INFINITY, -0.0][rng.below(3)];
    }
    let numbers = [&mut state.model, &mut state.frame, &mut state.tag_entity];
    for number in numbers.into_iter().chain(&mut state.light) {
        if maybe(rng) {
            *number = (rng.bits() as u16) >> (rng.below(3) * 6);
        }
        if maybe(rng) {
            *number ^= 0x100;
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
        &mut state.light_flags,
        &mut state.tag,
    ] {
        if maybe(rng) {
            *byte = [0, 255, rng.bits() as u8][rng.below(3)];
        }
    }
}

/// What a call leaves behind.
#[derive(Debug, PartialEq)]
struct Outcome {
    stopped: bool,
    message: [c_int; 5],
    printed: String,
    data: Vec<u8>,
}

/// The message that a call gets.
#[derive(Clone, Copy)]
struct Space {
    size: usize,
    capacity: usize,
    used: usize,
    may_overflow: bool,
}

/// Runs something with a message, which may leave with `longjmp`. `after` runs in any case.
fn run<T>(
    space: Space,
    call: extern "C" fn(*mut Message, u32, u64),
    argument: &mut T,
    after: impl FnOnce(*const Message),
) -> Outcome {
    let mut data = vec![0xaa; space.size];
    let mut state = [0; 5];
    // SAFETY: the message has this much space, and the caller passes the right argument.
    let stopped = unsafe {
        let mut message = std::mem::zeroed();
        let capacity = space.capacity as c_int;
        oracle_message(
            &mut message,
            data.as_mut_ptr(),
            capacity,
            space.may_overflow,
        );
        message.size = space.used as c_int;
        let message = &raw mut message;
        let stopped = oracle_catch(call, message, 0, (&raw mut *argument) as u64);
        oracle_message_state(message, &mut state);
        after(message);
        stopped
    };
    Outcome {
        stopped,
        message: state,
        printed: String::from_utf8(console()).unwrap(),
        data,
    }
}

type WriteUpdate = unsafe extern "C" fn(*const EntityState, *mut Message, *const EntityState);

extern "C" fn write_update(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut (WriteUpdate, EntityState, EntityState);
    // SAFETY: the test passes this.
    unsafe {
        let (write, state, old) = &*call;
        write(state, message, old);
    }
}

#[test]
fn updates_match() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(8);
    let [
        mut sent,
        mut gone,
        mut nothing,
        mut again,
        mut stopped,
        mut printed,
    ] = [0; 6];
    // SAFETY: only this thread uses the server, and the program is freed at the end.
    let program = unsafe { oracle_program(600) };
    // SAFETY: as above.
    unsafe {
        oracle_use_program(program);
        for number in 0..600 {
            let class = [0, 1, 9][number as usize % 3];
            oracle_set_entity(number, 0, class, &EntityState::DEFAULT);
        }
    }
    for case in 0..200_000 {
        let rare = [1, 3, 10, 40][rng.below(4)];
        let mut old = EntityState::DEFAULT;
        change(&mut rng, &mut old, 2);
        old.active = [1, 1, 1, 0, 2][rng.below(5)];
        let mut state = if rng.below(5) == 0 {
            EntityState::DEFAULT
        } else {
            old
        };
        change(&mut rng, &mut state, rare);
        state.active = [1, 1, 1, 1, 1, 0, 2][rng.below(7)];
        state.number = rng.below(600) as u16;
        let protocol = [1 + rng.below(16), 5 + rng.below(4)][rng.below(2)] as c_int;
        let space = Space {
            size: 128,
            capacity: [128, 8 + rng.below(40)][rng.below(2)],
            used: rng.below(8),
            may_overflow: rng.below(4) > 0,
        };
        // SAFETY: no conditions.
        unsafe {
            oracle_set_protocol(protocol);
            oracle_set_verbosity([1, 2][rng.below(2)]);
        }
        let [c, rust] = [
            c_EntityState_WriteUpdate as WriteUpdate,
            EntityState_WriteUpdate,
        ]
        .map(|write| run(space, write_update, &mut (write, state, old), |_| ()));
        assert_eq!(
            rust, c,
            "case {case}, protocol {protocol}: {state:?} {old:?}"
        );
        let size = c.message[2] - space.used as c_int;
        nothing += c_int::from(size == 0);
        gone += c_int::from(state.active != 1 && size == 2);
        sent += c_int::from(size > 20);
        again += c.message[0];
        stopped += c_int::from(c.stopped);
        printed += c_int::from(c.printed.contains("sent entity"));
    }
    // SAFETY: made above.
    unsafe {
        oracle_set_verbosity(0);
        oracle_free_program(program);
    }
    let counts = [sent, gone, nothing, again, stopped, printed];
    assert!(counts.iter().all(|&count| count > 2_000), "{counts:?}");
}

/// The arguments of a call.
struct FrameCall {
    rust: bool,
    database: *mut Database,
    count: usize,
    states: *const *const EntityState,
    viewer: c_int,
}

extern "C" fn write_history_frame(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut FrameCall;
    // SAFETY: the test passes this.
    unsafe {
        let &FrameCall {
            rust,
            database,
            count,
            states,
            viewer,
        } = &*call;
        if rust {
            write_frame(message, database, count, states, viewer);
        } else {
            assert!(c_EntityFrame_WriteFrame(
                message,
                0,
                database,
                count as c_int,
                states,
                viewer
            ));
        }
    }
}

fn bytes(states: &[EntityState]) -> &[u8] {
    // SAFETY: the states consist of initialized bytes, which are copied from the same place.
    unsafe { std::slice::from_raw_parts(states.as_ptr().cast(), size_of_val(states)) }
}

/// Compares the frames with a number in two histories.
fn assert_same_frame(c: *mut Database, rust: *mut Database, number: c_int, what: &str) -> usize {
    // SAFETY: both are histories, and each has space for a second frame.
    unsafe {
        for d in [c, rust] {
            c_EntityFrame_FetchFrame(d, number, &raw mut (*d).frame_data);
        }
        let [c, rust] = [c, rust].map(|d| &(*d).frame_data);
        let info = |frame: &Frame| (frame.number, frame.count, frame.eye.map(f32::to_bits));
        assert_eq!(info(rust), info(c), "{what}");
        assert!(bytes(rust.states()) == bytes(c.states()), "{what}: states");
        c.states().len()
    }
}

#[test]
fn frames_match() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(3);
    let [mut frames, mut known, mut removed, mut refused, mut cleared] = [0; 5];
    let [mut again, mut stopped, mut around, mut kept, mut seen] = [0; 5];
    let mut list = vec![0_u64; MAX_ENTITIES];
    for case in 0..520 {
        let entities = [4, 30, 300, 2_900][rng.below(40).min(3 * 13) / 13];
        // SAFETY: the program and the histories are made and freed here, and only this thread
        // uses the server.
        unsafe {
            let program = oracle_program(entities as c_int);
            oracle_use_program(program);
            let mut world: Vec<_> = (0..entities)
                .map(|number| {
                    let send = c_int::from(rng.below(12) == 0);
                    let class = [0, 1, 9][rng.below(3)];
                    oracle_set_entity(number as c_int, send, class, &EntityState::DEFAULT);
                    EntityState {
                        number: number as u16,
                        active: ACTIVE_NETWORK,
                        ..EntityState::DEFAULT
                    }
                })
                .collect();
            let c = EntityFrame_AllocDatabase(oracle_pool());
            let rust = EntityFrame_AllocDatabase(oracle_pool());
            // Some clients never answer.
            let answers = [2, 30, 1_000][rng.below(3)];
            let steps = if case % 13 == 0 { 140 } else { 45 };
            let small = rng.below(6) == 0;
            for step in 0..steps {
                let what = format!("case {case} step {step}");
                for state in &mut world {
                    if rng.below(4) == 0 {
                        change(&mut rng, state, 12);
                    }
                }
                let some = 1 + rng.below(8);
                let visible: Vec<_> = world[1..]
                    .iter()
                    .filter(|_| some > 6 || rng.below(some) == 0)
                    .collect();
                if answers < 1_000 && rng.below(4) == 0 {
                    // A frame as it should be remembered, which the client gets.
                    let number = (*c).history.latest + 1;
                    let states: Vec<_> = visible.iter().map(|&state| *state).collect();
                    let count = states.len() as c_int;
                    let eye = [1.0, 2.0, 3.0];
                    let add = c_EntityFrame_AddFrame_Client;
                    add(c, eye.as_ptr(), number, count, states.as_ptr());
                    EntityFrame_AddFrame_Client(rust, &eye, number, count, states.as_ptr());
                    let repeated = rng.below(8) == 0;
                    for d in [c, rust] {
                        (*d).history.latest = number - c_int::from(repeated);
                    }
                    let message = console();
                    assert!(message.len().is_multiple_of(2), "{what}");
                    c_EntityFrame_AckFrame(c, number);
                    EntityFrame_AckFrame(rust, number);
                    kept += 1;
                }
                list[..visible.len()].fill(0);
                for (place, &state) in list.iter_mut().zip(&visible) {
                    *place = std::ptr::from_ref(state) as u64;
                }
                let viewer = rng.below(entities + 1) as c_int;
                let space = Space {
                    size: 200_000,
                    capacity: if small {
                        40 + rng.below(3_000)
                    } else {
                        200_000
                    },
                    used: rng.below(20),
                    may_overflow: rng.below(8) > 0,
                };
                oracle_set_protocol([8, 7, 6, 5][rng.below(16) / 5]);
                oracle_set_verbosity([0, 2][rng.below(5) / 4]);
                let before = (*c).history.latest;
                let [c_out, rust_out] = [(false, c), (true, rust)].map(|(rust, database)| {
                    let mut call = FrameCall {
                        rust,
                        database,
                        count: visible.len(),
                        states: list.as_ptr().cast(),
                        viewer,
                    };
                    run(space, write_history_frame, &mut call, |_| ())
                });
                assert_eq!(rust_out.stopped, c_out.stopped, "{what}");
                assert_eq!(rust_out.printed, c_out.printed, "{what}");
                assert_eq!(rust_out.message, c_out.message, "{what}");
                let different = (0..space.size).find(|&i| rust_out.data[i] != c_out.data[i]);
                assert_eq!(different, None, "{what}: byte");
                let numbers = |d: *mut Database| {
                    let history = &(*d).history;
                    (
                        history.latest,
                        history.acknowledged,
                        (*d).delta_frame.number,
                    )
                };
                assert_eq!(numbers(rust), numbers(c), "{what}");
                let latest = (*c).history.latest_number();
                let states = assert_same_frame(c, rust, latest, &what);

                frames += 1;
                seen += usize::from((*c).frame_data.eye != [0.0; 3]);
                known += usize::from((*c).delta_frame.number > 0);
                removed += usize::from((*c).delta_frame.count > visible.len() as c_int);
                refused += usize::from(c_out.printed.contains("EntityFrame_AddFrame"));
                cleared += usize::from((*c).history.latest <= before);
                again += c_out.message[0] as usize;
                stopped += usize::from(c_out.stopped);
                around += usize::from(states > 0 && step * states > MAX_STATES);
                if c_out.stopped {
                    break; // the engine would end the game
                }
                if rng.below(answers) == 0 {
                    let number = (*c).history.latest - rng.below(3) as c_int;
                    c_EntityFrame_AckFrame(c, number);
                    EntityFrame_AckFrame(rust, number);
                }
            }
            oracle_set_verbosity(0);
            EntityFrame_FreeDatabase(c);
            EntityFrame_FreeDatabase(rust);
            oracle_free_program(program);
        }
    }
    let counts = [
        frames / 100,
        known / 10,
        removed,
        refused,
        cleared,
        again,
        stopped,
        around,
        kept,
        seen,
    ];
    assert!(counts.iter().all(|&count| count > 10), "{counts:?}");
}

/// What a client remembers about entities.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Nothing,
    History,
    Reference,
    Changes,
}

/// One of two servers that do the same. The current client is another one, to see whether each
/// is used where it should be.
struct Side {
    rust: bool,
    clients: *mut Client,
    client: *mut Client,
    current: *mut Client,
}

impl Side {
    fn new(rust: bool, kind: Kind) -> Self {
        // SAFETY: there are two clients, and all of this is freed in `drop`.
        unsafe {
            let clients: *mut Client = oracle_clients().cast();
            let client = clients.add(1);
            let pool = oracle_pool();
            let database = &mut (*client).databases;
            match (kind, rust) {
                (Kind::Nothing, _) => {}
                (Kind::History, _) => database[0] = EntityFrame_AllocDatabase(pool).cast(),
                (Kind::Reference, false) => {
                    database[1] = c_EntityFrame4_AllocDatabase(pool).cast();
                }
                (Kind::Reference, true) => database[1] = EntityFrame4_AllocDatabase(pool).cast(),
                (Kind::Changes, false) => {
                    database[2] = c_EntityFrame5_AllocDatabase(pool).cast();
                }
                (Kind::Changes, true) => database[2] = EntityFrame5_AllocDatabase(pool).cast(),
            }
            (*client).ping = 77.0;
            Self {
                rust,
                clients,
                client,
                current: oracle_client(1_000, true),
            }
        }
    }

    /// The client has got a frame.
    fn acknowledge(&mut self, frame: c_int) {
        // SAFETY: the databases are valid.
        unsafe {
            let [history, reference, changes] = (*self.client).databases;
            if !history.is_null() {
                c_EntityFrame_AckFrame(history.cast(), frame);
            }
            if !reference.is_null() {
                let acknowledge = if self.rust {
                    EntityFrame4_AckFrame
                } else {
                    c_EntityFrame4_AckFrame
                };
                acknowledge(reference.cast(), frame, 1);
            }
            if !changes.is_null() {
                let acknowledge = if self.rust {
                    EntityFrame5_AckFrame
                } else {
                    c_EntityFrame5_AckFrame
                };
                acknowledge(changes.cast(), frame);
            }
        }
    }

    /// What the server remembers about the client.
    fn numbers(&self) -> ([c_int; 4], Vec<u8>, [c_int; 5]) {
        // SAFETY: the clients are valid, and the message has its own space.
        unsafe {
            let client = &*self.client;
            // The game's own entities were sent with the frame that is latest.
            let newest = client.shared.frames.iter().map(|frame| frame.number).max();
            let numbers = [
                client.skipped_frames,
                client.answered_move as c_int,
                client.move_sequence as c_int,
                newest.unwrap_or(0),
            ];
            let message = &raw const (*(*self.current).connection).message;
            let mut state = [0; 5];
            oracle_message_state(message, &mut state);
            let data = std::slice::from_raw_parts((*message).data, state[2] as usize);
            (numbers, data.to_vec(), state)
        }
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        // SAFETY: nothing uses these any more.
        unsafe {
            let [history, reference, changes] = (*self.client).databases;
            if !history.is_null() {
                EntityFrame_FreeDatabase(history.cast());
            }
            if !reference.is_null() {
                if self.rust {
                    EntityFrame4_FreeDatabase(reference.cast());
                } else {
                    c_EntityFrame4_FreeDatabase(reference.cast());
                }
            }
            if !changes.is_null() {
                if self.rust {
                    EntityFrame5_FreeDatabase(changes.cast());
                } else {
                    c_EntityFrame5_FreeDatabase(changes.cast());
                }
            }
            oracle_free_client(self.current);
            oracle_free_clients(self.clients.cast());
        }
    }
}

/// The arguments of a call.
struct ClientCall<'a> {
    rust: bool,
    client: *mut Client,
    entity: *mut dp_ffi::program::Entity,
    space: c_int,
    prepare: &'a dyn Fn(*mut Message),
}

extern "C" fn write_client(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut ClientCall<'_>;
    // SAFETY: the test passes this.
    unsafe {
        ((*call).prepare)(message);
        let write = if (*call).rust {
            SV_WriteEntitiesToClient
        } else {
            c_SV_WriteEntitiesToClient
        };
        write((*call).client, (*call).entity, message, (*call).space);
    }
}

/// Entities that change, for a client that moves and answers, or not.
#[test]
fn clients_get_the_same() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(77);
    let mut sent = [0; 4];
    let [mut skipped, mut full, mut stopped, mut shared, mut inactive] = [0; 5];
    let [mut predicted, mut stats, mut exterior, mut merged, mut late] = [0; 5];
    for case in 0..3_000 {
        let kinds = [Kind::Nothing, Kind::History, Kind::Reference, Kind::Changes];
        let kind = kinds[rng.below(4)];
        let protocol = match kind {
            Kind::Nothing => 9 + rng.below(7),
            Kind::History => 6 + rng.below(3),
            Kind::Reference => 5,
            Kind::Changes => 1 + rng.below(4),
        };
        let entities = 4 + [3, 40, 250][rng.below(3)];
        // SAFETY: only this thread uses the server, and all of it is freed here.
        unsafe {
            let before = oracle_allocations();
            let program = oracle_program(entities as c_int);
            oracle_use_program(program);
            oracle_set_protocol(protocol as c_int);
            oracle_animated_models(0, 0, 5.0);
            let mut sides = [Side::new(false, kind), Side::new(true, kind)];
            let send: Vec<_> = (0..entities)
                .map(|_| c_int::from(rng.below(5) == 0))
                .collect();
            let mut world: Vec<_> = (0..entities)
                .map(|number| EntityState {
                    number: number as u16,
                    active: if send[number] != 0 {
                        ACTIVE_SHARED
                    } else {
                        ACTIVE_NETWORK
                    },
                    ..EntityState::DEFAULT
                })
                .collect();
            let surprises = [0, 0, 60][rng.below(3)];
            let (is_moving, is_answering) = (rng.below(3) > 0, rng.below(3) > 0);
            // Nothing happens that the client has to know.
            let is_quiet = rng.below(3) == 0;
            for step in 0..[8, 40][rng.below(5) / 4] {
                let what = format!("case {case} step {step}, protocol {protocol}");
                let viewer = 1 + rng.below(entities - 1);
                for state in &mut world {
                    if !is_quiet && rng.below(4) == 0 {
                        change(&mut rng, state, 12);
                        state.tag_entity %= entities as u16;
                        state.exterior_model_for = [0, viewer as u16, 2][rng.below(3)];
                    }
                }
                let some = if is_quiet { 8 } else { 1 + rng.below(8) };
                let existing: Vec<_> = world[1..]
                    .iter()
                    .filter(|_| some > 4 || rng.below(some) == 0)
                    .copied()
                    .collect();
                let camera = if rng.below(9) == 0 {
                    [-1, entities as c_int, 1 << 20][rng.below(3)]
                } else {
                    rng.below(entities) as c_int
                };
                let place = |rng: &mut Rng| [(); 3].map(|()| rng.signed() as f32 * 900.0);
                let places: Vec<_> = (0..entities)
                    .map(|_| [place(&mut rng), place(&mut rng), place(&mut rng)])
                    .collect();
                let ping = [0.15, -1.0, 5.0, f32::NAN, 0.2][rng.below(5)];
                let settings = [rng.below(3) == 0, rng.below(3) > 0].map(c_int::from);
                let limit = [0.2, 0.0, -0.5, 2.0][rng.below(4)];
                let seed = rng.bits() as u32;
                let (mark, hidden) = (
                    rng.below(3) as c_int,
                    if is_quiet { 0 } else { rng.below(14) as c_int },
                );
                let has_world = rng.below(4) > 0;
                let wanted_stats: [c_int; COUNT] = std::array::from_fn(|i| {
                    ((step * usize::from(!is_quiet) + i) / 9 * 300) as c_int
                });
                let space = Space {
                    size: 9_000,
                    capacity: if rng.below(8) == 0 { 300 } else { 9_000 },
                    used: rng.below(40),
                    may_overflow: kind != Kind::Changes && rng.below(4) == 0,
                };
                let maxsize = [9_000, 1_000, rng.below(150)][rng.below(3)] as c_int;
                let verbosity = [0, 2][rng.below(4) / 3];
                let sequence = u32::from(is_moving && rng.below(3) == 0);
                let late_frames = (rng.below(20) == 0).then(|| 15 + rng.below(2) as c_int);

                let [c, rust] = sides.each_mut().map(|side| {
                    let (client, current) = (side.client, side.current);
                    (*client).move_sequence += sequence;
                    (*client).camera = camera;
                    (*client).names[0] =
                        std::array::from_fn(|i| *[65, 66, 67].get(i).unwrap_or(&0));
                    if let Some(frames) = late_frames {
                        (*client).skipped_frames = frames;
                    }
                    (*current).ping = ping;
                    (*current).stats.update(&wanted_stats);
                    let clients = side.clients;
                    let prepare = |message: *mut Message| {
                        oracle_share(
                            clients.cast(),
                            message,
                            seed,
                            entities as c_int,
                            4,
                            0,
                            15,
                            surprises,
                            false,
                        );
                        oracle_sight(
                            seed,
                            existing.as_ptr(),
                            existing.len() as c_int,
                            mark,
                            hidden,
                            surprises,
                            has_world,
                            false,
                        );
                    };
                    for (number, places) in places.iter().enumerate() {
                        let class = [0, 1, 9][number % 3];
                        let state = &EntityState::DEFAULT;
                        oracle_set_entity(number as c_int, send[number], class, state);
                        let [a, b, c] = places;
                        oracle_place_entity(number as c_int, a, b, c);
                    }
                    oracle_set_sight(settings[0], settings[1], limit);
                    oracle_use_client(current);
                    oracle_set_verbosity(verbosity);
                    srand(seed);
                    let mut call = ClientCall {
                        rust: side.rust,
                        client,
                        entity: (*program).entities.add(viewer),
                        space: maxsize,
                        prepare: &prepare,
                    };
                    let mut after = vec![EntityState::DEFAULT; entities];
                    let outcome = run(space, write_client, &mut call, |message| {
                        oracle_seen(message, after.as_mut_ptr());
                    });
                    (outcome, after, side.numbers())
                });
                assert_eq!(rust.0.stopped, c.0.stopped, "{what}");
                assert_eq!(rust.0.printed, c.0.printed, "{what}");
                // `sv_ents5.rs` writes more at once than C, so less is there after an error,
                // but nobody gets that message.
                if !(c.0.stopped && kind == Kind::Changes) {
                    assert_eq!(rust.0.message, c.0.message, "{what}");
                    assert!(rust.0.data == c.0.data, "{what}: data");
                }
                assert!(bytes(&rust.1) == bytes(&c.1), "{what}: states");
                assert_eq!(rust.2, c.2, "{what}: client");
                let [c_history, rust_history] =
                    sides.each_ref().map(|side| (*side.client).databases[0]);
                let mut latest = step as c_int + 1;
                if kind == Kind::History {
                    let (c, rust): (*mut Database, *mut Database) =
                        (c_history.cast(), rust_history.cast());
                    latest = (*c).history.latest;
                    assert_eq!((*rust).history.latest, latest, "{what}");
                    assert_same_frame(c, rust, latest, &what);
                }

                let printed = &c.0.printed;
                sent[kind as usize] += usize::from(c.0.message[2] > space.used as c_int);
                full += usize::from(c.0.message[2] == space.used as c_int);
                skipped += usize::from(c.2.0[0] > 0);
                late += usize::from(c.2.0[0] == 0 && late_frames.is_some());
                stopped += usize::from(c.0.stopped);
                shared += usize::from(printed.contains("execute"));
                inactive += usize::from(printed.contains("breakpoint me"));
                predicted += usize::from(printed.contains("traces 1,"));
                stats += usize::from(printed.contains("client \"ABC\" entities"));
                exterior += usize::from(c.1.iter().any(|state| state.flags & 8 != 0));
                merged += usize::from(printed.contains("1 1 1\n"));
                if c.0.stopped {
                    break; // the engine would end the game
                }
                oracle_set_verbosity(0);
                if is_answering {
                    let frame = latest - rng.below(3) as c_int;
                    for side in &mut sides {
                        side.acknowledge(frame);
                    }
                }
            }
            oracle_set_verbosity(0);
            oracle_use_client(null_mut());
            oracle_animated_models(0, 0, 0.0);
            drop(sides);
            oracle_free_program(program);
            console();
            assert_eq!(oracle_allocations(), before);
        }
    }
    let counts = [
        skipped, late, full, stopped, shared, inactive, predicted, stats, exterior, merged,
    ];
    assert!(sent.iter().all(|&count| count > 1_000), "{sent:?}");
    assert!(counts.iter().all(|&count| count > 60), "{counts:?}");
}
