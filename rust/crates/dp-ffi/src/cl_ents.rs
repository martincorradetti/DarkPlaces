//! Replaces `cl_ents.c`; declared in `protocol.h`.

use core::ffi::{CStr, c_char, c_int, c_void};

use dp_net::entity::EntityState;
use dp_net::history::Disorder;
use dp_net::message::Protocol;
use dp_net::update::{self, Listener, part};

use crate::client::{CL_ExpandEntities, CL_MoveLerpEntityStates, Entities, read};
use crate::database::Database;
use crate::engine::{self, Con_Print, Con_Printf};
use crate::raw;

unsafe extern "C" {
    fn Host_Error(format: *const c_char, ...) -> !;
    /// Remembers to tell the server that this frame has arrived.
    fn CL_NewFrameReceived(number: c_int);
    fn EntityFrame_AllocDatabase(pool: *mut c_void) -> *mut Database;
    /// Sets all of it to zeros.
    fn EntityFrame_ClearDatabase(d: *mut Database);
}

/// Reads which parts an update of an entity has.
///
/// # Safety
///
/// The client must be reading a message.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityState_ReadExtendBits() -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { read(update::read_parts) as c_int }
}

/// Reads these parts of an entity.
///
/// # Safety
///
/// The client must be reading a message, and `e` be readable and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityState_ReadFields(e: *mut EntityState, bits: u32) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let protocol = Protocol(Entities::get().protocol);
        read(|message| update::read(message, &mut *e, bits, protocol));
        report(&*e, bits);
    }
}

/// Prints an update, for `developer_networkentities 2`.
fn report(state: &EntityState, parts: u32) {
    // SAFETY: only this thread changes the setting.
    if unsafe { engine::developer_networkentities.integer } < 2 {
        return;
    }
    let has = |part: u32| parts & part != 0;
    let whole = |part: u32, format: &CStr, x: c_int| {
        if has(part) {
            // SAFETY: a format with one whole number.
            unsafe { Con_Printf(format.as_ptr(), x) };
        }
    };
    let float = |part: u32, format: &CStr, x: f32| {
        if has(part) {
            // SAFETY: a format with one number.
            unsafe { Con_Printf(format.as_ptr(), f64::from(x)) };
        }
    };
    let (origin, angles) = (state.origin, state.angles);
    // SAFETY: a format with one whole number.
    unsafe { Con_Printf(c"ReadFields e%i".as_ptr(), c_int::from(state.number)) };
    float(part::ORIGIN_1, c" E_ORIGIN1 %f", origin[0]);
    float(part::ORIGIN_2, c" E_ORIGIN2 %f", origin[1]);
    float(part::ORIGIN_3, c" E_ORIGIN3 %f", origin[2]);
    float(part::ANGLE_1, c" E_ANGLE1 %f", angles[0]);
    float(part::ANGLE_2, c" E_ANGLE2 %f", angles[1]);
    float(part::ANGLE_3, c" E_ANGLE3 %f", angles[2]);
    let model = part::MODEL_1 | part::MODEL_2;
    whole(model, c" E_MODEL %i", state.model.into());
    let frame = part::FRAME_1 | part::FRAME_2;
    whole(frame, c" E_FRAME %i", state.frame.into());
    let effects = part::EFFECTS_1 | part::EFFECTS_2;
    whole(effects, c" E_EFFECTS %i", state.effects);
    let [alpha, scale] = [state.alpha, state.scale].map(f32::from);
    float(part::ALPHA, c" E_ALPHA %f", alpha / 255.0);
    float(part::SCALE, c" E_SCALE %f", scale / 16.0);
    whole(part::COLORMAP, c" E_COLORMAP %i", state.colormap.into());
    whole(part::SKIN, c" E_SKIN %i", state.skin.into());
    let size = c_int::from(state.glow_size) * 4;
    whole(part::GLOW_SIZE, c" E_GLOWSIZE %i", size);
    let color = state.glow_color.into();
    whole(part::GLOW_COLOR, c" E_GLOWCOLOR %i", color);
    // SAFETY: the values fit the formats.
    unsafe {
        if has(part::LIGHT) {
            let [a, b, c, d] = state.light.map(c_int::from);
            Con_Printf(c" E_LIGHT %i:%i:%i:%i".as_ptr(), a, b, c, d);
        }
        let flags = state.light_flags.into();
        whole(part::LIGHT_FLAGS, c" E_LIGHTPFLAGS %i", flags);
        if has(part::ATTACHMENT) {
            let (entity, tag): (c_int, c_int) = (state.tag_entity.into(), state.tag.into());
            Con_Printf(c" E_TAGATTACHMENT e%i:%i".as_ptr(), entity, tag);
        }
        let style = state.light_style.into();
        whole(part::LIGHT_STYLE, c" E_LIGHTSTYLE %i", style);
        Con_Print(c"\n".as_ptr());
    }
}

/// Remembers a frame that the client has read.
///
/// If there isn't enough space, everything else is forgotten, also `delta_frame` and
/// `frame_data`. If the entities are there, they turn into zeros before they are added, as in
/// C (see `KNOWN_BUGS.md`).
///
/// # Safety
///
/// `d` must be a history, `eye` have three readable numbers, and `entitydata` as many
/// readable states as `numentities` says, at most `MAX_STATES`. They may be in `frame_data`
/// or `delta_frame`, but not in the history.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_AddFrame_Client(
    d: *mut Database,
    eye: *const [f32; 3],
    framenum: c_int,
    numentities: c_int,
    entitydata: *const EntityState,
) {
    let count = raw::length(numentities);
    // SAFETY: the caller guarantees this. The history doesn't overlap with the frames, and
    // isn't borrowed while other functions use it.
    unsafe {
        let history = &raw mut (*d).history;
        (*history).set_eye(*eye);
        if !(*history).has_space(count) {
            EntityFrame_ClearDatabase(d);
        }
        let states = raw::slice(entitydata, count);
        let message = match (*history).add(framenum, states) {
            Ok(()) => return,
            Err(Disorder::Repeated) => {
                c"EntityFrame_AddFrame: tried to add out of sequence frame to database\n"
            }
            Err(Disorder::Older) => c"EntityFrame_AddFrame: out of sequence frames in database\n",
        };
        Con_Print(message.as_ptr());
    }
}

/// The client, while it reads a frame.
struct Client(Entities);

impl Listener for Client {
    fn found(&mut self, number: u16) {
        let entity = c_int::from(number);
        // SAFETY: only this thread uses the client. There is space for the entity, which is
        // marked after that. Nothing here uses the message or the history.
        unsafe {
            if *self.0.count <= entity {
                *self.0.count = entity + 1;
                if entity >= self.0.space {
                    CL_ExpandEntities(entity);
                    self.0 = Entities::get();
                }
            }
            *self.0.active.add(number.into()) = 1;
        }
    }

    fn updated(&mut self, state: &EntityState, parts: u32) {
        report(state, parts);
    }

    fn missing(&mut self, number: u16) {
        // SAFETY: a format with one whole number.
        unsafe {
            Con_Printf(
                c"EntityFrame_Read: REMOVE on unused entity %i\n".as_ptr(),
                c_int::from(number),
            );
        }
    }
}

/// Reads a frame of the protocols DP1 to DP3: all entities that the player sees, as changes
/// since an earlier frame.
///
/// # Safety
///
/// The client must be reading a message, and have entities. This leaves with `longjmp` if
/// there are too many entities.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_CL_ReadFrame() {
    // SAFETY: the caller guarantees this. The history belongs to the client. Its parts are
    // borrowed one by one, and not while C code uses them.
    unsafe {
        let mut client = Client(Entities::get());
        let place = client.0.history.cast::<*mut Database>();
        if (*place).is_null() {
            *place = EntityFrame_AllocDatabase(client.0.pool);
        }
        let d = *place;
        let old_number = read(|message| message.long());
        let number = read(|message| message.long());
        CL_NewFrameReceived(number);
        let eye = read(|message| [(); 3].map(|()| message.float()));

        let history = &mut (*d).history;
        let (old, new) = (&mut (*d).delta_frame, &mut (*d).frame_data);
        new.clear(eye, number);
        new.time = client.0.time;
        history.acknowledge(old_number);
        history.fetch(old_number, old);
        let protocol = Protocol(client.0.protocol);
        let result = read(|message| update::read_frame(message, protocol, old, new, &mut client));
        if result.is_err() {
            Host_Error(c"EntityFrame_Read: entity list too big".as_ptr());
        }
        let new = &raw const (*d).frame_data;
        let states = (&raw const (*new).states).cast();
        EntityFrame_AddFrame_Client(d, &raw const (*new).eye, number, (*new).count, states);

        let Client(client) = client;
        let count = raw::length(*client.count);
        client.active.write_bytes(0, count);
        let mut place = 1;
        // This is empty if the history was full. Entities that aren't in the frame keep their
        // state, although they aren't active (see `KNOWN_BUGS.md`).
        for state in (*new).states() {
            place = place.max(state.number.into());
            if place >= count {
                break;
            }
            let entity = client.entity(place);
            let current = &raw mut (*entity).current;
            // Assignments would copy it twice.
            current.copy_to_nonoverlapping(&raw mut (*entity).previous, 1);
            current.copy_from_nonoverlapping(state, 1);
            CL_MoveLerpEntityStates(entity);
            *client.active.add(place) = 1;
            place += 1;
        }
    }
}

/// The number of the last frame that the client has read, or -1.
///
/// # Safety
///
/// `d` must be a history.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_MostRecentlyRecievedFrameNum(d: *const Database) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { (*d).history.latest_number() }
}
