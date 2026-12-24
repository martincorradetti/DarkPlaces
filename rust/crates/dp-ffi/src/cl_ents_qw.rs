//! Replaces `cl_ents_qw.c`; declared in `protocol.h`.

use core::ffi::{CStr, c_char, c_int, c_uint};

use dp_net::entity::EntityState;
use dp_net::message::Protocol;
use dp_net::quakeworld::{self, Base, Listener, SNAPSHOTS, Snapshot, part};

use crate::client::{CL_ExpandEntities, CL_MoveLerpEntityStates, Entities, read};
use crate::engine::{self, Con_DPrintf, Con_Print, Con_Printf, Setting};
use crate::message::Message;
use crate::raw;

/// `entityframeqw_database_t`: the latest snapshots.
#[repr(C)]
#[derive(Debug)]
pub struct Database {
    /// Each is at its number modulo [`SNAPSHOTS`].
    pub snapshots: [Snapshot; SNAPSHOTS],
}

/// A value now and before.
type Pair<T> = [T; 2];

/// `quakeworldview_t` in `rust/bridge_common.c`: what the client keeps for QuakeWorld, and
/// what it knows about its own player.
#[repr(C)]
#[derive(Debug)]
struct Client {
    /// How many players there can be. Their entities come first.
    players: c_int,
    /// The entity of our own player.
    own: c_int,
    /// The usual model of a player.
    player_model: c_int,
    /// The number of the last message from the server.
    received: c_uint,
    /// The number of the last message to the server.
    sent: c_uint,
    /// The snapshot that the client tells the server about, or 0.
    complete: *mut c_uint,
    /// For the last messages to the server: which snapshot they asked for, or -1.
    asked: *const [c_uint; SNAPSHOTS],
    /// All snapshots, or null.
    database: *mut *mut Database,
    /// Where our own player looks.
    view: *const [f32; 3],
    /// Offsets of the view, which the server doesn't send.
    punch_angle: *mut Pair<[f32; 3]>,
    punch_origin: *mut Pair<[f32; 3]>,
    velocity: *mut Pair<[f32; 3]>,
    zoom: *mut Pair<f32>,
    ideal_pitch: *mut f32,
    /// `STAT_WEAPONFRAME`
    weapon_frame: *mut c_int,
    /// `STAT_VIEWHEIGHT`
    view_height: *mut c_int,
}

unsafe extern "C" {
    static mut cl_message: Message;
    /// How much something leans that moves sideways, and at which speed that is reached.
    static mut cl_rollangle: Setting;
    static mut cl_rollspeed: Setting;
    fn Host_Error(format: *const c_char, ...) -> !;
    /// How much something with these angles and this velocity leans.
    fn Com_CalcRoll(
        angles: *const [f32; 3],
        velocity: *const [f32; 3],
        most: f32,
        speed: f32,
    ) -> f32;
    // This is in `rust/bridge_common.c`.
    fn Bridge_QuakeWorld() -> Client;
}

/// Reads an update of a player.
///
/// # Safety
///
/// The client must be reading a message, and have entities.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityStateQW_ReadPlayerUpdate() {
    // SAFETY: the caller guarantees this. There is space for the entity before it is used,
    // and there are no references when other functions are called.
    unsafe {
        let client = Bridge_QuakeWorld();
        let number = read(|message| message.byte()) + 1;
        let mut entities = Entities::get();
        if number >= entities.space {
            CL_ExpandEntities(number);
            entities = Entities::get();
        }
        let protocol = Protocol(entities.protocol);
        let (model, players) = (client.player_model, client.players);
        let place = number as usize;
        let entity = entities.entity(place);
        let state = &raw mut (*entity).current;
        state.copy_to_nonoverlapping(&raw mut (*entity).previous, 1);
        let update = read(|message| {
            let number = number as u16;
            quakeworld::read_player(message, &mut *state, number, model, players, protocol)
        });

        let is_own = number == client.own;
        let view = if is_own { *client.view } else { update.view };
        let velocity = update.velocity;
        (*state).angles = quakeworld::model_angles(view);
        (*state).angles[2] = Com_CalcRoll(
            &raw const (*state).angles,
            &raw const velocity,
            cl_rollangle.value,
            cl_rollspeed.value,
        ) * 4.0;
        if is_own {
            advance(client.punch_angle, [0.0; 3]);
            advance(client.punch_origin, [0.0; 3]);
            advance(client.velocity, velocity);
            advance(client.zoom, 1.0);
            *client.ideal_pitch = 0.0;
            *client.weapon_frame = update.weapon_frame;
            *client.view_height = update.view_height;
        }
        // The server doesn't tell the time.
        (*state).time = entities.time - f64::from(update.age) * 0.001;
        *entities.active.add(place) = 1;
        CL_MoveLerpEntityStates(entity);
    }
}

/// Remembers the last value, and sets a new one.
///
/// # Safety
///
/// `values` must be readable and writable.
unsafe fn advance<T: Copy>(values: *mut Pair<T>, new: T) {
    // SAFETY: the caller guarantees this.
    unsafe { *values = [new, (*values)[0]] };
}

/// The client, while it reads a snapshot.
struct Reading {
    entities: Entities,
    complete: *mut c_uint,
    is_verbose: bool,
}

impl Reading {
    /// Prints a format with one whole number, for `developer_networkentities 2`.
    fn report(&self, format: &CStr, x: c_int) {
        if self.is_verbose {
            // SAFETY: all callers have such a format.
            unsafe { Con_Printf(format.as_ptr(), x) };
        }
    }
}

impl Listener for Reading {
    fn baseline(&self, number: u16) -> &EntityState {
        if c_int::from(number) >= self.entities.space {
            return &EntityState::DEFAULT;
        }
        // SAFETY: the entity exists, and nothing changes it meanwhile.
        unsafe { &(*self.entities.entity(number.into())).baseline }
    }

    fn copied(&mut self, number: u16) {
        self.report(c"copy %i\n", number.into());
    }

    fn removed(&mut self, number: u16, is_mistake: bool) {
        self.report(c"remove %i\n", number.into());
        if is_mistake {
            // SAFETY: only this thread uses the client, and the format has one whole number.
            unsafe {
                *self.complete = 0;
                Con_Printf(
                    c"^3WARNING: U_REMOVE %i on full update\n".as_ptr(),
                    c_int::from(number),
                );
            }
        }
    }

    fn found(&mut self, number: u16, is_known: bool) {
        let format = if is_known {
            c"delta %i\n"
        } else {
            c"baseline %i\n"
        };
        self.report(format, number.into());
    }

    fn updated(&mut self, state: &EntityState, parts: i32, effects: i32) {
        if !self.is_verbose {
            return;
        }
        self.report(c"ReadFields e%i", state.number.into());
        for (part, format, x) in [
            (part::MODEL, c" U_MODEL %i", state.model.into()),
            (part::FRAME, c" U_FRAME %i", state.frame.into()),
            (part::COLORMAP, c" U_COLORMAP %i", state.colormap.into()),
            (part::SKIN, c" U_SKIN %i", state.skin.into()),
            (part::EFFECTS, c" U_EFFECTS %i", effects),
        ] {
            if parts & part != 0 {
                self.report(format, x);
            }
        }
        let (origin, angles) = (state.origin, state.angles);
        for (part, format, x) in [
            (part::ORIGIN_1, c" U_ORIGIN1 %f", origin[0]),
            (part::ANGLE_1, c" U_ANGLE1 %f", angles[0]),
            (part::ORIGIN_2, c" U_ORIGIN2 %f", origin[1]),
            (part::ANGLE_2, c" U_ANGLE2 %f", angles[1]),
            (part::ORIGIN_3, c" U_ORIGIN3 %f", origin[2]),
            (part::ANGLE_3, c" U_ANGLE3 %f", angles[2]),
        ] {
            if parts & part != 0 {
                // SAFETY: a format with one number.
                unsafe { Con_Printf(format.as_ptr(), f64::from(x)) };
            }
        }
        // SAFETY: terminated.
        unsafe {
            if parts & part::SOLID != 0 {
                Con_Print(c" U_SOLID".as_ptr());
            }
            Con_Print(c"\n".as_ptr());
        }
    }
}

/// Reads all entities that the player sees, except for players. If `delta` is set, as
/// changes since a snapshot that the client has asked for.
///
/// # Safety
///
/// The client must be reading a message, and have entities. This leaves with `longjmp` if
/// there are too many entities.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrameQW_CL_ReadFrame(delta: bool) {
    // SAFETY: the caller guarantees this. The database belongs to the client, and is only
    // borrowed while a snapshot is read, which calls nothing that uses it. Errors leave this
    // function over its frame, which has nothing to drop.
    unsafe {
        let client = Bridge_QuakeWorld();
        let mut reading = Reading {
            entities: Entities::get(),
            complete: client.complete,
            is_verbose: engine::developer_networkentities.integer >= 2,
        };
        if (*client.database).is_null() {
            // The engine clears the memory.
            let (pool, size) = (reading.entities.pool, size_of::<Database>());
            *client.database = engine::allocate(pool, size, c"cl_ents_qw.rs", line!()).cast();
        }
        let d = *client.database;

        // The next message to the server says which snapshot this was.
        *client.complete = client.received;
        let place = quakeworld::place(client.received);
        let base = if delta {
            let number = read(|message| message.byte());
            let asked = (*client.asked)[place];
            if quakeworld::place(number as u32) != quakeworld::place(asked) {
                Con_DPrintf(c"WARNING: from mismatch\n".as_ptr());
            }
            Base::new(asked, client.sent)
        } else {
            Base::Baselines
        };
        if base == Base::TooOld {
            Con_DPrintf(c"delta update too old\n".as_ptr());
            *client.complete = 0;
        }

        let players = client.players;
        let snapshots = &mut (*d).snapshots;
        let result = read(|message| {
            quakeworld::read_snapshot(message, snapshots, place, base, players, &mut reading)
        });
        if result.is_err() {
            Host_Error(
                c"EntityFrameQW_CL_ReadFrame: newsnap->num_entities == MAX_PACKETENTITIES".as_ptr(),
            );
        }
        if cl_message.bad_read {
            return; // the caller prints an error
        }
        let snapshot = &raw const (*d).snapshots[place];
        update_entities(reading.entities, &*snapshot, players);
    }
}

/// Moves the entities behind the players to where the snapshot has them, and removes those
/// that it doesn't have.
///
/// # Safety
///
/// The client must have entities, which nothing else uses.
unsafe fn update_entities(mut entities: Entities, snapshot: &Snapshot, players: c_int) {
    // SAFETY: the caller guarantees this. Only entities up to the count are used, for which
    // there is space.
    unsafe {
        let states = snapshot.states();
        let last = states.last().map_or(1, |state| state.number.into());
        if *entities.count <= last {
            *entities.count = last + 1;
            if last >= entities.space {
                CL_ExpandEntities(last);
                entities = Entities::get();
            }
        }

        let count = raw::length(*entities.count);
        let mut number = raw::length(players + 1);
        let remove = |numbers: core::ops::Range<usize>| {
            for number in numbers {
                let active = entities.active.add(number);
                if *active != 0 {
                    *active = 0;
                    (*entities.entity(number)).current.active = 0;
                }
            }
        };
        for state in states {
            let next = usize::from(state.number).max(number);
            remove(number..next.min(raw::length(entities.space)));
            number = next;
            if number >= count {
                return;
            }
            let entity = entities.entity(number);
            let current = &raw mut (*entity).current;
            // Assignments would copy it twice.
            current.copy_to_nonoverlapping(&raw mut (*entity).previous, 1);
            current.copy_from_nonoverlapping(state, 1);
            (*current).time = entities.time;
            CL_MoveLerpEntityStates(entity);
            *entities.active.add(number) = 1;
            number += 1;
        }
        remove(number..count);
    }
}
