//! How the protocols DP1 to DP4 describe an entity: which bytes of its properties have
//! changed, and their new values.

use crate::entity::{ACTIVE_NETWORK, EntityState};
use crate::history::{Frame, Full};
use crate::message::{Protocol, Reader, from_byte_angle, from_short_angle};

/// `E_` flags: what an update has. Those with a number are for one of several coordinates, or
/// for the low and the high byte of something larger.
#[allow(
    missing_docs,
    reason = "named like in protocol.h, which describes them"
)]
pub mod part {
    pub const ORIGIN_1: u32 = 1 << 0;
    pub const ORIGIN_2: u32 = 1 << 1;
    pub const ORIGIN_3: u32 = 1 << 2;
    pub const ANGLE_1: u32 = 1 << 3;
    pub const ANGLE_2: u32 = 1 << 4;
    pub const ANGLE_3: u32 = 1 << 5;
    pub const MODEL_1: u32 = 1 << 6;
    /// There is a second byte of flags.
    pub const EXTEND_1: u32 = 1 << 7;
    pub const FRAME_1: u32 = 1 << 8;
    pub const EFFECTS_1: u32 = 1 << 9;
    pub const ALPHA: u32 = 1 << 10;
    pub const SCALE: u32 = 1 << 11;
    pub const COLORMAP: u32 = 1 << 12;
    pub const SKIN: u32 = 1 << 13;
    pub const FLAGS: u32 = 1 << 14;
    /// There is a third byte of flags.
    pub const EXTEND_2: u32 = 1 << 15;
    pub const FRAME_2: u32 = 1 << 16;
    pub const MODEL_2: u32 = 1 << 17;
    pub const EFFECTS_2: u32 = 1 << 18;
    pub const GLOW_SIZE: u32 = 1 << 19;
    pub const GLOW_COLOR: u32 = 1 << 20;
    pub const LIGHT: u32 = 1 << 21;
    pub const LIGHT_FLAGS: u32 = 1 << 22;
    /// There is a fourth byte of flags.
    pub const EXTEND_3: u32 = 1 << 23;
    pub const ATTACHMENT: u32 = 1 << 27;
    pub const LIGHT_STYLE: u32 = 1 << 28;
}

/// `RENDER_LOWPRECISION`: positions have no fraction.
const LOW_PRECISION: u8 = 16;
/// Marks the number of an entity that is gone.
const GONE: u16 = 0x8000;
/// Ends the list of entities.
const END: u16 = 0xffff;

/// Reads which parts an update has.
pub fn read_parts(message: &mut Reader) -> u32 {
    let mut parts = message.byte();
    for (extend, shift) in [
        (part::EXTEND_1, 8),
        (part::EXTEND_2, 16),
        (part::EXTEND_3, 24),
    ] {
        if parts as u32 & extend == 0 {
            break;
        }
        parts |= message.byte() << shift;
    }
    parts as u32
}

/// Reads these parts of an entity. It keeps the others.
pub fn read(message: &mut Reader, state: &mut EntityState, parts: u32, protocol: Protocol) {
    let has = |part: u32| parts & part != 0;
    let is_dp2 = protocol == Protocol::DARKPLACES2;

    if has(part::FLAGS) && !is_dp2 {
        state.flags = message.byte() as u8;
    }
    let is_whole = is_dp2 || state.flags & LOW_PRECISION != 0;
    for (i, x) in state.origin.iter_mut().enumerate() {
        if has(part::ORIGIN_1 << i) {
            *x = if is_whole {
                message.short().into()
            } else {
                message.float()
            };
        }
    }
    // With DP2, these are still the old flags, but it always has bytes.
    let is_short = matches!(protocol, Protocol::DARKPLACES5 | Protocol::DARKPLACES6)
        && state.flags & LOW_PRECISION == 0;
    for (i, angle) in state.angles.iter_mut().enumerate() {
        if has(part::ANGLE_1 << i) {
            *angle = if is_short {
                from_short_angle(message.short())
            } else {
                from_byte_angle(message.byte() as i8)
            };
        }
    }

    let mut bytes = |old: i32, low: u32, high: u32| {
        let mut x = old;
        if has(low) {
            x = x & 0xff00 | message.byte();
        }
        if has(high) {
            x = x & 0xff | message.byte() << 8;
        }
        x
    };
    state.model = bytes(state.model.into(), part::MODEL_1, part::MODEL_2) as u16;
    state.frame = bytes(state.frame.into(), part::FRAME_1, part::FRAME_2) as u16;
    state.effects = bytes(state.effects, part::EFFECTS_1, part::EFFECTS_2);

    for (part, x) in [
        (part::COLORMAP, &mut state.colormap),
        (part::SKIN, &mut state.skin),
        (part::ALPHA, &mut state.alpha),
        (part::SCALE, &mut state.scale),
        (part::GLOW_SIZE, &mut state.glow_size),
        (part::GLOW_COLOR, &mut state.glow_color),
    ] {
        if has(part) {
            *x = message.byte() as u8;
        }
    }
    if has(part::FLAGS) && is_dp2 {
        state.flags = message.byte() as u8;
    }
    if has(part::ATTACHMENT) {
        state.tag_entity = message.short() as u16;
        state.tag = message.byte() as u8;
    }
    if has(part::LIGHT) {
        state.light = [(); 4].map(|()| message.short() as u16);
    }
    if has(part::LIGHT_STYLE) {
        state.light_style = message.byte() as u8;
    }
    if has(part::LIGHT_FLAGS) {
        state.light_flags = message.byte() as u8;
    }
}

/// Is told what a frame has.
pub trait Listener {
    /// There is an update for an entity, which is read next.
    fn found(&mut self, number: u16);
    /// These parts of an entity were read.
    fn updated(&mut self, state: &EntityState, parts: u32);
    /// An entity is said to be gone that wasn't there.
    fn missing(&mut self, number: u16);
}

/// Reads the entities of a frame, as changes since an old one. `new` has to be empty.
///
/// # Errors
///
/// When there are too many.
pub fn read_frame(
    message: &mut Reader,
    protocol: Protocol,
    old: &Frame,
    new: &mut Frame,
    listener: &mut impl Listener,
) -> Result<(), Full> {
    let time = new.time;
    let mut old = old.states();
    loop {
        let number = message.short() as u16;
        if number == END || message.bad {
            break;
        }
        let (number, is_gone) = (number & !GONE, number & GONE != 0);

        // Those in between haven't changed.
        let count = old.iter().take_while(|old| old.number < number).count();
        let (unchanged, rest) = old.split_at(count);
        new.extend(unchanged)?;
        old = rest;
        let known = old.split_first().filter(|(old, _)| old.number == number);
        if is_gone {
            match known {
                Some((_, rest)) => old = rest,
                None => listener.missing(number),
            }
            continue;
        }
        let state = if let Some((state, rest)) = known {
            old = rest;
            new.push(state)?
        } else {
            new.push(&EntityState::DEFAULT)?
        };
        listener.found(number);
        state.active = ACTIVE_NETWORK;
        state.time = time;
        state.number = number;
        let parts = read_parts(message);
        read(message, state, parts, protocol);
        listener.updated(state, parts);
    }
    new.extend(old)
}
