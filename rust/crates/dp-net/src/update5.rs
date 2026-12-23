//! How the protocols DP5 to DP8 describe an entity: what has changed since the last
//! update, which is remembered as one bit for each group of properties.

use dp_math::matrix::Matrix;

use crate::entity::{ACTIVE_NETWORK, EntityState};
use crate::message::{byte_angle, eighths, short_angle};

/// `E5_` flags: what an update has.
pub mod part {
    /// Everything that differs from the default state. For an entity that is gone, that.
    pub const EVERYTHING: u32 = 1 << 0;
    pub(super) const ORIGIN: u32 = 1 << 1;
    pub(super) const ANGLES: u32 = 1 << 2;
    pub(super) const MODEL: u32 = 1 << 3;
    pub(super) const FRAME: u32 = 1 << 4;
    pub(super) const SKIN: u32 = 1 << 5;
    pub(super) const EFFECTS: u32 = 1 << 6;
    /// There is a second byte of flags.
    pub(super) const EXTEND_1: u32 = 1 << 7;
    pub(super) const FLAGS: u32 = 1 << 8;
    pub(super) const ALPHA: u32 = 1 << 9;
    pub(super) const SCALE: u32 = 1 << 10;
    /// Positions are floats.
    pub(super) const ORIGIN_32: u32 = 1 << 11;
    pub(super) const ANGLES_16: u32 = 1 << 12;
    pub(super) const MODEL_16: u32 = 1 << 13;
    pub(super) const COLORMAP: u32 = 1 << 14;
    /// There is a third byte of flags.
    pub(super) const EXTEND_2: u32 = 1 << 15;
    pub(super) const ATTACHMENT: u32 = 1 << 16;
    pub(super) const LIGHT: u32 = 1 << 17;
    pub(super) const GLOW: u32 = 1 << 18;
    pub(super) const EFFECTS_16: u32 = 1 << 19;
    pub(super) const EFFECTS_32: u32 = 1 << 20;
    pub(super) const FRAME_16: u32 = 1 << 21;
    pub(super) const COLOR_MOD: u32 = 1 << 22;
    /// There is a fourth byte of flags.
    pub(super) const EXTEND_3: u32 = 1 << 23;
    pub(super) const GLOW_MOD: u32 = 1 << 24;
    /// Several animations, or the pose of each bone.
    pub(super) const ANIMATION: u32 = 1 << 25;
    pub(super) const TRAIL: u32 = 1 << 26;

    /// Changes that are easy to notice.
    pub(crate) const NOTICEABLE: u32 = IMPORTANT | FLAGS;
    /// Changes that matter most if they get lost.
    pub(crate) const IMPORTANT: u32 = EVERYTHING | ATTACHMENT | MODEL | COLORMAP;
}

/// `RENDER_VIEWMODEL`: it is held by the player.
pub(crate) const VIEW_MODEL: u8 = 4;
/// `RENDER_LOWPRECISION`
const LOW_PRECISION: u8 = 16;
/// `RENDER_COMPLEXANIMATION`
const COMPLEX_ANIMATION: u8 = 128;

/// Marks the number of an entity that is gone.
const GONE: u16 = 0x8000;

/// Whether QuakeC controls the bones of an entity.
pub fn has_skeleton(state: &EntityState) -> bool {
    let [model, bones] = state.skeleton;
    model != 0 && bones != 0
}

fn is_animation_different(old: &EntityState, new: &EntityState) -> bool {
    if has_skeleton(old) != has_skeleton(new) {
        true
    } else if has_skeleton(old) {
        // The bones stay at the same place, so new poses aren't noticed. If the place or its
        // model is another one, the old bones don't exist any more. C reads them anyway
        // (see `KNOWN_BUGS.md`).
        old.model != new.model || old.skeleton != new.skeleton
    } else {
        let bits = |state: &EntityState| {
            state
                .blend
                .map(|blend| (blend.frame, blend.weight.to_bits(), blend.start.to_bits()))
        };
        bits(old) != bits(new)
    }
}

/// What has changed between two states of an entity.
pub fn changes(old: &EntityState, new: &EntityState) -> u32 {
    let was_there = old.active == ACTIVE_NETWORK;
    if new.active != ACTIVE_NETWORK {
        return if was_there { part::EVERYTHING } else { 0 };
    }
    let light = |state: &EntityState| (state.light, state.light_style, state.light_flags);
    [
        (part::EVERYTHING, !was_there),
        (part::ORIGIN, old.origin != new.origin),
        (part::ANGLES, old.angles != new.angles),
        (part::MODEL, old.model != new.model),
        (part::FRAME, old.frame != new.frame),
        (part::SKIN, old.skin != new.skin),
        (part::EFFECTS, old.effects != new.effects),
        (part::FLAGS, old.flags != new.flags),
        (part::ALPHA, old.alpha != new.alpha),
        (part::SCALE, old.scale != new.scale),
        (part::COLORMAP, old.colormap != new.colormap),
        (
            part::ATTACHMENT,
            (old.tag_entity, old.tag) != (new.tag_entity, new.tag),
        ),
        (part::LIGHT, light(old) != light(new)),
        (
            part::GLOW,
            (old.glow_size, old.glow_color) != (new.glow_size, new.glow_color),
        ),
        (part::COLOR_MOD, old.color_mod != new.color_mod),
        (part::GLOW_MOD, old.glow_mod != new.glow_mod),
        (
            part::ANIMATION,
            new.flags & COMPLEX_ANIMATION != 0 && is_animation_different(old, new),
        ),
        (part::TRAIL, old.trail != new.trail),
    ]
    .into_iter()
    .fold(0, |bits, (part, differs)| {
        bits | if differs { part } else { 0 }
    })
}

/// Adds how large the parts of an update are. The first `players` entities are players.
fn with_sizes(state: &EntityState, changes: u32, players: usize) -> u32 {
    let mut bits = changes;
    let mut set = |part: u32, wanted: bool| bits |= if wanted { part } else { 0 };
    let has = |part: u32| changes & part != 0;
    let is_precise = state.flags & LOW_PRECISION == 0;
    // Beyond that, a multiple of 1/8 doesn't fit in 16 bits.
    let is_far = |x: &f32| *x <= -4096.0625 || *x >= 4095.9375;
    set(
        part::ORIGIN_32,
        has(part::ORIGIN)
            && (is_precise
                || state.exterior_model_for != 0
                || state.tag_entity != 0
                || state.view_model_for != 0
                || (1..=players).contains(&state.number.into())
                || state.origin.iter().any(is_far)),
    );
    set(part::ANGLES_16, has(part::ANGLES) && is_precise);
    set(part::MODEL_16, has(part::MODEL) && state.model >= 256);
    set(part::FRAME_16, has(part::FRAME) && state.frame >= 256);
    if has(part::EFFECTS) {
        let effects = state.effects as u32;
        set(part::EFFECTS_32, effects > 0xffff);
        set(part::EFFECTS_16, (0x100..=0xffff).contains(&effects));
    }
    for (limit, part) in [
        (1 << 8, part::EXTEND_1),
        (1 << 16, part::EXTEND_2),
        (1 << 24, part::EXTEND_3),
    ] {
        if bits >= limit {
            bits |= part;
        }
    }
    bits
}

/// What else an update needs to know.
#[derive(Clone, Copy, Debug)]
pub struct Scene<'a, Duration> {
    /// How many entities are players.
    pub players: usize,
    /// The time of the server.
    pub time: f64,
    /// How long a frame of a model takes, or 0.
    pub duration: Duration,
    /// The bones of the entity's skeleton, if it has one.
    pub bones: Option<&'a [Matrix]>,
}

/// The most bytes in an update. Without bones, it has 81 at most.
const SIZE: usize = 128;

/// What is sent about an entity.
#[derive(Clone, Debug)]
pub struct Update {
    /// Flags from [`part`] for what it has. 0 for an entity that is gone.
    pub parts: u32,
    bytes: [u8; SIZE],
    /// How many bytes it has, or would have.
    length: usize,
}

impl Update {
    /// Has no bytes at all.
    pub const EMPTY: Self = Self {
        parts: 0,
        bytes: [0; SIZE],
        length: 0,
    };

    /// The bytes, or nothing if there are too many, which happens with 9 bones or more (see
    /// `KNOWN_BUGS.md`).
    pub fn bytes(&self) -> Option<&[u8]> {
        self.bytes.get(..self.length)
    }

    fn push<const N: usize>(&mut self, bytes: [u8; N]) {
        let end = self.length + N;
        if let Some(space) = self.bytes.get_mut(self.length..end) {
            space.copy_from_slice(&bytes);
        }
        self.length = end;
    }

    fn short(&mut self, x: i32) {
        self.push((x as u16).to_le_bytes());
    }
}

/// Without the fraction. The smallest number if it doesn't fit, as in C on x86.
fn integer(x: f64) -> i32 {
    if x > -2_147_483_649.0 && x < 2_147_483_648.0 {
        x as i32
    } else {
        i32::MIN
    }
}

/// For how long an animation has been playing, in milliseconds. Leaves out frames that are
/// over, if the time doesn't fit in 16 bits.
fn playing(start: f64, time: f64, frame: f64) -> i32 {
    const MOST: f64 = 65.535;
    let mut playing = time - start;
    if playing < 0.0 {
        playing = 0.0;
    } else if !(playing <= MOST || frame == 0.0 || MOST <= 2.0 * frame) {
        playing -= frame * ((playing - MOST) / frame).ceil();
    }
    integer(playing * 1000.0)
}

/// The update for an entity, which either has these `changes` or is gone.
pub fn describe<Duration: Fn(u16, i32) -> f64>(
    state: &EntityState,
    changes: u32,
    scene: &Scene<'_, Duration>,
) -> Update {
    let mut out = Update::EMPTY;
    if state.active != ACTIVE_NETWORK {
        out.push((state.number | GONE).to_le_bytes());
        return out;
    }
    let bits = with_sizes(state, changes, scene.players);
    let has = |part: u32| bits & part != 0;
    out.parts = bits;
    out.push(state.number.to_le_bytes());
    let [first, second, third, fourth] = bits.to_le_bytes();
    out.push([first]);
    for (part, byte) in [
        (part::EXTEND_1, second),
        (part::EXTEND_2, third),
        (part::EXTEND_3, fourth),
        (part::FLAGS, state.flags),
    ] {
        if has(part) {
            out.push([byte]);
        }
    }

    if has(part::ORIGIN_32) {
        for x in state.origin {
            out.push(x.to_le_bytes());
        }
    } else if has(part::ORIGIN) {
        for x in state.origin {
            out.push(eighths(x).to_le_bytes());
        }
    }
    if has(part::ANGLES_16) {
        for x in state.angles {
            out.push(short_angle(x).to_le_bytes());
        }
    } else if has(part::ANGLES) {
        out.push(state.angles.map(byte_angle));
    }
    for (part, long, number) in [
        (part::MODEL, part::MODEL_16, state.model),
        (part::FRAME, part::FRAME_16, state.frame),
    ] {
        if has(part) && has(long) {
            out.push(number.to_le_bytes());
        } else if has(part) {
            out.push([number as u8]);
        }
    }
    if has(part::SKIN) {
        out.push([state.skin]);
    }
    if has(part::EFFECTS) {
        if has(part::EFFECTS_32) {
            out.push(state.effects.to_le_bytes());
        } else if has(part::EFFECTS_16) {
            out.short(state.effects);
        } else {
            out.push([state.effects as u8]);
        }
    }
    for (part, byte) in [
        (part::ALPHA, state.alpha),
        (part::SCALE, state.scale),
        (part::COLORMAP, state.colormap),
    ] {
        if has(part) {
            out.push([byte]);
        }
    }
    if has(part::ATTACHMENT) {
        out.push(state.tag_entity.to_le_bytes());
        out.push([state.tag]);
    }
    if has(part::LIGHT) {
        for x in state.light {
            out.push(x.to_le_bytes());
        }
        out.push([state.light_style, state.light_flags]);
    }
    if has(part::GLOW) {
        out.push([state.glow_size, state.glow_color]);
    }
    if has(part::COLOR_MOD) {
        out.push(state.color_mod);
    }
    if has(part::GLOW_MOD) {
        out.push(state.glow_mod);
    }
    if has(part::ANIMATION) {
        describe_animation(state, scene, &mut out);
    }
    if has(part::TRAIL) {
        out.push(state.trail.to_le_bytes());
    }
    out
}

fn describe_animation<Duration: Fn(u16, i32) -> f64>(
    state: &EntityState,
    scene: &Scene<'_, Duration>,
    out: &mut Update,
) {
    if let Some(bones) = scene.bones {
        out.push([4]);
        out.push(state.model.to_le_bytes());
        out.push([bones.len() as u8]);
        for bone in bones {
            for x in bone.to_bone_pose(64.0) {
                out.push(x.to_le_bytes());
            }
        }
        return;
    }
    // The last animation that counts, and all before it.
    let last = (1..4).rev().find(|&i| state.blend[i].weight > 0.0);
    let blends = &state.blend[..=last.unwrap_or(0)];
    out.push([last.unwrap_or(0) as u8]);
    for blend in blends {
        out.short(blend.frame);
    }
    for blend in blends {
        let duration = (scene.duration)(state.model, blend.frame);
        out.short(playing(blend.start, scene.time, duration));
    }
    if last.is_some() {
        // One animation alone counts fully.
        for blend in blends {
            out.push([integer(f64::from(blend.weight * 255.0)) as u8]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(state: &EntityState, changes: u32) -> Vec<u8> {
        let scene = Scene {
            players: 1,
            time: 100.0,
            duration: |_, _| 0.5,
            bones: None,
        };
        let update = describe(state, changes, &scene);
        update.bytes().unwrap().to_vec()
    }

    const THERE: EntityState = EntityState {
        active: ACTIVE_NETWORK,
        number: 2,
        ..EntityState::DEFAULT
    };

    #[test]
    fn only_changes_are_written() {
        let moved = EntityState {
            origin: [1.0, 0.0, -1.0],
            flags: LOW_PRECISION,
            ..THERE
        };
        assert_eq!(changes(&THERE, &THERE), 0);
        let bits = changes(&THERE, &moved);
        assert_eq!(bits, part::ORIGIN | part::FLAGS);
        let expected = [2, 0, 0x82, 1, LOW_PRECISION, 8, 0, 0, 0, 0xf8, 0xff];
        assert_eq!(bytes(&moved, bits), expected);
        assert_eq!(changes(&THERE, &EntityState::DEFAULT), part::EVERYTHING);
    }

    #[test]
    fn the_longest_update_fits() {
        let mut state = EntityState {
            origin: [1.0; 3],
            angles: [1.0; 3],
            effects: -1,
            model: 300,
            frame: 300,
            flags: COMPLEX_ANIMATION,
            ..THERE
        };
        state.blend[3].weight = 1.0;
        let all = !(part::EFFECTS_16 | 0x1f << 27);
        assert_eq!(bytes(&state, all).len(), 81);
    }

    #[test]
    fn only_eight_bones_fit() {
        let state = EntityState {
            flags: COMPLEX_ANIMATION,
            ..THERE
        };
        let bones = [Matrix::IDENTITY; 9];
        let length = |count: usize| {
            let scene = Scene {
                players: 1,
                time: 0.0,
                duration: |_, _| 0.0,
                bones: Some(&bones[..count]),
            };
            let update = describe(&state, part::ANIMATION, &scene);
            update.bytes().map(<[u8]>::len)
        };
        assert_eq!(length(8), Some(6 + 4 + 8 * 14));
        assert_eq!(length(9), None);
    }

    #[test]
    fn long_animations_lose_whole_frames() {
        assert_eq!(playing(100.0, 90.0, 0.5), 0);
        assert_eq!(playing(100.0, 160.0, 0.5), 60_000);
        assert_eq!(playing(100.0, 200.0, 0.5), 65_500);
        assert_eq!(playing(100.0, 200.0, 0.0), 100_000);
        assert_eq!(playing(0.0, 1e10, 0.0), i32::MIN);
    }
}
