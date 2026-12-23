//! How Quake's own protocol and its relatives describe an entity: what is different
//! from its baseline, which the client got when it joined.

use crate::entity::{ACTIVE_NETWORK, EntityState};
use crate::message::{Coordinates, Protocol, Reader, byte_angle, eighths, short_angle, whole};

/// The most bytes that an update can have.
const SIZE: usize = 64;

/// `U_` flags: which parts an update has.
mod part {
    /// There is a second byte of flags.
    pub const MORE: i32 = 1 << 0;
    pub const ORIGIN: [i32; 3] = [1 << 1, 1 << 2, 1 << 3];
    pub const ANGLES: [i32; 3] = [1 << 8, 1 << 4, 1 << 9];
    pub const STEP: i32 = 1 << 5;
    pub const FRAME: i32 = 1 << 6;
    /// Always set, unlike in the numbers of other messages.
    pub const SIGNAL: i32 = 1 << 7;
    pub const MODEL: i32 = 1 << 10;
    pub const COLORMAP: i32 = 1 << 11;
    pub const SKIN: i32 = 1 << 12;
    pub const EFFECTS: i32 = 1 << 13;
    /// The entity's number has two bytes.
    pub const LONG_NUMBER: i32 = 1 << 14;
    /// There is a third byte of flags, but in the protocol of the Nehahra movie, a
    /// transparency.
    pub const EXTEND_1: i32 = 1 << 15;
    /// It describes what has changed since the last update, not since the baseline. Our
    /// server doesn't send this.
    pub const DELTA: i32 = 1 << 16;
    pub const ALPHA: i32 = 1 << 17;
    pub const SCALE: i32 = 1 << 18;
    pub const EFFECTS_2: i32 = 1 << 19;
    pub const GLOW_SIZE: i32 = 1 << 20;
    pub const GLOW_COLOR: i32 = 1 << 21;
    pub const COLOR_MOD: i32 = 1 << 22;
    /// There is a fourth byte of flags.
    pub const EXTEND_2: i32 = 1 << 23;
    pub const GLOW_TRAIL: i32 = 1 << 24;
    pub const VIEW_MODEL: i32 = 1 << 25;
    pub const FRAME_2: i32 = 1 << 26;
    pub const MODEL_2: i32 = 1 << 27;
    pub const EXTERIOR_MODEL: i32 = 1 << 28;
}

/// `RENDER_` flags of an entity, and the part for each.
const RENDER: [(u8, i32); 4] = [
    (1, part::STEP),
    (2, part::GLOW_TRAIL),
    (4, part::VIEW_MODEL),
    (8, part::EXTERIOR_MODEL),
];

/// `EF_FULLBRIGHT`
const FULL_BRIGHT: i32 = 512;

/// The message about one entity.
#[derive(Clone, Copy, Debug)]
pub struct Update {
    bytes: [u8; SIZE],
    length: usize,
    /// Which parts it has.
    pub flags: i32,
}

/// Whether a model's number is sent in 16 bits at once.
fn has_long_models(protocol: Protocol) -> bool {
    [
        Protocol::NEHAHRABJP,
        Protocol::NEHAHRABJP2,
        Protocol::NEHAHRABJP3,
    ]
    .contains(&protocol)
}

/// The parts that an update needs.
fn parts(state: &EntityState, baseline: &EntityState, protocol: Protocol) -> i32 {
    let mut flags = 0;
    let mut set = |part: i32, wanted: bool| flags |= if wanted { part } else { 0 };
    set(part::LONG_NUMBER, state.number >= 256);
    for (flag, part) in RENDER {
        set(part, state.flags & flag != 0);
    }
    for i in 0..3 {
        set(part::ORIGIN[i], baseline.origin[i] != state.origin[i]);
        set(part::ANGLES[i], baseline.angles[i] != state.angles[i]);
    }
    set(part::COLORMAP, baseline.colormap != state.colormap);
    set(part::SKIN, baseline.skin != state.skin);
    // The upper bytes are left out if they are 0, even if they aren't in the baseline (see
    // `KNOWN_BUGS.md`).
    let frame = baseline.frame != state.frame;
    set(part::FRAME, frame);
    set(part::FRAME_2, frame && state.frame & 0xff00 != 0);
    let effects = baseline.effects != state.effects;
    set(part::EFFECTS, effects);
    set(part::EFFECTS_2, effects && state.effects & 0xff00 != 0);
    let model = baseline.model != state.model;
    let upper = state.model & 0xff00 != 0 && !has_long_models(protocol);
    set(part::MODEL, model);
    set(part::MODEL_2, model && upper);
    set(part::ALPHA, baseline.alpha != state.alpha);
    set(part::SCALE, baseline.scale != state.scale);
    set(part::GLOW_SIZE, baseline.glow_size != state.glow_size);
    set(part::GLOW_COLOR, baseline.glow_color != state.glow_color);
    set(part::COLOR_MOD, baseline.color_mod != state.color_mod);

    // Quake itself only knows the first two bytes.
    let movie = protocol == Protocol::NEHAHRAMOVIE;
    if movie || protocol == Protocol::QUAKE {
        flags &= 0x7fff;
    }
    if movie && (state.alpha != 255 || state.effects & FULL_BRIGHT != 0) {
        flags |= part::EXTEND_1;
    }
    for (limit, part) in [
        (1 << 24, part::EXTEND_2),
        (1 << 16, part::EXTEND_1),
        (1 << 8, part::MORE),
    ] {
        if flags >= limit {
            flags |= part;
        }
    }
    flags | part::SIGNAL
}

/// A tint in one byte: 3 bits for red, 3 for green and 2 for blue.
fn pack_color(color: [u8; 3]) -> u8 {
    let part = |i: usize, most: f32| (f32::from(color[i]) * (most / 32.0)).min(most) as u8;
    (part(0, 7.0) << 5) | (part(1, 7.0) << 2) | part(2, 3.0)
}

impl Update {
    /// Describes an entity by what is different from its baseline.
    #[must_use]
    pub fn new(state: &EntityState, baseline: &EntityState, protocol: Protocol) -> Self {
        let flags = parts(state, baseline, protocol);
        let mut update = Self {
            bytes: [0; SIZE],
            length: 0,
            flags,
        };
        let has = |part: i32| flags & part != 0;
        let movie = protocol == Protocol::NEHAHRAMOVIE;

        let [first, second, third, fourth] = flags.to_le_bytes();
        update.push([first]);
        update.push_if(has(part::MORE), second);
        update.push_if(has(part::EXTEND_1) && !movie, third);
        update.push_if(has(part::EXTEND_2) && !movie, fourth);

        let [number, upper_number] = state.number.to_le_bytes();
        update.push([number]);
        update.push_if(has(part::LONG_NUMBER), upper_number);

        let [model, upper_model] = state.model.to_le_bytes();
        update.push_if(has(part::MODEL), model);
        update.push_if(has(part::MODEL) && has_long_models(protocol), upper_model);
        let [frame, upper_frame] = state.frame.to_le_bytes();
        update.push_if(has(part::FRAME), frame);
        update.push_if(has(part::COLORMAP), state.colormap);
        update.push_if(has(part::SKIN), state.skin);
        let [effects, upper_effects, ..] = state.effects.to_le_bytes();
        update.push_if(has(part::EFFECTS), effects);
        for i in 0..3 {
            if has(part::ORIGIN[i]) {
                update.push_coordinate(state.origin[i], protocol);
            }
            if has(part::ANGLES[i]) {
                update.push_angle(state.angles[i], protocol);
            }
        }

        update.push_if(has(part::ALPHA), state.alpha);
        update.push_if(has(part::SCALE), state.scale);
        update.push_if(has(part::EFFECTS_2), upper_effects);
        update.push_if(has(part::GLOW_SIZE), state.glow_size);
        update.push_if(has(part::GLOW_COLOR), state.glow_color);
        update.push_if(has(part::COLOR_MOD), pack_color(state.color_mod));
        update.push_if(has(part::FRAME_2), upper_frame);
        update.push_if(has(part::MODEL_2), upper_model);

        if movie && has(part::EXTEND_1) {
            // A version, the transparency, and in version 2 whether it ignores the light.
            let bright = state.effects & FULL_BRIGHT != 0;
            let alpha = if state.alpha == 255 {
                1.0
            } else {
                f32::from(state.alpha) * (1.0 / 255.0)
            };
            update.push(if bright { 2.0_f32 } else { 1.0 }.to_le_bytes());
            update.push(alpha.to_le_bytes());
            if bright {
                update.push(1.0_f32.to_le_bytes());
            }
        }
        update
    }

    /// What is sent.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    fn push<const N: usize>(&mut self, bytes: [u8; N]) {
        self.bytes[self.length..self.length + N].copy_from_slice(&bytes);
        self.length += N;
    }

    fn push_if(&mut self, wanted: bool, byte: u8) {
        if wanted {
            self.push([byte]);
        }
    }

    fn push_coordinate(&mut self, x: f32, protocol: Protocol) {
        match protocol.coordinates() {
            Coordinates::Eighths => self.push(eighths(x).to_le_bytes()),
            Coordinates::Whole => self.push(whole(x).to_le_bytes()),
            Coordinates::Float => self.push(x.to_le_bytes()),
        }
    }

    fn push_angle(&mut self, degrees: f32, protocol: Protocol) {
        if protocol.has_byte_angles() {
            self.push([byte_angle(degrees)]);
        } else {
            self.push(short_angle(degrees).to_le_bytes());
        }
    }
}

/// The start of an update that a client gets.
#[derive(Clone, Copy, Debug)]
pub struct Header {
    /// The entity, which may not be a valid number.
    pub number: i32,
    flags: i32,
    protocol: Protocol,
}

impl Header {
    /// Reads which entity an update is about. `flags` are the first ones, which the
    /// engine has already read.
    pub fn read(message: &mut Reader, flags: i32, protocol: Protocol) -> Self {
        let mut flags = flags;
        if flags & part::MORE != 0 {
            flags |= message.byte() << 8;
        }
        if flags & part::EXTEND_1 != 0 && protocol != Protocol::NEHAHRAMOVIE {
            flags |= message.byte() << 16;
            if flags & part::EXTEND_2 != 0 {
                flags |= message.byte() << 24;
            }
        }
        let number = if flags & part::LONG_NUMBER != 0 {
            i32::from(message.short() as u16)
        } else {
            message.byte()
        };
        Self {
            number,
            flags,
            protocol,
        }
    }

    /// Whether the update builds on the last one instead of the baseline.
    pub fn is_delta(&self) -> bool {
        self.flags & part::DELTA != 0
    }

    /// Reads the rest of the update. `old` is what it builds on.
    pub fn read_state(&self, message: &mut Reader, old: &EntityState, time: f64) -> EntityState {
        let protocol = self.protocol;
        let has = |part: i32| self.flags & part != 0;
        let mut state = *old;
        if !self.is_delta() {
            state.active = ACTIVE_NETWORK;
        }
        state.number = self.number as u16;
        state.time = time;
        state.flags = 0;
        for (flag, part) in RENDER {
            if has(part) {
                state.flags |= flag;
            }
        }

        if has(part::MODEL) {
            state.model = if has_long_models(protocol) {
                message.short() as u16
            } else {
                state.model & 0xff00 | message.byte() as u16
            };
        }
        if has(part::FRAME) {
            state.frame = state.frame & 0xff00 | message.byte() as u16;
        }
        if has(part::COLORMAP) {
            state.colormap = message.byte() as u8;
        }
        if has(part::SKIN) {
            state.skin = message.byte() as u8;
        }
        if has(part::EFFECTS) {
            state.effects = state.effects & 0xff00 | message.byte();
        }
        for i in 0..3 {
            if has(part::ORIGIN[i]) {
                state.origin[i] = message.coordinate(protocol);
            }
            if has(part::ANGLES[i]) {
                state.angles[i] = message.angle(protocol);
            }
        }

        if has(part::ALPHA) {
            state.alpha = message.byte() as u8;
        }
        if has(part::SCALE) {
            state.scale = message.byte() as u8;
        }
        if has(part::EFFECTS_2) {
            state.effects = state.effects & 0xff | message.byte() << 8;
        }
        if has(part::GLOW_SIZE) {
            state.glow_size = message.byte() as u8;
        }
        if has(part::GLOW_COLOR) {
            state.glow_color = message.byte() as u8;
        }
        if has(part::COLOR_MOD) {
            state.color_mod = unpack_color(message.byte() as u8);
        }
        if has(part::FRAME_2) {
            state.frame = state.frame & 0xff | (message.byte() << 8) as u16;
        }
        if has(part::MODEL_2) {
            state.model = state.model & 0xff | (message.byte() << 8) as u16;
        }

        if protocol == Protocol::NEHAHRAMOVIE && has(part::EXTEND_1) {
            // A version, the transparency, and in version 2 whether it ignores the light.
            let version = integer(message.float());
            let alpha = integer(message.float() * 255.0);
            if version == 2 && integer(message.float()) != 0 {
                state.effects |= FULL_BRIGHT;
            }
            state.alpha = match alpha {
                ..0 => 0,
                // The movie uses 0 for normal entities.
                0 | 255.. => 255,
                _ => alpha as u8,
            };
        }
        state
    }
}

/// Without the fraction. The smallest number if it doesn't fit, as in C on x86.
fn integer(x: f32) -> i32 {
    if (-2_147_483_648.0..2_147_483_648.0).contains(&x) {
        x as i32
    } else {
        i32::MIN
    }
}

/// The opposite of [`pack_color`].
fn unpack_color(color: u8) -> [u8; 3] {
    let part = |bits: u8, most: f32| (f32::from(bits) * (32.0 / most)) as u8;
    [
        part(color >> 5, 7.0),
        part(color >> 2 & 7, 7.0),
        part(color & 3, 3.0),
    ]
}

/// Finds the entities that weren't in the last message, and calls `forget` for them.
/// `known` tells which ones came with Quake's protocols, up to `last`. `is_new` tells
/// which ones the message had.
pub fn forget_missing(
    known: &mut [u8],
    last: &mut i32,
    is_new: impl Fn(usize) -> bool,
    mut forget: impl FnMut(usize),
) {
    let count = match usize::try_from(*last) {
        Ok(0) | Err(_) => return,
        Ok(last) => last + 1,
    };
    *last = 0;
    for (entity, known) in known.iter_mut().enumerate().take(count) {
        if *known == 0 {
            continue;
        }
        if is_new(entity) {
            *known = 1;
            *last = entity as i32;
        } else {
            *known = 0;
            forget(entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8], old: &EntityState, protocol: Protocol) -> (EntityState, bool) {
        let mut message = Reader {
            bytes,
            position: 1,
            bad: false,
        };
        let header = Header::read(&mut message, (bytes[0] & 127).into(), protocol);
        let state = header.read_state(&mut message, old, 0.0);
        (state, message.bad || message.position != bytes.len())
    }

    #[test]
    fn a_client_reads_what_was_written() {
        let state = EntityState {
            active: ACTIVE_NETWORK,
            origin: [100.125, -7.0, 0.0],
            angles: [90.0, -45.0, 0.0],
            effects: 0x1234,
            number: 300,
            model: 700,
            frame: 256,
            alpha: 100,
            flags: 9,
            color_mod: [32, 0, 32],
            ..EntityState::DEFAULT
        };
        for protocol in [Protocol::QUAKEDP, Protocol::NEHAHRABJP3] {
            let update = Update::new(&state, &EntityState::DEFAULT, protocol);
            let result = read(update.bytes(), &EntityState::DEFAULT, protocol);
            assert_eq!(result, (state, false));
        }
    }

    #[test]
    fn the_movie_has_its_own_transparency() {
        let mut state = EntityState::DEFAULT;
        for (alpha, seen) in [(255, 255), (77, 77), (0, 255)] {
            state.alpha = alpha;
            state.effects = FULL_BRIGHT;
            let movie = Protocol::NEHAHRAMOVIE;
            let update = Update::new(&state, &EntityState::DEFAULT, movie);
            let (result, bad) = read(update.bytes(), &EntityState::DEFAULT, movie);
            assert_eq!(
                (result.alpha, result.effects, bad),
                (seen, FULL_BRIGHT, false)
            );
        }
    }

    #[test]
    fn missing_entities_are_forgotten() {
        let mut known = [0, 1, 1, 0, 1, 1];
        let mut last = 4;
        let mut forgotten = Vec::new();
        forget_missing(&mut known, &mut last, |i| i == 2, |i| forgotten.push(i));
        assert_eq!((known, last), ([0, 0, 1, 0, 0, 1], 2));
        assert_eq!(forgotten, [1, 4]);
    }

    #[test]
    fn an_unchanged_entity_takes_two_bytes() {
        let state = EntityState {
            number: 7,
            ..EntityState::DEFAULT
        };
        let update = Update::new(&state, &EntityState::DEFAULT, Protocol::QUAKE);
        assert_eq!(update.bytes(), [0x80, 7]);
    }

    #[test]
    fn the_longest_update_fits() {
        let state = EntityState {
            origin: [1.0; 3],
            angles: [1.0; 3],
            effects: -1,
            number: 300,
            model: 300,
            frame: 300,
            colormap: 1,
            skin: 1,
            alpha: 1,
            scale: 1,
            glow_size: 1,
            glow_color: 1,
            flags: 255,
            color_mod: [255; 3],
            ..EntityState::DEFAULT
        };
        for protocol in 0..20 {
            let update = Update::new(&state, &EntityState::DEFAULT, Protocol(protocol));
            assert!(update.bytes().len() <= 40);
        }
    }
}
