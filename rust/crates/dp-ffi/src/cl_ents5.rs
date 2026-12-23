//! Replaces `cl_ents5.c`; declared in `protocol.h`.

use core::ffi::{CStr, c_char, c_int};
use core::ptr::null_mut;

use dp_math::matrix::Matrix;
use dp_net::entity::{ACTIVE_NETWORK, EntityState, MAX_ENTITIES};
use dp_net::message::Protocol;
use dp_net::update5::{self, Damage, Skeletons, part};

use crate::client::{CL_ExpandEntities, CL_MoveLerpEntityStates, Entities, read};
use crate::engine::{self, Con_Print, Con_Printf};
use crate::message::Message;
use crate::model::Model;
use crate::raw;

/// Marks the number of an entity that is gone. On its own, it ends the list.
const GONE: u16 = 0x8000;
/// The names of `RENDER_` flags. C has some more, which don't fit in the byte that is sent.
const FLAGS: [(u8, &CStr); 6] = [
    (1, c" STEP"),
    (2, c" GLOWTRAIL"),
    (4, c" VIEWMODEL"),
    (8, c" EXTERIORMODEL"),
    (16, c" LOWPRECISION"),
    (32, c" COLORMAPPED"),
];

unsafe extern "C" {
    static mut cl_message: Message;
    fn Host_Error(format: *const c_char, ...) -> !;
    /// Remembers to tell the server that this frame has arrived.
    fn CL_NewFrameReceived(number: c_int);
    /// Null if there is none.
    fn CL_GetModelByIndex(index: c_int) -> *const Model;
}

/// The skeleton of an entity. There is an array of [`MAX_ENTITIES`] of these for the level,
/// all zeros at first, which only this module uses.
#[repr(C)]
#[derive(Debug)]
pub struct Skeleton {
    /// Has `count` bones, or is null.
    pub bones: *mut Matrix,
    count: usize,
}

/// The skeletons of the client, while it reads about one entity.
struct Bones<'a> {
    client: &'a Entities,
    entity: usize,
}

impl Skeletons for Bones<'_> {
    fn start(&mut self, model: i16, count: i32) -> Option<([usize; 2], &mut [Matrix])> {
        const FILE: &CStr = c"cl_ents5.rs";
        // SAFETY: only the thread of the client uses the skeletons and the level's memory,
        // and there is one for each entity.
        unsafe {
            let all = self.client.skeletons.cast::<*mut Skeleton>();
            if (*all).is_null() {
                let size = MAX_ENTITIES * size_of::<Skeleton>();
                *all = engine::allocate(self.client.pool, size, FILE, line!()).cast();
            }
            let model = CL_GetModelByIndex(model.into());
            if !model.is_null() && (*model).bone_count != count {
                return None;
            }
            let count = raw::length(count);
            let skeleton = &mut *(*all).add(self.entity);
            // C keeps memory that is too small if there is no model, or if the same model has
            // more bones than before (see `KNOWN_BUGS.md`).
            if skeleton.count != count {
                if !skeleton.bones.is_null() {
                    engine::free(skeleton.bones.cast(), FILE, line!());
                }
                skeleton.bones = if count == 0 {
                    null_mut()
                } else {
                    let size = count * size_of::<Matrix>();
                    engine::allocate(self.client.pool, size, FILE, line!()).cast()
                };
                skeleton.count = count;
            }
            let addresses = [model as usize, skeleton.bones as usize];
            Some((addresses, raw::slice_mut(skeleton.bones, count)))
        }
    }
}

/// Reads a frame of the protocols DP5 to DP8: which entities have changed, and how.
///
/// # Safety
///
/// The client must be reading a message, and have entities. This leaves with `longjmp` if
/// the message is damaged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame5_CL_ReadFrame() {
    // SAFETY: the caller guarantees this. Entities are used after there is space for them,
    // and there are no references when functions are called that could use them.
    unsafe {
        let mut client = Entities::get();
        CL_NewFrameReceived(read(|message| message.long()));
        if Protocol(client.protocol).has_moves_in_frames() {
            *client.move_sequence = read(|message| message.long()) as u32;
        }
        loop {
            let number = read(|message| message.short()) as u16;
            if number == GONE || cl_message.bad_read {
                break;
            }
            let place = usize::from(number & !GONE);
            let entity = place as c_int;
            if *client.count <= entity {
                *client.count = entity + 1;
                if entity >= client.space {
                    CL_ExpandEntities(entity);
                    client = Entities::get();
                }
            }

            let known = client.entity(place);
            (*known).previous = (*known).current;
            let state = &raw mut (*known).current;
            if number & GONE != 0 {
                *state = EntityState::DEFAULT;
            } else {
                let start = cl_message.position;
                let mut bones = Bones {
                    client: &client,
                    entity: place,
                };
                // This only calls C code that looks up models and allocates memory.
                let result =
                    read(|message| update5::read(message, &mut *state, client.now, &mut bones));
                match result {
                    Ok(parts) if engine::developer_networkentities.integer >= 2 => {
                        report(entity, cl_message.position - start, &*state, parts);
                    }
                    Ok(_) => {}
                    Err(damage) => refuse(damage),
                }
            }
            let is_active = (*state).active == ACTIVE_NETWORK;
            *client.active.add(place) = is_active.into();
            (*state).time = client.time;
            (*state).number = place as u16;
            if is_active {
                CL_MoveLerpEntityStates(known);
            }
            if engine::developer_networkentities.integer >= 2
                && (*state).active != (*known).previous.active
            {
                if is_active {
                    Con_Printf(c"entity #%i has become active\n".as_ptr(), entity);
                } else if (*known).previous.active != 0 {
                    Con_Printf(c"entity #%i has become inactive\n".as_ptr(), entity);
                }
            }
        }
    }
}

/// Leaves with an error.
fn refuse(damage: Damage) -> ! {
    // SAFETY: the format fits. There is nothing to clean up in the callers.
    unsafe {
        match damage {
            Damage::Bones => Host_Error(
                c"E5_COMPLEXANIMATION: model has different number of bones than network packet describes\n"
                    .as_ptr(),
            ),
            Damage::Animation(kind) => Host_Error(
                c"E5_COMPLEXANIMATION: Parse error - unknown type %i\n".as_ptr(),
                kind,
            ),
        }
    }
}

/// Prints an update, for `developer_networkentities 2`.
fn report(entity: c_int, size: c_int, state: &EntityState, parts: u32) {
    let has = |part: u32| parts & part != 0;
    let print = |text: &CStr| {
        // SAFETY: terminated.
        unsafe { Con_Print(text.as_ptr()) };
    };
    // SAFETY: for all of these, a format with as many whole numbers.
    let numbers = |format: &CStr, x: &[c_int]| unsafe {
        let format = format.as_ptr();
        match *x {
            [a] => Con_Printf(format, a),
            [a, b] => Con_Printf(format, a, b),
            [a, b, c, d, e, f] => Con_Printf(format, a, b, c, d, e, f),
            _ => unreachable!(),
        }
    };
    let one = |format: &CStr, x: f32| {
        // SAFETY: a format with one number.
        unsafe { Con_Printf(format.as_ptr(), f64::from(x)) };
    };
    let three = |format: &CStr, x: [f32; 3]| {
        let [a, b, c] = x.map(f64::from);
        // SAFETY: a format with three numbers.
        unsafe { Con_Printf(format.as_ptr(), a, b, c) };
    };
    let color = |x: [u8; 3]| x.map(|x| f32::from(x) / 32.0);

    numbers(c"ReadFields e%i (%i bytes)", &[entity, size]);
    if has(part::ORIGIN) {
        three(c" E5_ORIGIN %f %f %f", state.origin);
    }
    if has(part::ANGLES) {
        three(c" E5_ANGLES %f %f %f", state.angles);
    }
    if has(part::MODEL) {
        numbers(c" E5_MODEL %i", &[state.model.into()]);
    }
    if has(part::FRAME) {
        numbers(c" E5_FRAME %i", &[state.frame.into()]);
    }
    if has(part::SKIN) {
        numbers(c" E5_SKIN %i", &[state.skin.into()]);
    }
    if has(part::EFFECTS) {
        numbers(c" E5_EFFECTS %i", &[state.effects]);
    }
    if has(part::FLAGS) {
        numbers(c" E5_FLAGS %i (", &[state.flags.into()]);
        for (flag, name) in FLAGS {
            if state.flags & flag != 0 {
                print(name);
            }
        }
        print(c")");
    }
    if has(part::ALPHA) {
        one(c" E5_ALPHA %f", f32::from(state.alpha) / 255.0);
    }
    if has(part::SCALE) {
        one(c" E5_SCALE %f", f32::from(state.scale) / 16.0);
    }
    if has(part::COLORMAP) {
        numbers(c" E5_COLORMAP %i", &[state.colormap.into()]);
    }
    if has(part::ATTACHMENT) {
        let numbers_of = [state.tag_entity.into(), state.tag.into()];
        numbers(c" E5_ATTACHMENT e%i:%i", &numbers_of);
    }
    if has(part::LIGHT) {
        let [a, b, c, d] = state.light.map(c_int::from);
        let (style, flags) = (state.light_style.into(), state.light_flags.into());
        numbers(c" E5_LIGHT %i:%i:%i:%i %i:%i", &[a, b, c, d, style, flags]);
    }
    if has(part::GLOW) {
        let size = c_int::from(state.glow_size) * 4;
        numbers(c" E5_GLOW %i:%i", &[size, state.glow_color.into()]);
    }
    if has(part::COLOR_MOD) {
        three(c" E5_COLORMOD %f:%f:%f", color(state.color_mod));
    }
    if has(part::GLOW_MOD) {
        three(c" E5_GLOWMOD %f:%f:%f", color(state.glow_mod));
    }
    if has(part::ANIMATION) {
        print(c" E5_COMPLEXANIMATION");
    }
    if has(part::TRAIL) {
        numbers(c" E5_TRAILEFFECTNUM %i", &[state.trail.into()]);
    }
    print(c"\n");
}
