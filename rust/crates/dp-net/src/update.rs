//! How the protocols DP1 to DP4 describe an entity: which bytes of its properties have
//! changed, and their new values.

use crate::entity::{ACTIVE_NETWORK, EntityState};
use crate::history::{Frame, Full};
use crate::message::{
    Protocol, Reader, byte_angle, from_byte_angle, from_short_angle, short_angle, whole,
};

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

/// The part of 256 that the C code compares, to see whether an angle has changed. It cuts off
/// the fraction, unlike [`byte_angle`](crate::message::byte_angle). Large numbers give 0, as
/// on x86.
fn compared_angle(degrees: f32) -> u8 {
    let x = degrees * (256.0 / 360.0);
    if x.abs() < 2_147_483_648.0 {
        x as i32 as u8
    } else {
        0
    }
}

/// Which parts of an entity are different, with the flags that extend them.
#[inline]
pub fn changes(old: &EntityState, new: &EntityState) -> u32 {
    let old = if old.active == ACTIVE_NETWORK {
        old
    } else {
        &EntityState::DEFAULT
    };
    let mut parts = 0;
    let mut set = |part: u32, is_different: bool| parts |= if is_different { part } else { 0 };
    for i in 0..3 {
        let distance = (new.origin[i] - old.origin[i]).abs();
        set(part::ORIGIN_1 << i, distance > 1.0 / 256.0);
        let [new, old] = [new.angles[i], old.angles[i]];
        // Most angles are exactly the same.
        let is_different =
            new.to_bits() != old.to_bits() && compared_angle(new) != compared_angle(old);
        set(part::ANGLE_1 << i, is_different);
    }
    let model = new.model ^ old.model;
    set(part::MODEL_1, model & 0xff != 0);
    set(part::MODEL_2, model & 0xff00 != 0);
    let frame = new.frame ^ old.frame;
    set(part::FRAME_1, frame & 0xff != 0);
    set(part::FRAME_2, frame & 0xff00 != 0);
    let effects = new.effects ^ old.effects;
    set(part::EFFECTS_1, effects & 0xff != 0);
    set(part::EFFECTS_2, effects & 0xff00 != 0);
    set(part::COLORMAP, new.colormap != old.colormap);
    set(part::SKIN, new.skin != old.skin);
    set(part::ALPHA, new.alpha != old.alpha);
    set(part::SCALE, new.scale != old.scale);
    set(part::GLOW_SIZE, new.glow_size != old.glow_size);
    set(part::GLOW_COLOR, new.glow_color != old.glow_color);
    set(part::FLAGS, new.flags != old.flags);
    let attachment = (new.tag, new.tag_entity) != (old.tag, old.tag_entity);
    set(part::ATTACHMENT, attachment);
    set(part::LIGHT, new.light != old.light);
    set(part::LIGHT_STYLE, new.light_style != old.light_style);
    set(part::LIGHT_FLAGS, new.light_flags != old.light_flags);

    // Each of these flags needs the byte in front of it, too.
    for (shift, extend) in [
        (24, part::EXTEND_3),
        (16, part::EXTEND_2),
        (8, part::EXTEND_1),
    ] {
        if parts >> shift != 0 {
            parts |= extend;
        }
    }
    parts
}

/// The most bytes that an update can have, rounded up.
const SIZE: usize = 64;

/// The message about one entity.
#[derive(Clone, Copy, Debug)]
pub struct Update {
    bytes: [u8; SIZE],
    length: usize,
    /// One bit for each byte that a number starts with.
    starts: u64,
    /// Which parts it has.
    pub parts: u32,
}

impl Update {
    const EMPTY: Self = Self {
        bytes: [0; SIZE],
        length: 0,
        starts: 0,
        parts: 0,
    };

    /// Describes an entity by what has changed since an old state, or says that it is gone.
    /// None if there is nothing to tell.
    #[must_use]
    #[inline]
    pub fn new(state: &EntityState, old: &EntityState, protocol: Protocol) -> Option<Self> {
        if state.active != ACTIVE_NETWORK {
            return (old.active == ACTIVE_NETWORK).then(|| Self::gone(state.number));
        }
        let parts = changes(old, state);
        if parts == 0 {
            return None;
        }
        let mut update = Self {
            parts,
            ..Self::EMPTY
        };
        update.push(state.number.to_le_bytes());
        update.push_parts();
        update.push_state(state, protocol);
        Some(update)
    }

    /// Says that an entity is gone.
    #[must_use]
    pub fn gone(number: u16) -> Self {
        let mut update = Self::EMPTY;
        update.push((number | GONE).to_le_bytes());
        update
    }

    /// What is sent.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    /// The same, but each number on its own. A message that gets full starts again with the
    /// number that doesn't fit.
    pub fn numbers(&self) -> impl Iterator<Item = &[u8]> {
        let mut rest = self.bytes();
        let mut starts = self.starts;
        core::iter::from_fn(move || {
            if rest.is_empty() {
                return None;
            }
            // Where the next one starts, if there is any.
            let length = (starts >> 1).trailing_zeros() as usize + 1;
            let (number, others) = rest.split_at(length.min(rest.len()));
            rest = others;
            starts = starts.checked_shr(length as u32).unwrap_or(0);
            Some(number)
        })
    }

    fn push<const N: usize>(&mut self, bytes: [u8; N]) {
        self.bytes[self.length..self.length + N].copy_from_slice(&bytes);
        self.starts |= 1 << self.length;
        self.length += N;
    }

    fn push_if(&mut self, wanted: bool, byte: u8) {
        if wanted {
            self.push([byte]);
        }
    }

    fn push_parts(&mut self) {
        let bytes = self.parts.to_le_bytes();
        let extends = [part::EXTEND_1, part::EXTEND_2, part::EXTEND_3];
        self.push([bytes[0]]);
        for (byte, extend) in bytes.into_iter().skip(1).zip(extends) {
            if self.parts & extend == 0 {
                break;
            }
            self.push([byte]);
        }
    }

    fn push_state(&mut self, state: &EntityState, protocol: Protocol) {
        let parts = self.parts;
        let has = |part: u32| parts & part != 0;
        let is_dp2 = protocol == Protocol::DARKPLACES2;
        let is_low = state.flags & LOW_PRECISION != 0;

        // The other fields depend on these.
        self.push_if(has(part::FLAGS) && !is_dp2, state.flags);
        for (i, x) in state.origin.into_iter().enumerate() {
            if has(part::ORIGIN_1 << i) {
                if is_dp2 || is_low {
                    self.push(whole(x).to_le_bytes());
                } else {
                    self.push(x.to_le_bytes());
                }
            }
        }
        // Clients of these protocols always read one byte (see `KNOWN_BUGS.md`).
        let is_old = (Protocol::DARKPLACES4..=Protocol::DARKPLACES1).contains(&protocol);
        for (i, angle) in state.angles.into_iter().enumerate() {
            if has(part::ANGLE_1 << i) {
                if is_old && is_low {
                    self.push([byte_angle(angle)]);
                } else {
                    self.push(short_angle(angle).to_le_bytes());
                }
            }
        }
        let [model, frame] = [state.model, state.frame].map(u16::to_le_bytes);
        let effects = state.effects.to_le_bytes();
        self.push_if(has(part::MODEL_1), model[0]);
        self.push_if(has(part::MODEL_2), model[1]);
        self.push_if(has(part::FRAME_1), frame[0]);
        self.push_if(has(part::FRAME_2), frame[1]);
        self.push_if(has(part::EFFECTS_1), effects[0]);
        self.push_if(has(part::EFFECTS_2), effects[1]);
        self.push_if(has(part::COLORMAP), state.colormap);
        self.push_if(has(part::SKIN), state.skin);
        self.push_if(has(part::ALPHA), state.alpha);
        self.push_if(has(part::SCALE), state.scale);
        self.push_if(has(part::GLOW_SIZE), state.glow_size);
        self.push_if(has(part::GLOW_COLOR), state.glow_color);
        self.push_if(has(part::FLAGS) && is_dp2, state.flags);
        if has(part::ATTACHMENT) {
            self.push(state.tag_entity.to_le_bytes());
            self.push([state.tag]);
        }
        if has(part::LIGHT) {
            for x in state.light {
                self.push(x.to_le_bytes());
            }
        }
        self.push_if(has(part::LIGHT_STYLE), state.light_style);
        self.push_if(has(part::LIGHT_FLAGS), state.light_flags);
    }
}

/// The server, while it sends the entities of a frame.
pub trait Sender {
    /// An entity that the client sees, by ascending number.
    fn visible(&self, place: usize) -> Option<&EntityState>;
    /// An entity in the old frame, in the same way.
    fn old(&self, place: usize) -> Option<&EntityState>;
    /// Whether an entity is sent in another way.
    fn is_shared(&self, number: u16) -> bool;
    /// Sends what has changed about an entity.
    fn update(&mut self, number: u16, update: &Update);
    /// Tells that an entity isn't visible any more.
    fn remove(&mut self, number: u16);
}

/// Sends the entities of a frame, as changes since an old one, without the end of the list.
pub fn write_frame(sender: &mut impl Sender, protocol: Protocol) {
    let mut next_old = 0;
    for place in 0.. {
        let Some(number) = sender.visible(place).map(|state| state.number) else {
            break;
        };
        if sender.is_shared(number) {
            continue;
        }
        remove_before(sender, &mut next_old, number.into());
        let known = sender.old(next_old).filter(|old| old.number == number);
        next_old += usize::from(known.is_some());
        let old = known.unwrap_or(&EntityState::DEFAULT);
        let update = sender
            .visible(place)
            .and_then(|state| Update::new(state, old, protocol));
        if let Some(update) = update {
            sender.update(number, &update);
        }
    }
    remove_before(sender, &mut next_old, u32::MAX);
}

/// Tells that the next entities of the old frame are gone, up to a number.
fn remove_before(sender: &mut impl Sender, next_old: &mut usize, end: u32) {
    while let Some(number) = sender.old(*next_old).map(|old| old.number) {
        if u32::from(number) >= end {
            break;
        }
        sender.remove(number);
        *next_old += 1;
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_the_parts_of_an_update() {
        let state = EntityState {
            number: 0x102,
            active: ACTIVE_NETWORK,
            origin: [1.0, 0.0, 0.0],
            light_flags: 7,
            ..EntityState::DEFAULT
        };
        let old = EntityState::DEFAULT;
        let update = Update::new(&state, &old, Protocol::DARKPLACES3).unwrap();
        let numbers: Vec<_> = update.numbers().collect();
        let expected: [&[u8]; 6] = [&[2, 1], &[0x81], &[0x80], &[0x40], &[0, 0, 128, 63], &[7]];
        assert_eq!(numbers, expected);
        assert_eq!(numbers.concat(), update.bytes());
        assert!(Update::new(&state, &state, Protocol::DARKPLACES3).is_none());

        let gone = Update::gone(5);
        assert_eq!(gone.numbers().collect::<Vec<_>>(), [[5, 0x80]]);
    }

    #[test]
    fn whole_turns_are_not_a_change() {
        for degrees in [-90.0, -22.5, 45.0, 359.0] {
            assert_eq!(compared_angle(degrees), compared_angle(degrees + 1_440.0));
        }
        assert_eq!([-1.5, -1.0, 2.0].map(compared_angle), [255, 0, 1]);
        assert_eq!([1e10, -1e10, f32::NAN].map(compared_angle), [0; 3]);
    }
}
