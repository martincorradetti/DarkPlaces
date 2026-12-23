//! `sv_ents5.c` against its Rust replacement: the same frames for a client, and the same
//! database afterwards, while frames arrive or get lost.

use std::ffi::c_int;
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::message::Message;
use dp_ffi::model::{Model, Scene};
use dp_ffi::server::{Client, Server, ServerStatic};
use dp_ffi::sv_ents5::*;
use dp_math::matrix::Matrix;
use dp_net::entity::EntityState;
use dp_net::frame5::Log;
use dp_oracle::com_ents4::{oracle_allocations, oracle_pool, oracle_set_verbosity};
use dp_oracle::com_msg::{oracle_catch, oracle_message, oracle_message_state};
use dp_oracle::protocol::*;
use dp_oracle::sv_ents_nq::{oracle_set_entity, oracle_use_program};
use dp_oracle::world::{oracle_free_program, oracle_program};
use dp_oracle::{Rng, console, sv_ents5::*};

#[test]
fn layout_matches() {
    let mut c = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_database5_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Database>(),
        offset_of!(Database, viewer),
        offset_of!(Database, logs),
        size_of::<Log>(),
        offset_of!(Log, entities),
        offset_of!(Log, stats),
        offset_of!(Database, capacity),
        offset_of!(Database, changes),
        offset_of!(Database, priorities),
        offset_of!(Database, sent),
        offset_of!(Database, states),
        offset_of!(Database, visible),
        offset_of!(Database, queues),
        offset_of!(Server, time),
        offset_of!(ServerStatic, max_clients),
        offset_of!(Model, frame_count),
        offset_of!(Model, scenes),
        offset_of!(Model, bone_count),
        size_of::<Scene>(),
        offset_of!(Scene, frame_count),
        offset_of!(Scene, frame_rate),
    ];
    assert_eq!(c[..count], rust);
}

type Write = unsafe extern "C" fn(
    *mut Message,
    c_int,
    *mut Database,
    c_int,
    *const *const EntityState,
    c_int,
    u32,
    bool,
) -> bool;

/// The arguments of a call.
#[derive(Clone, Copy)]
struct Call<'a> {
    write: Write,
    space: c_int,
    database: *mut Database,
    states: &'a [*const EntityState],
    viewer: c_int,
    sequence: u32,
    need_empty: bool,
    result: Option<bool>,
}

extern "C" fn write(message: *mut Message, _: u32, call: u64) {
    let call = call as *mut Call<'_>;
    // SAFETY: the test passes a complete `Call`.
    unsafe {
        let Call {
            states, database, ..
        } = *call;
        let result = ((*call).write)(
            message,
            (*call).space,
            database,
            states.len() as c_int,
            states.as_ptr(),
            (*call).viewer,
            (*call).sequence,
            (*call).need_empty,
        );
        (*call).result = Some(result);
    }
}

/// The bones of an entity, in two places with different contents.
type Bones = [[Matrix; 12]; 2];

/// Changes a few things that are sent, or matter for it.
fn change(rng: &mut Rng, state: &mut EntityState, bones: &Bones, time: f64, wild: bool) {
    let fraction = |rng: &mut Rng| rng.signed().abs() as f32;
    for _ in 0..rng.below(4) {
        match rng.below(24) {
            0..4 => {
                let scale = [100.0, 1_500.0, 4_096.0, 9_000.0][rng.below(4)];
                state.origin[rng.below(3)] = rng.signed() as f32 * scale;
                state.center = state.origin;
            }
            4 => state.origin[rng.below(3)] = [-4096.0625, 4095.9375, -4096.0][rng.below(3)],
            5 | 6 => state.angles[rng.below(3)] = rng.signed() as f32 * 359.0,
            7 => state.frame = rng.below(400) as u16,
            8 => state.model = rng.below(400) as u16,
            9 => state.effects = rng.bits() as i32 >> [0, 12, 20, 28][rng.below(4)],
            10 => state.flags = rng.bits() as u8 & !4,
            11 => state.light[rng.below(4)] = rng.bits() as u16,
            12 => state.skin = rng.bits() as u8,
            13 => state.alpha = rng.bits() as u8,
            14 => state.scale = rng.bits() as u8,
            15 => state.colormap = rng.bits() as u8,
            16 => match rng.below(4) {
                0 => state.light_style = rng.bits() as u8,
                1 => state.light_flags = rng.bits() as u8,
                2 => state.glow_size = rng.bits() as u8,
                _ => state.glow_color = rng.bits() as u8,
            },
            17 => state.color_mod[rng.below(3)] = rng.bits() as u8,
            18 => state.glow_mod[rng.below(3)] = rng.bits() as u8,
            19 => state.trail = rng.bits() as u16,
            20 => {
                let blend = &mut state.blend[rng.below(4)];
                match rng.below(3) {
                    0 => blend.frame = rng.below(6) as i32 - 1,
                    1 => blend.weight = fraction(rng),
                    _ => blend.start = time + rng.signed() * [1.0, 80.0, 900.0][rng.below(3)],
                }
                if wild {
                    state.angles[0] = [f32::NAN, 1e30, -0.0][rng.below(3)];
                    state.origin[1] = [f32::INFINITY, f32::NAN, -5e9][rng.below(3)];
                    state.center = state.origin;
                    let odd = [f64::NAN, 1e300, -1e300, f64::INFINITY][rng.below(4)];
                    (blend.weight, blend.start) = (odd as f32, odd);
                }
                state.flags |= 128;
            }
            21 => {
                // The third and fourth model have bones.
                state.flags |= 128;
                state.model = (rng.below(40) * 5 + 3 + rng.below(2)) as u16;
                // SAFETY: this only needs a number.
                let model = unsafe { SV_GetModelByIndex(state.model.into()) };
                let place = &raw const bones[rng.below(2)];
                state.skeleton = [model as usize, place as usize];
            }
            22 => state.skeleton[rng.below(2)] = 0,
            _ => match rng.below(3) {
                0 => state.exterior_model_for = rng.below(2) as u16,
                1 => state.view_model_for = rng.below(2) as u16,
                _ => state.tag = rng.bits() as u8,
            },
        }
        if state.model % 5 < 3 {
            state.skeleton = [0; 2]; // no bones
        }
    }
}

/// What a database knows, except for the arrays by entity.
fn numbers(d: *const Database) -> ([c_int; 3], Vec<[c_int; 2]>) {
    // SAFETY: a complete database.
    unsafe {
        let logs = &(*d).logs;
        let logs = logs.iter().map(|log| [log.number, log.count]).collect();
        ([(*d).latest_frame, (*d).viewer, (*d).capacity], logs)
    }
}

fn assert_same(c: *const Database, rust: *const Database, place: &str) {
    assert_eq!(numbers(rust), numbers(c), "{place}");
    // SAFETY: both are databases with this many entities. In C, not all are aligned.
    unsafe {
        for (i, (c, rust)) in (*c).logs.iter().zip(&(*rust).logs).enumerate() {
            assert_eq!(rust.stats, c.stats, "{place}: log {i}");
            for (c, rust) in c.entities.iter().zip(&rust.entities) {
                let same = (c.entity, c.parts) == (rust.entity, rust.parts);
                assert!(same, "{place}: log {i} has {rust:?} instead of {c:?}");
            }
        }
        let count = (*c).capacity as usize;
        for i in 0..count {
            let of = |d: *const Database| {
                (
                    (*d).changes.add(i).read_unaligned(),
                    (*d).priorities.add(i).read(),
                    (*d).sent.add(i).read_unaligned(),
                )
            };
            assert_eq!(of(rust), of(c), "{place}: entity {i}");
            let [a, b] = [c, rust].map(|d| (*d).states.add(i).read_unaligned());
            // Not everything is equal to itself.
            let same = a == b || format!("{a:?}") == format!("{b:?}");
            assert!(same, "{place}: state {i}");
        }
        for i in 0..count.div_ceil(8) {
            let [a, b] = [c, rust].map(|d| (*d).visible.add(i).read());
            assert_eq!(a, b, "{place}: visible {i}");
        }
        assert!((*c).queues == (*rust).queues, "{place}: queues");
    }
}

/// The server is the same for all threads.
static SERVER: Mutex<()> = Mutex::new(());

#[test]
fn frames_match() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(5);
    let [mut frames, mut nothing, mut partial, mut aborted] = [0; 4];
    let [mut overflows, mut endless, mut grown, mut with_stats] = [0; 4];
    let [mut bytes, mut printed, mut lost_frames, mut wild_cases] = [0; 4];
    for case in 0..1_200 {
        let entities = [2, 2 + rng.below(20), 2 + rng.below(300), 1_500][rng.below(41) / 10 % 4];
        let players = 1 + rng.below(entities.min(8) - 1);
        let viewer = 1 + rng.below(players);
        let wild = rng.below(12) == 0;
        wild_cases += usize::from(wild);
        let too_many_bones = rng.below(12) == 0;
        // SAFETY: everything is made and freed here, and only this thread uses the server.
        unsafe {
            let before = oracle_allocations();
            let program = oracle_program(entities as c_int);
            oracle_use_program(program);
            oracle_players(players as c_int);
            let clients: [*mut Client; 2] = [(); 2].map(|()| oracle_client(100, false));
            let c = c_EntityFrame5_AllocDatabase(oracle_pool());
            let rust = EntityFrame5_AllocDatabase(oracle_pool());
            // DP5 to DP8, or one that never uses this.
            let protocol = [1 + rng.below(4), rng.below(16)][rng.below(8) / 7] as c_int;
            oracle_set_protocol(protocol);
            let verbosity = [0, 2, 10][case % 3];
            let bones: Vec<Bones> = (0..entities)
                .map(|_| {
                    [(); 2].map(|()| {
                        [(); 12].map(|()| {
                            let origin = [(); 3].map(|()| rng.signed() * 100.0);
                            let turn = [(); 3].map(|()| rng.signed() * 180.0);
                            Matrix::entity(origin, turn, 1.0)
                        })
                    })
                })
                .collect();
            let mut world: Vec<_> = (0..entities)
                .map(|number| {
                    let send = c_int::from(rng.below(12) == 0);
                    let class = [0, 1, 9][rng.below(3)];
                    oracle_set_entity(number as c_int, send, class, &EntityState::DEFAULT);
                    EntityState {
                        number: number as u16,
                        active: 1,
                        ..EntityState::DEFAULT
                    }
                })
                .collect();
            let mut visible = vec![false; entities];
            let mut time = 100.0 * rng.signed().abs();
            // How much of the world changes, and how much the client gets.
            let speed = [2, 6, 40][rng.below(3)];
            let losses = [1, 4, 100][rng.below(3)];
            let steps = [10, 90][rng.below(2)].min(20_000 / entities);
            for step in 0..steps {
                let place = format!("case {case} step {step}");
                time += rng.signed().abs();
                oracle_animated_models(2, if too_many_bones { 11 } else { 4 }, time);
                for (i, state) in world.iter_mut().enumerate() {
                    if rng.below(speed) == 0 {
                        change(&mut rng, state, &bones[i], time, wild);
                    }
                    if rng.below(speed * 2) == 0 {
                        visible[i] = !visible[i];
                    }
                    if rng.below(60) == 0 {
                        // C reads behind the last entity if this is their number (bug 51 in
                        // `KNOWN_BUGS.md`).
                        let other = [0, rng.below(entities), rng.below(900)][rng.below(3)];
                        let is_number = other == entities || other % 256 == 0;
                        state.tag_entity = (other + usize::from(is_number && other != 0)) as u16;
                    }
                    if rng.below(60) == 0 {
                        state.flags ^= 4; // held by the player
                    }
                    oracle_set_skeleton(i as c_int, &state.skeleton);
                    // Not controlled by the server, which counts as gone.
                    state.active = [1, 1, 1, 2][rng.below(40) / 13];
                }
                let states: Vec<_> = world
                    .iter()
                    .zip(&visible)
                    .filter(|(state, visible)| **visible && state.number > 0)
                    .map(|(state, _)| std::ptr::from_ref(state))
                    .collect();
                let mut stats = [0; 256];
                for _ in 0..rng.below(3) * rng.below(20) {
                    stats[rng.below(256)] = rng.bits() as i32 >> [0, 24, 26][rng.below(3)];
                }
                for client in clients {
                    (*client).stats.update(&stats);
                }

                // As on the internet, or in a game on one computer.
                let space = [1_400, 1_400, 65_000, 25 + rng.below(300), 25][rng.below(5)] as c_int;
                let used = rng.below(space as usize - 24) as c_int;
                let need_empty = rng.below(4) == 0;
                let sequence = rng.bits() as u32;
                let mut outcomes = Vec::new();
                for (database, function, client) in [
                    (c, c_EntityFrame5_WriteFrame as Write, clients[0]),
                    (rust, EntityFrame5_WriteFrame, clients[1]),
                ] {
                    let mut data = vec![0xaa; 65_536];
                    let mut call = Call {
                        write: function,
                        space,
                        database,
                        states: &states,
                        viewer: viewer as c_int,
                        sequence,
                        need_empty,
                        result: None,
                    };
                    let mut message = std::mem::zeroed();
                    oracle_message(&mut message, data.as_mut_ptr(), space, false);
                    message.size = used;
                    oracle_set_verbosity(verbosity);
                    oracle_use_client(client);
                    let left = oracle_catch(write, &mut message, 0, (&raw mut call) as u64);
                    oracle_set_verbosity(0);
                    data.truncate(message.size as usize + 1);
                    let mut state = [0; 5];
                    oracle_message_state(&message, &mut state);
                    let console = String::from_utf8(console()).unwrap();
                    outcomes.push((left, call.result, state, console, data));
                }
                assert_eq!(outcomes[1], outcomes[0], "{place}");
                let (left, result, state, console, _) = &outcomes[0];
                frames += usize::from(*result == Some(true));
                nothing += usize::from(*result == Some(false));
                aborted += usize::from(*left);
                bytes += state[2] as usize;
                printed += console.len();
                overflows += console.matches("packetlog overflow").count();
                endless += console.matches("Runaway loop").count();
                if *left {
                    // The engine would end the game.
                    break;
                }
                assert_same(c, rust, &place);
                grown += usize::from((*c).capacity > entities as c_int);
                let entities = (*c).capacity as usize;
                let waiting = (0..entities).any(|i| *(*rust).changes.add(i) != 0);
                partial += usize::from(*result == Some(true) && waiting);
                with_stats += usize::from((*c).logs.iter().any(|log| log.stats != [0; 32]));

                let recent = match rng.below(40) {
                    0 => [c_int::MIN, -1, 0, c_int::MAX][rng.below(4)],
                    1 => (*c).latest_frame - rng.below(80) as c_int,
                    _ => (*c).latest_frame - (rng.below(6) / 2) as c_int,
                };
                if rng.below(losses) == 0 {
                    c_EntityFrame5_AckFrame(c, recent);
                    EntityFrame5_AckFrame(rust, recent);
                } else if rng.below(3 + losses) == 0 {
                    oracle_use_client(clients[0]);
                    c_EntityFrame5_LostFrame(c, recent);
                    oracle_use_client(clients[1]);
                    EntityFrame5_LostFrame(rust, recent);
                    lost_frames += 1;
                }
                assert_same(c, rust, &format!("{place}, then {recent}"));
                let [a, b] = clients.map(|client| format!("{:?}", (*client).stats));
                assert_eq!(a, b, "{place}: stats");
            }
            oracle_use_client(null_mut());
            c_EntityFrame5_FreeDatabase(c);
            EntityFrame5_FreeDatabase(rust);
            for client in clients {
                oracle_free_client(client);
            }
            oracle_free_program(program);
            assert_eq!(oracle_allocations(), before);
        }
    }
    let counts = [
        frames / 10,
        nothing,
        partial,
        aborted * 10,
        overflows * 8,
        endless,
        grown,
        with_stats,
        bytes / 1_000,
        printed / 1_000,
        lost_frames,
        wild_cases * 3,
    ];
    assert!(counts.iter().all(|&count| count > 200), "{counts:?}");
}

/// Code of the game can free the bones of an entity after its state was made. Then Rust
/// sends the animation as if there weren't any, while C reads them.
#[test]
fn freed_bones_are_not_read() {
    let _lock = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: everything is made and freed here, and only this thread uses the server.
    unsafe {
        let program = oracle_program(4);
        oracle_use_program(program);
        oracle_players(1);
        oracle_animated_models(0, 4, 1.0);
        oracle_set_protocol(2);
        let client = oracle_client(100, false);
        oracle_use_client(client);
        let messages = [true, false].map(|has_bones| {
            let d = EntityFrame5_AllocDatabase(oracle_pool());
            let mut state = EntityState {
                number: 2,
                active: 1,
                model: 4,
                flags: 128,
                ..EntityState::DEFAULT
            };
            oracle_set_skeleton(2, &[0; 2]);
            state.blend[0].frame = 7;
            if has_bones {
                // Nothing can be read there.
                state.skeleton = [SV_GetModelByIndex(4) as usize, 64];
            }
            let mut data = [0; 100];
            let mut message = std::mem::zeroed();
            oracle_message(&mut message, data.as_mut_ptr(), 100, false);
            let list = [&raw const state];
            let sent = EntityFrame5_WriteFrame(&mut message, 100, d, 1, list.as_ptr(), 1, 0, false);
            assert!(sent && message.size > 15);
            EntityFrame5_FreeDatabase(d);
            data
        });
        assert_eq!(messages[0], messages[1]);
        oracle_use_client(null_mut());
        oracle_free_client(client);
        oracle_free_program(program);
    }
}
