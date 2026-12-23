//! Replaces `sv_ents5.c`; declared in `protocol.h`.
//!
//! Each frame has the most urgent changes that fit, and says that it is a new one. The
//! client confirms each, so the server knows what got lost.

use core::ffi::{c_char, c_int, c_uint, c_void};

use dp_math::matrix::Matrix;
use dp_net::entity::{ACTIVE_NETWORK, EntityState};
use dp_net::frame5::{self, Change, Known, LOGS, Log, Owner, PRIORITIES, Queues, View};
use dp_net::update5::{self, Scene, Update, part};

use crate::message::Message;
use crate::model::Model;
use crate::program::{Program, server_program};
use crate::server::{current_client, player_limit, protocol, time};
use crate::{engine, raw};

/// `svc_updatestat`, `svc_updatestatubyte` and `svc_entities`, the numbers of messages.
const STAT: u8 = 3;
const SMALL_STAT: u8 = 51;
const ENTITIES: u8 = 57;
/// Marks the number of an entity that is gone. On its own, it ends the list.
const GONE: u16 = 0x8000;
const GONE_SIZE: c_int = 2;
/// The longest message about a stat, and what a frame without entities has.
const STAT_SIZE: c_int = 6;
const EMPTY_SIZE: c_int = 11;

/// `entityframe5_database_t`: what the server knows about a client. The engine only reads
/// the first number. Pool memory is cleared, and all zeros are valid.
#[repr(C)]
#[derive(Debug)]
pub struct Database {
    /// The number of the last frame.
    pub latest_frame: c_int,
    /// The entity of the player.
    pub viewer: c_int,
    /// What was sent and isn't confirmed.
    pub logs: [Log; LOGS],
    /// How many entities there is space for. All of the following are arrays of this
    /// length, but `visible`, or null if it is 0.
    pub capacity: c_int,
    /// See [`Known`].
    pub changes: *mut u32,
    /// See [`Known`].
    pub priorities: *mut u8,
    /// See [`Known`].
    pub sent: *mut c_int,
    /// See [`Known`]. These come first in the memory that all arrays share.
    pub states: *mut EntityState,
    /// See [`Known`].
    pub visible: *mut u8,
    /// Only used while a frame is written.
    pub queues: Queues,
}

unsafe extern "C" {
    static mut sv_mempool: *mut c_void;
    fn SV_GetModelByIndex(index: c_int) -> *const Model;
    fn Host_Error(format: *const c_char, ...) -> !;
}

/// The arrays of a database.
///
/// # Safety
///
/// `d` must be a database, and nothing else may use its arrays meanwhile.
unsafe fn known<'a>(d: *mut Database) -> Known<'a> {
    // SAFETY: the caller guarantees this, and the arrays are as long as `capacity` says.
    unsafe {
        let count = raw::length((*d).capacity);
        Known {
            changes: raw::slice_mut((*d).changes, count),
            priorities: raw::slice_mut((*d).priorities, count),
            sent: raw::slice_mut((*d).sent, count),
            states: raw::slice_mut((*d).states, count),
            visible: raw::slice_mut((*d).visible, count.div_ceil(8)),
        }
    }
}

/// Makes space for more entities.
///
/// # Safety
///
/// As for [`known`].
unsafe fn grow(d: *mut Database, capacity: c_int) {
    // SAFETY: the caller guarantees this. The new memory has space for all arrays, and
    // they are in the order of their alignment.
    unsafe {
        if capacity <= (*d).capacity {
            return;
        }
        let count = raw::length(capacity);
        let size = count * (size_of::<EntityState>() + 4 + 4 + 1) + count.div_ceil(8);
        let states: *mut EntityState =
            engine::allocate(sv_mempool, size, c"sv_ents5.rs", line!()).cast();
        let old_states = (*d).states;
        let old = known(d);
        let changes: *mut u32 = states.add(count).cast();
        let sent: *mut c_int = changes.add(count).cast();
        let priorities: *mut u8 = sent.add(count).cast();
        let visible = priorities.add(count);
        states.copy_from_nonoverlapping(old.states.as_ptr(), old.states.len());
        changes.copy_from_nonoverlapping(old.changes.as_ptr(), old.changes.len());
        sent.copy_from_nonoverlapping(old.sent.as_ptr(), old.sent.len());
        priorities.copy_from_nonoverlapping(old.priorities.as_ptr(), old.priorities.len());
        visible.copy_from_nonoverlapping(old.visible.as_ptr(), old.visible.len());
        if !old_states.is_null() {
            engine::free(old_states.cast(), c"sv_ents5.rs", line!());
        }
        (*d).capacity = capacity;
        (*d).states = states;
        (*d).changes = changes;
        (*d).sent = sent;
        (*d).priorities = priorities;
        (*d).visible = visible;
    }
}

/// A database. Whoever makes one guarantees that it is valid, and that nothing else uses
/// its arrays meanwhile.
struct Arrays(*mut Database);

impl Owner for Arrays {
    fn known(&mut self) -> Known<'_> {
        // SAFETY: this borrows `self`, so nobody else has them.
        unsafe { known(self.0) }
    }

    fn grow(&mut self, entity: usize) {
        // SAFETY: as above.
        unsafe { grow(self.0, (entity as c_int + 256) & !255) };
    }

    fn warn(&mut self, entity: usize) {
        let text = c"Protocol: Runaway loop recursing tagentity links on entity %i\n";
        // SAFETY: the format fits.
        unsafe { engine::Con_DPrintf(text.as_ptr(), entity as c_int) };
    }
}

/// How long a frame of a model takes, or 0.
fn duration(model: u16, frame: c_int) -> f64 {
    // SAFETY: a loaded model has as many frames as it says, or none.
    unsafe {
        let Some(model) = SV_GetModelByIndex(model.into()).as_ref() else {
            return 0.0;
        };
        let frame = usize::try_from(frame).ok();
        let frame = frame.filter(|&frame| frame < raw::length(model.frame_count));
        match frame {
            Some(frame) if !model.scenes.is_null() => {
                let scene = &*model.scenes.add(frame);
                if scene.frame_rate == 0.0 {
                    0.0
                } else {
                    (scene.frame_count as f32 / scene.frame_rate).into()
                }
            }
            _ => 0.0,
        }
    }
}

/// The poses of the bones of an entity, if QuakeC controls them. Code of the game may have
/// freed them since the state was made. C reads them anyway (see `KNOWN_BUGS.md`), but this
/// gives none then.
///
/// # Safety
///
/// `program` must be loaded, and nothing may change the bones while they are in use.
unsafe fn bones<'a>(
    program: *const Program,
    entity: usize,
    state: &EntityState,
) -> Option<&'a [Matrix]> {
    // SAFETY: the caller guarantees this. The number is checked, and an entity's skeleton has
    // one transform for each bone of its model, which stays loaded.
    unsafe {
        if !update5::has_skeleton(state) || entity >= raw::length((*program).max_entities) {
            return None;
        }
        let [model, bones] = (*(*(*program).entities.add(entity)).private).skeleton;
        if state.skeleton != [model, bones] {
            return None;
        }
        let count = (*(model as *const Model)).bone_count;
        Some(raw::slice(bones as *const Matrix, raw::length(count)))
    }
}

/// Makes a database for a client.
///
/// # Safety
///
/// `pool` must be a memory pool.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame5_AllocDatabase(pool: *mut c_void) -> *mut Database {
    // SAFETY: the caller guarantees the pool.
    unsafe { engine::allocate(pool, size_of::<Database>(), c"sv_ents5.rs", line!()).cast() }
}

/// Frees a database.
///
/// # Safety
///
/// `d` must come from [`EntityFrame5_AllocDatabase`], and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame5_FreeDatabase(d: *mut Database) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if !(*d).states.is_null() {
            engine::free((*d).states.cast(), c"sv_ents5.rs", line!());
        }
        engine::free(d.cast(), c"sv_ents5.rs", line!());
    }
}

/// Sends everything again that was only in frames up to `framenum`, which got lost. This
/// is about the current client.
///
/// # Safety
///
/// `d` must be the database of the current client.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame5_LostFrame(d: *mut Database, framenum: c_int) {
    // SAFETY: the caller guarantees this, and nothing here runs other code.
    unsafe {
        let stats = known(d).lose(&mut (*d).logs, framenum);
        (*current_client()).stats.mark(&stats);
    }
}

/// Forgets what was sent up to a frame that has arrived.
///
/// # Safety
///
/// `d` must be a database.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame5_AckFrame(d: *mut Database, framenum: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { frame5::acknowledge(&mut (*d).logs, framenum) };
}

/// Sends a frame to the current client. Returns whether there was a reason for one.
///
/// # Safety
///
/// `msg` must be a message that can be written, `d` the database of the current client, and
/// `states` readable for `numstates` pointers to states of entities that the server has, by
/// ascending number. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame5_WriteFrame(
    msg: *mut Message,
    maxsize: c_int,
    d: *mut Database,
    numstates: c_int,
    states: *const *const EntityState,
    viewentnum: c_int,
    movesequence: c_uint,
    need_empty: bool,
) -> bool {
    let program = server_program();
    // SAFETY: the caller guarantees the arguments. There are no references to the message or
    // the client while C code runs, and only the queues of the database are borrowed while
    // it allocates memory or prints.
    unsafe {
        grow(d, (*program).max_entities);
        let frame = (*d).latest_frame.wrapping_add(1);
        (*d).viewer = viewentnum;

        let free = (*d).logs.iter().position(|log| log.number == 0);
        let free = free.unwrap_or_else(|| {
            engine::Con_DPrintf(
                c"EntityFrame5_WriteFrame: packetlog overflow for a client, resetting\n".as_ptr(),
            );
            EntityFrame5_LostFrame(d, frame);
            0
        });
        // Only starts when there is something to write.
        let log = (&raw mut (*d).logs).cast::<Log>().add(free);

        let states = raw::slice(states, raw::length(numstates));
        known(d).see(states.iter().map(|&state| &*state), frame);
        let view = View {
            viewer: raw::length(viewentnum),
            players: player_limit(),
        };
        let found = frame5::make_queues(&mut Arrays(d), &mut (*d).queues, view);

        // Older ones have other ways for this.
        let protocol = protocol();
        if protocol.has_stats_in_frames() {
            write_stats(msg, maxsize, log, frame);
        }
        if (*log).number == 0 {
            if !found && !need_empty {
                return false;
            }
            (*log).start(frame);
        }

        if engine::developer_networkentities.integer >= 10 {
            engine::Con_Printf(c"send: svc_entities %i\n".as_ptr(), frame);
        }
        (*d).latest_frame = frame;
        Message::append(msg, &[ENTITIES]);
        Message::append(msg, &frame.to_le_bytes());
        if protocol.has_moves_in_frames() {
            Message::append(msg, &movesequence.to_le_bytes());
        }
        for priority in (0..PRIORITIES).rev() {
            let mut place = 0;
            while (*log).has_space() {
                let Some(entity) = (*d).queues.get(priority, place) else {
                    break;
                };
                place += 1;
                write_entity(msg, maxsize, d, log, entity, view.players);
            }
        }
        Message::append(msg, &GONE.to_le_bytes());
        true
    }
}

/// Writes the stats of the current client that have changed, as long as there is space.
///
/// # Safety
///
/// As for [`EntityFrame5_WriteFrame`]. `log` must be the log for this frame.
unsafe fn write_stats(msg: *mut Message, maxsize: c_int, log: *mut Log, frame: c_int) {
    // SAFETY: the caller guarantees this. There are no references while C code runs.
    unsafe {
        let client = current_client();
        for stat in 0..=u8::MAX {
            if (*msg).size + STAT_SIZE + EMPTY_SIZE > maxsize {
                break;
            }
            let Some(value) = (*client).stats.take_change(stat) else {
                continue;
            };
            if (*log).number == 0 {
                (*log).start(frame);
            }
            (*log).add_stat(stat);
            if let Ok(value) = u8::try_from(value) {
                Message::append(msg, &[SMALL_STAT, stat, value]);
            } else {
                let [a, b, c, e] = value.to_le_bytes();
                Message::append(msg, &[STAT, stat, a, b, c, e]);
            }
        }
    }
}

/// Writes what has changed about an entity, if there is enough space.
///
/// # Safety
///
/// As for [`EntityFrame5_WriteFrame`]. `log` must be the log for this frame, and the
/// database must have the entity.
unsafe fn write_entity(
    msg: *mut Message,
    maxsize: c_int,
    d: *mut Database,
    log: *mut Log,
    entity: usize,
    players: usize,
) {
    let program = server_program();
    // SAFETY: the caller guarantees this. The state and the bones are only borrowed while C
    // code looks up a model.
    unsafe {
        let state = (*d).states.add(entity);
        let changes = (*d).changes.add(entity);
        if *changes & part::EVERYTHING != 0 {
            *changes = part::EVERYTHING | update5::changes(&EntityState::DEFAULT, &*state);
        }
        let parts = *changes;
        // Those with this function are sent in another way. They count as sent.
        let is_shared = (*state).active == ACTIVE_NETWORK && Program::is_shared(program, entity);
        let update = if is_shared {
            Update::EMPTY
        } else {
            let scene = Scene {
                players,
                time: time(),
                duration,
                bones: bones(program, entity, &*state),
            };
            update5::describe(&*state, parts, &scene)
        };
        let Some(bytes) = update.bytes() else {
            Host_Error(c"SZ_GetSpace: overflow without allowoverflow set".as_ptr());
        };
        let size = bytes.len() as c_int;
        if !is_shared && engine::developer_networkentities.integer >= 2 {
            let (number, parts) = (entity as u16, update.parts as c_int);
            Program::report_update(program, number, size, parts);
        }
        if (*msg).size + size + GONE_SIZE > maxsize {
            return; // a smaller one may fit
        }
        Message::append(msg, bytes);
        *(*d).sent.add(entity) = (*log).number;
        (*log).add(Change {
            entity: entity as u32,
            parts,
        });
        *changes = 0;
        *(*d).priorities.add(entity) = 0;
    }
}
