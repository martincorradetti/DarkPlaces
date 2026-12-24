//! Replaces `sv_ents.c`; declared in `server.h` and `protocol.h`.
//!
//! What the server tells a client about entities in each message, and the frames of the
//! protocols DP1 to DP3. `sv_send.c` decides which entities a client sees.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};

use dp_net::entity::{ACTIVE_NETWORK, ACTIVE_SHARED, EntityState, MAX_ENTITIES};
use dp_net::history::Disorder;
use dp_net::update::{self, Sender, Update};

use crate::database::Database;
use crate::engine::{self, Con_Print, Con_Printf};
use crate::message::Message;
use crate::program::{Entity, Field, Program, server_program};
use crate::server::{self, Client};

/// `svc_entities`, the number of the message.
const ENTITIES: u8 = 57;
/// Ends the list of entities.
const END: u16 = 0xffff;
/// How far the eyes of a player are above its origin.
const EYE_HEIGHT: f32 = 22.0;
/// The space that has to be left in a message.
const LEAST_SPACE: c_int = 25;
/// How many messages in a row can have nothing about entities.
const MOST_SKIPPED: c_int = 16;
/// `RENDER_EXTERIORMODEL`: a player doesn't see this entity from its own eyes.
const EXTERIOR_MODEL: u8 = 8;

/// What the server keeps while it chooses the entities that a client sees: `serverview_t` in
/// `rust/bridge_common.c`. Code of the game may run in between and change all of it.
#[repr(C)]
struct View {
    message: *mut *mut Message,
    /// The number of the client, and that of its entity.
    client: *mut c_int,
    viewer: *mut c_int,
    /// Statistics.
    culled_by_leafs: *mut c_int,
    culled_by_traces: *mut c_int,
    visible: *mut c_int,
    total: *mut c_int,
    /// The places that it sees from. There is space for at least two.
    eyes: *mut [f32; 3],
    eye_count: *mut c_int,
    /// The parts of the map that it may see, or null.
    leafs: *mut *mut u8,
    /// Lists for the entities that it sees, with space for `MAX_ENTITIES`.
    states: *mut *const EntityState,
    shared: *mut u16,
    /// All entities that clients can see.
    entity_count: *mut c_int,
    entities: *mut EntityState,
    /// Marks those that the current client sees, by number.
    mark: *mut c_int,
    marks: *const c_int,
}

unsafe extern "C" {
    static mut sv_cullentities_stats: engine::Setting;
    static mut sv_cullentities_trace_prediction: engine::Setting;
    static mut sv_cullentities_trace_prediction_time: engine::Setting;

    // These two are in `rust/bridge_common.c`.
    fn Bridge_ServerView() -> View;
    fn Bridge_AddVisibleLeafs(eye: *const [f32; 3], merge: bool) -> bool;

    /// Whether one of some traces from an eye reaches a box.
    fn SV_CanSeeBox(
        traces: c_int,
        jitter: f32,
        enlarge: f32,
        expand: f32,
        eye: *const [f32; 3],
        mins: *const [f32; 3],
        maxs: *const [f32; 3],
    ) -> bool;
    /// Adds the places of cameras that the client sees.
    fn SV_AddCameraEyes();
    /// Marks an entity if the client sees it.
    fn SV_MarkWriteEntityStateToClient(state: *mut EntityState, client: *mut Client);

    /// Sets all of it to zeros.
    fn EntityFrame_ClearDatabase(d: *mut Database);
    fn Protocol_WriteStatsReliable();
    fn EntityFrameCSQC_WriteFrame(
        msg: *mut Message,
        maxsize: c_int,
        numnumbers: c_int,
        numbers: *const u16,
        framenum: c_int,
    ) -> bool;
    fn EntityFrameQuake_WriteFrame(
        msg: *mut Message,
        maxsize: c_int,
        numstates: c_int,
        states: *const *const EntityState,
    ) -> bool;
    fn EntityFrame4_WriteFrame(
        msg: *mut Message,
        maxsize: c_int,
        d: *mut c_void,
        numstates: c_int,
        states: *const *const EntityState,
    ) -> bool;
    fn EntityFrame5_WriteFrame(
        msg: *mut Message,
        maxsize: c_int,
        d: *mut c_void,
        numstates: c_int,
        states: *const *const EntityState,
        viewentnum: c_int,
        movesequence: c_uint,
        need_empty: bool,
    ) -> bool;
}

/// Appends an update to a message.
///
/// # Safety
///
/// `msg` must be a message that can be written. This may leave with `longjmp`.
unsafe fn append(msg: *mut Message, update: &Update) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let bytes = update.bytes();
        if (*msg).size + bytes.len() as c_int <= (*msg).capacity {
            Message::append(msg, bytes);
            return;
        }
        for number in update.numbers() {
            Message::append(msg, number);
        }
    }
}

/// Appends an update of an entity, and prints that for `developer_networkentities 2`.
///
/// # Safety
///
/// As for [`append`], and the server's program must have the entity.
unsafe fn append_and_report(msg: *mut Message, number: u16, update: &Update) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let start = (*msg).size;
        append(msg, update);
        if engine::developer_networkentities.integer >= 2 {
            let size = (*msg).size - start;
            Program::report_update(server_program(), number, size, update.parts as c_int);
        }
    }
}

/// Appends the number of an entity and what has changed about it since an old state, or that
/// it is gone, or nothing. This is for the protocols DP1 to DP4.
///
/// # Safety
///
/// `msg` must be a message that can be written, both states readable, and the entity one that
/// the server has. This may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityState_WriteUpdate(
    ent: *const EntityState,
    msg: *mut Message,
    delta: *const EntityState,
) {
    // SAFETY: the caller guarantees this. The states aren't borrowed any more when the update
    // is appended.
    unsafe {
        if let Some(update) = Update::new(&*ent, &*delta, server::protocol()) {
            append_and_report(msg, (*ent).number, &update);
        }
    }
}

/// Remembers a frame that is sent.
///
/// The original doesn't store the entities correctly, see bug 7 in `KNOWN_BUGS.md`.
///
/// # Safety
///
/// `d` must be a history, and `states` have `count` pointers to states of entities.
unsafe fn remember(
    d: *mut Database,
    eye: [f32; 3],
    number: c_int,
    count: usize,
    states: *const *const EntityState,
) {
    // SAFETY: the caller guarantees this. The history isn't borrowed while other functions use it.
    unsafe {
        let history = &raw mut (*d).history;
        (*history).set_eye(eye);
        if !(*history).has_space(count) {
            EntityFrame_ClearDatabase(d);
        }
        let message = match (*history).reserve(number, count) {
            Ok(places) => {
                for (i, place) in places.into_iter().flatten().enumerate() {
                    (*states.add(i)).copy_to_nonoverlapping(place, 1);
                }
                return;
            }
            Err(Disorder::Repeated) => {
                c"EntityFrame_AddFrame: tried to add out of sequence frame to database\n"
            }
            Err(Disorder::Older) => c"EntityFrame_AddFrame: out of sequence frames in database\n",
        };
        Con_Print(message.as_ptr());
    }
}

/// The server, while it sends a frame. Whoever makes one guarantees that all of this is valid
/// and that nothing else changes the states meanwhile.
struct Server {
    program: *mut Program,
    message: *mut Message,
    states: *const *const EntityState,
    count: usize,
    database: *const Database,
}

impl Sender for Server {
    fn visible(&self, place: usize) -> Option<&EntityState> {
        // SAFETY: there are so many valid pointers.
        (place < self.count).then(|| unsafe { &**self.states.add(place) })
    }

    fn old(&self, place: usize) -> Option<&EntityState> {
        // SAFETY: the history is valid.
        let frame = unsafe { &(*self.database).delta_frame };
        frame.states().get(place)
    }

    fn is_shared(&self, number: u16) -> bool {
        // SAFETY: the program is loaded.
        unsafe { Program::is_shared(self.program, number.into()) }
    }

    fn update(&mut self, number: u16, update: &Update) {
        // SAFETY: the message is valid, and the server has the entity. This may leave with
        // `longjmp`, but there are no references to anything of the server.
        unsafe { append_and_report(self.message, number, update) };
    }

    fn remove(&mut self, number: u16) {
        // SAFETY: as above.
        unsafe { append(self.message, &Update::gone(number)) };
    }
}

/// Sends a frame of the protocols DP1 to DP3: all entities that a client sees, as changes
/// since the last frame that it got.
///
/// # Safety
///
/// `msg` must be a message that can be written, `d` a history, and `states` have
/// `count` pointers to states of entities that the server has, by ascending number. This may
/// leave with `longjmp`.
pub unsafe fn write_frame(
    msg: *mut Message,
    d: *mut Database,
    count: usize,
    states: *const *const EntityState,
    viewer: c_int,
) {
    // SAFETY: the caller guarantees this. The history doesn't overlap with the old frame, and
    // isn't borrowed while other functions use it.
    unsafe {
        let history = &raw mut (*d).history;
        (*history).latest = (*history).latest.wrapping_add(1);
        let mut eye = [0.0; 3];
        for i in 0..count {
            let state = *states.add(i);
            if c_int::from((*state).number) == viewer {
                eye = (*state).origin;
                eye[2] += EYE_HEIGHT;
                break;
            }
        }
        remember(d, eye, (*history).latest, count, states);
        let old = &raw mut (*d).delta_frame;
        (*history).fetch((*history).acknowledged, &mut *old);

        Message::append(msg, &[ENTITIES]);
        Message::append(msg, &(*old).number.to_le_bytes());
        Message::append(msg, &(*history).latest.to_le_bytes());
        for x in eye {
            Message::append(msg, &x.to_le_bytes());
        }
        let mut server = Server {
            program: server_program(),
            message: msg,
            states,
            count,
            database: d,
        };
        update::write_frame(&mut server, server::protocol());
        Message::append(msg, &END.to_le_bytes());
    }
}

/// Finds the places that a client sees from, and the parts of the map that it may see.
///
/// # Safety
///
/// `client` must be a client of the server, whose program is loaded, and there must be a
/// current client. This runs code of the game and may leave with `longjmp`.
unsafe fn look(view: &View, client: *mut Client, entity: *mut Entity) {
    // SAFETY: the caller guarantees this. The pointers of the view stay valid.
    unsafe {
        let program = server_program();
        let camera = Program::entity(program, (*client).camera);
        let origin: [f32; 3] = Program::floats(program, camera, Field::Origin);
        let offset: [f32; 3] = Program::floats(program, entity, Field::ViewOffset);
        let eye: [f32; 3] = core::array::from_fn(|i| origin[i] + offset[i]);
        if !Bridge_AddVisibleLeafs(&eye, false) {
            *view.leafs = core::ptr::null_mut();
        }
        *view.eyes = eye;
        *view.eye_count = 1;

        // Where the player will be when the message arrives.
        if sv_cullentities_trace_prediction.integer != 0 {
            let limit = sv_cullentities_trace_prediction_time.value;
            let ping = (*server::current_client()).ping;
            let time = if ping >= 0.0 {
                if ping < limit { ping } else { limit }
            } else {
                0.0
            };
            let velocity: [f32; 3] = Program::floats(program, camera, Field::Velocity);
            let next: [f32; 3] = core::array::from_fn(|i| eye[i] + time * velocity[i]);
            if SV_CanSeeBox(1, 0.0, 0.0, 0.0, &eye, &next, &next) {
                *view.eyes.add(1) = next;
                *view.eye_count = 2;
            }
        }
        SV_AddCameraEyes();
        let mut i = 1;
        while i < *view.eye_count {
            let is_known = !(*view.leafs).is_null();
            Bridge_AddVisibleLeafs(view.eyes.add(i as usize), is_known);
            i += 1;
        }
    }
}

/// Fills the lists of the entities that a client sees, and returns how many are in each: those
/// that the server sends, and those that the game sends itself.
///
/// # Safety
///
/// As for [`look`], which must be done.
unsafe fn choose(view: &View, client: *mut Client) -> [usize; 2] {
    // SAFETY: the caller guarantees this. There are no references to states while code of the
    // game may run.
    unsafe {
        *view.mark = (*view.mark).wrapping_add(1);
        let count = || (*view.entity_count).clamp(0, MAX_ENTITIES as c_int) as usize;
        let mut i = 0;
        while i < count() {
            SV_MarkWriteEntityStateToClient(view.entities.add(i), client);
            i += 1;
        }

        let [mut sent, mut shared] = [0; 2];
        for i in 0..count() {
            let state = view.entities.add(i);
            let number = (*state).number;
            if usize::from(number) >= MAX_ENTITIES || *view.marks.add(number.into()) != *view.mark {
                continue;
            }
            match (*state).active {
                ACTIVE_NETWORK => {
                    match c_int::from((*state).exterior_model_for) {
                        0 => {}
                        player if player == *view.viewer => (*state).flags |= EXTERIOR_MODEL,
                        _ => (*state).flags &= !EXTERIOR_MODEL,
                    }
                    *view.states.add(sent) = state;
                    sent += 1;
                }
                ACTIVE_SHARED => {
                    *view.shared.add(shared) = number;
                    shared += 1;
                }
                _ => {
                    let text = c"entity %d is in sv.sendentities and marked, but not active, please breakpoint me\n";
                    Con_Printf(text.as_ptr(), c_int::from(number));
                }
            }
        }
        [sent, shared]
    }
}

/// Tells a client about all entities that it sees, in at most `maxsize` bytes.
///
/// # Safety
///
/// `client` must be a client of the server, which has a program and a current client, and
/// `clent` an entity of the program. `msg` must be a message that can be written. This runs
/// code of the game, and may leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SV_WriteEntitiesToClient(
    client: *mut Client,
    clent: *mut Entity,
    msg: *mut Message,
    maxsize: c_int,
) {
    // SAFETY: the caller guarantees this. The functions of the game can change everything, so
    // nothing of the server is borrowed or remembered while they run.
    unsafe {
        if (*msg).size + LEAST_SPACE > maxsize {
            return;
        }
        let view = Bridge_ServerView();
        let number = client.offset_from(server::clients()) as c_int;
        *view.message = msg;
        *view.client = number;
        for number in [
            view.culled_by_leafs,
            view.culled_by_traces,
            view.visible,
            view.total,
            view.eye_count,
        ] {
            *number = 0;
        }
        *view.viewer = clent.offset_from((*server_program()).entities) as c_int;
        look(&view, client, clent);
        let [sent, shared] = choose(&view, client);
        if sv_cullentities_stats.integer != 0 {
            report(&view, (&raw const (*client).names).cast());
        }

        // The first member is the number of the last frame.
        let last = |database: *mut c_void| *database.cast::<c_int>();
        let [_, _, database] = (*client).databases;
        let (sent, shared) = (sent as c_int, shared as c_int);
        let frame = if database.is_null() {
            0
        } else {
            last(database).wrapping_add(1)
        };
        let is_changed = EntityFrameCSQC_WriteFrame(msg, maxsize, shared, view.shared, frame);
        let [history, history4, database] = (*client).databases;
        // Only newer protocols need frames without entities, because they are also the answer
        // to a movement.
        let mut need_empty = is_changed && !database.is_null();
        need_empty |= (*client).skipped_frames >= MOST_SKIPPED;
        let sequence = (*client).move_sequence;
        need_empty |= sequence != (*client).answered_move;
        (*client).answered_move = sequence;

        let player = number + 1;
        let states: *const *const EntityState = view.states;
        let success = if !database.is_null() {
            EntityFrame5_WriteFrame(
                msg, maxsize, database, sent, states, player, sequence, need_empty,
            )
        } else {
            let success = if !history4.is_null() {
                EntityFrame4_WriteFrame(msg, maxsize, history4, sent, states)
            } else if !history.is_null() {
                write_frame(msg, history.cast(), sent as usize, states, player);
                true
            } else {
                EntityFrameQuake_WriteFrame(msg, maxsize, sent, states)
            };
            Protocol_WriteStatsReliable();
            success
        };
        (*client).skipped_frames = if success {
            0
        } else {
            (*client).skipped_frames.wrapping_add(1)
        };
    }
}

/// Prints how many entities a client sees, for `sv_cullentities_stats 1`.
///
/// # Safety
///
/// The view must be valid, and `name` a string.
unsafe fn report(view: &View, name: *const c_char) {
    const FORMAT: &CStr =
        c"client \"%s\" entities: %d total, %d visible, %d culled by: %d pvs %d trace\n";
    // SAFETY: the caller guarantees this, and the format fits the arguments.
    unsafe {
        let [leafs, traces] = [*view.culled_by_leafs, *view.culled_by_traces];
        let (total, visible) = (*view.total, *view.visible);
        let culled = leafs + traces;
        Con_Printf(FORMAT.as_ptr(), name, total, visible, culled, leafs, traces);
    }
}
