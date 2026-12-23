//! How Quake's own protocol and its relatives describe an entity: what is different
//! from its baseline, which the client got when it joined.

use crate::entity::EntityState;
use crate::message::{Coordinates, Protocol, byte_angle, eighths, short_angle, whole};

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

#[cfg(test)]
mod tests {
    use super::*;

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
