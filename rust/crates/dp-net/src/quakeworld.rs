//! How the protocol of QuakeWorld describes players and entities. Entities come as changes
//! since a snapshot that the client has asked for, or since their baselines.

use core::cmp::Ordering;

use crate::entity::{ACTIVE_NETWORK, EntityState};
use crate::history::Full;
use crate::message::{Protocol, Reader, from_byte_angle, from_eighths, from_short_angle};

/// How many snapshots are kept. A power of two.
pub const SNAPSHOTS: usize = 64;
/// The most entities in a snapshot, without players.
pub const MAX_STATES: usize = 64;

/// `QW_PF_` flags: which parts the update of a player has, and how the player is.
mod player {
    pub const AGE: i32 = 1 << 0;
    pub const COMMAND: i32 = 1 << 1;
    pub const VELOCITY: [i32; 3] = [1 << 2, 1 << 3, 1 << 4];
    pub const MODEL: i32 = 1 << 5;
    pub const SKIN: i32 = 1 << 6;
    pub const EFFECTS: i32 = 1 << 7;
    pub const WEAPON_FRAME: i32 = 1 << 8;
    pub const DEAD: i32 = 1 << 9;
    pub const GIB: i32 = 1 << 10;
}

/// `QW_CM_` flags: which parts the last command of a player has.
mod command {
    /// Pitch, yaw and roll.
    pub const ANGLES: [u8; 3] = [1 << 0, 1 << 7, 1 << 1];
    /// Forward, sideways and up.
    pub const MOVES: [u8; 3] = [1 << 2, 1 << 3, 1 << 4];
    pub const BUTTONS: u8 = 1 << 5;
    pub const IMPULSE: u8 = 1 << 6;
}

/// `QW_U_` flags: which parts the update of an entity has. Its number is in the lowest nine
/// bits of the first two bytes.
#[allow(
    missing_docs,
    reason = "named like in protocol.h, which describes them"
)]
pub mod part {
    pub const ANGLE_1: i32 = 1 << 0;
    pub const ANGLE_3: i32 = 1 << 1;
    pub const MODEL: i32 = 1 << 2;
    pub const COLORMAP: i32 = 1 << 3;
    pub const SKIN: i32 = 1 << 4;
    pub const EFFECTS: i32 = 1 << 5;
    pub const SOLID: i32 = 1 << 6;
    pub const ORIGIN_1: i32 = 1 << 9;
    pub const ORIGIN_2: i32 = 1 << 10;
    pub const ORIGIN_3: i32 = 1 << 11;
    pub const ANGLE_2: i32 = 1 << 12;
    pub const FRAME: i32 = 1 << 13;
    /// The entity is gone.
    pub const REMOVE: i32 = 1 << 14;
    /// There is a third byte, with the first of these flags.
    pub const MORE: i32 = 1 << 15;
}

/// The bits for the number of an entity.
const NUMBER: i32 = 511;

/// Effects that mean the same in all protocols: bright field, muzzle flash, bright and dim
/// light, blue and red.
mod effect {
    pub const ALWAYS: i32 = 1 | 2;
    pub const BRIGHT_LIGHT: i32 = 4;
    pub const DIM_LIGHT: i32 = 8;
    pub const COLORS: i32 = 64 | 128;
    /// Which flags a player carries. For other entities, these are `EF_NODRAW` and
    /// `EF_ADDITIVE`, as in FTEQW.
    pub const FLAGS: i32 = 16 | 32;
}

/// Sets the effects of an entity, which is a player if its number is at most `players`.
fn set_effects(state: &mut EntityState, effects: i32, players: i32) {
    state.effects = effects & effect::ALWAYS;
    // Only the first of these counts.
    for lights in [effect::COLORS, effect::BRIGHT_LIGHT, effect::DIM_LIGHT] {
        if effects & lights != 0 {
            state.effects |= effects & lights;
            break;
        }
    }
    let flags = effects & effect::FLAGS;
    if i32::from(state.number) > players {
        state.effects |= flags;
        state.internal_effects = 0;
    } else {
        // `INTEF_FLAG1QW` and `INTEF_FLAG2QW`
        state.internal_effects = (flags >> 4) as u8;
    }
}

/// What the server says about a player, apart from the state of its entity.
#[derive(Clone, Copy, Debug)]
pub struct Player {
    /// Where the player looks, unless it is our own.
    pub view: [f32; 3],
    /// How fast it moves.
    pub velocity: [f32; 3],
    /// How long ago this was, in milliseconds.
    pub age: i32,
    /// What the weapon of our own player shows.
    pub weapon_frame: i32,
    /// How high the eyes are.
    pub view_height: i32,
}

/// Reads an update of a player, except for its number. Replaces `state`, whose time and
/// angles aren't known yet. `model` is the usual one, and `players` how many there can be.
pub fn read_player(
    message: &mut Reader,
    state: &mut EntityState,
    number: u16,
    model: i32,
    players: i32,
    protocol: Protocol,
) -> Player {
    *state = EntityState {
        active: ACTIVE_NETWORK,
        number,
        colormap: number as u8,
        ..EntityState::DEFAULT
    };
    let flags = i32::from(message.short());
    let has = |part: i32| flags & part != 0;
    state.origin = [(); 3].map(|()| message.coordinate(protocol));
    state.frame = message.byte() as u16;
    let age = if has(player::AGE) { message.byte() } else { 0 };
    let view = if has(player::COMMAND) {
        read_command(message)
    } else {
        [0.0; 3]
    };
    let velocity = player::VELOCITY.map(|part| {
        if has(part) {
            message.short().into()
        } else {
            0.0
        }
    });
    state.model = if has(player::MODEL) {
        message.byte()
    } else {
        model
    } as u16;
    if has(player::SKIN) {
        state.skin = message.byte() as u8;
    }
    if has(player::EFFECTS) {
        set_effects(state, message.byte(), players);
    }
    let weapon_frame = if has(player::WEAPON_FRAME) {
        message.byte()
    } else {
        0
    };
    Player {
        view,
        velocity,
        age,
        weapon_frame,
        view_height: if has(player::GIB) {
            8
        } else if has(player::DEAD) {
            -16
        } else {
            22
        },
    }
}

/// Reads the last command of a player. Returns where it looks, the rest isn't used.
fn read_command(message: &mut Reader) -> [f32; 3] {
    let flags = message.byte() as u8;
    let has = |part: u8| flags & part != 0;
    let view = command::ANGLES.map(|part| {
        if has(part) {
            from_short_angle(message.short())
        } else {
            0.0
        }
    });
    for part in command::MOVES {
        if has(part) {
            message.short();
        }
    }
    for part in [command::BUTTONS, command::IMPULSE] {
        if has(part) {
            message.byte();
        }
    }
    message.byte(); // how long it took
    view
}

/// The angles of a player's model, which only leans a bit when the player looks up or down.
pub fn model_angles(view: [f32; 3]) -> [f32; 3] {
    [(f64::from(view[0]) * -0.0333) as f32, view[1], 0.0]
}

/// The entities other than players at some time (`entityframeqw_snapshot_t`).
#[repr(C)]
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Not used.
    pub time: f64,
    /// Whether this was built on a snapshot that is too old, so that it isn't complete.
    pub invalid: bool,
    /// How many of `states` are used.
    pub count: i32,
    /// The entities, usually sorted by their numbers.
    pub states: [EntityState; MAX_STATES],
}

impl Snapshot {
    /// The entities.
    pub fn states(&self) -> &[EntityState] {
        let count = usize::try_from(self.count).unwrap_or(0);
        &self.states[..count.min(MAX_STATES)]
    }

    fn push(&mut self, state: &EntityState) -> Result<&mut EntityState, Full> {
        let place = usize::try_from(self.count).unwrap_or(MAX_STATES);
        let new = self.states.get_mut(place).ok_or(Full)?;
        self.count += 1;
        *new = *state;
        Ok(new)
    }
}

/// Appends a state of a snapshot to another one, or to the same.
fn copy(
    snapshots: &mut [Snapshot; SNAPSHOTS],
    (from, state): (usize, usize),
    to: usize,
) -> Result<&mut EntityState, Full> {
    let (start, end) = snapshots.split_at_mut(from.max(to));
    match from.cmp(&to) {
        Ordering::Less => end[0].push(&start[from].states[state]),
        Ordering::Greater => start[to].push(&end[0].states[state]),
        Ordering::Equal => {
            let state = end[0].states[state];
            end[0].push(&state)
        }
    }
}

/// What a snapshot is built on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Base {
    /// The baselines.
    Baselines,
    /// An earlier snapshot, by its place.
    Snapshot(usize),
    /// A snapshot that may have been replaced by a newer one.
    TooOld,
}

/// Where the snapshot with this number is.
pub fn place(number: u32) -> usize {
    number as usize % SNAPSHOTS
}

impl Base {
    /// `asked` is the snapshot that the client wanted, and `sent` the number of its last
    /// message.
    pub fn new(asked: u32, sent: u32) -> Self {
        if asked == u32::MAX {
            Self::Baselines
        } else if sent.wrapping_sub(asked) >= SNAPSHOTS as u32 - 1 {
            Self::TooOld
        } else {
            Self::Snapshot(place(asked))
        }
    }
}

/// Is asked for baselines, and told what a snapshot has.
pub trait Listener {
    /// What the first update of an entity is compared with.
    fn baseline(&self, number: u16) -> &EntityState;
    /// An entity hasn't changed.
    fn copied(&mut self, number: u16);
    /// An entity is gone. `is_mistake` if the snapshot isn't built on another one.
    fn removed(&mut self, number: u16, is_mistake: bool);
    /// There is an update for an entity, which is read next.
    fn found(&mut self, number: u16, is_known: bool);
    /// These parts of an entity were read. `effects` are as in the message.
    fn updated(&mut self, state: &EntityState, parts: i32, effects: i32);
}

/// Reads the snapshot at `place`. It isn't complete if the message ends too early.
///
/// The snapshot that it is built on can be the same one, if the server skips numbers.
/// Then its entities are those that have been read so far.
///
/// # Errors
///
/// When there are too many entities.
pub fn read_snapshot(
    message: &mut Reader,
    snapshots: &mut [Snapshot; SNAPSHOTS],
    place: usize,
    base: Base,
    players: i32,
    listener: &mut impl Listener,
) -> Result<(), Full> {
    let new = &mut snapshots[place];
    // Nothing looks at the states behind the last one.
    (new.time, new.invalid, new.count) = (0.0, base == Base::TooOld, 0);
    // The number of an old entity, and where it is.
    let known = |snapshots: &[Snapshot; SNAPSHOTS], next: usize| match base {
        Base::Snapshot(place) => {
            let old = snapshots[place].states().get(next)?;
            Some((old.number, (place, next)))
        }
        Base::Baselines | Base::TooOld => None,
    };
    let mut next = 0;
    loop {
        let word = i32::from(message.short() as u16);
        if message.bad {
            return Ok(());
        }
        let number = (word & NUMBER) as u16;
        let is_end = word == 0;

        // Those in between haven't changed.
        let mut old = known(snapshots, next);
        while let Some((old_number, from)) = old {
            if old_number >= number && !is_end {
                break;
            }
            listener.copied(old_number);
            copy(snapshots, from, place)?;
            next += 1;
            old = known(snapshots, next);
        }
        if is_end {
            return Ok(());
        }

        let old = old.filter(|(old_number, _)| *old_number == number);
        if old.is_some() {
            next += 1;
        }
        if word & part::REMOVE != 0 {
            listener.removed(number, base == Base::Baselines);
            continue;
        }
        listener.found(number, old.is_some());
        let state = match old {
            Some((_, from)) => copy(snapshots, from, place)?,
            None => snapshots[place].push(listener.baseline(number))?,
        };
        let (parts, effects) = read_entity(message, state, word, players);
        listener.updated(state, parts, effects);
    }
}

/// Reads the rest of an entity's update, which starts with `word`. Returns which parts it
/// had, and the effects as they were sent.
fn read_entity(
    message: &mut Reader,
    state: &mut EntityState,
    word: i32,
    players: i32,
) -> (i32, i32) {
    state.active = ACTIVE_NETWORK;
    state.number = (word & NUMBER) as u16;
    let mut parts = word & !NUMBER;
    if parts & part::MORE != 0 {
        parts |= message.byte();
    }
    let has = |part: i32| parts & part != 0;
    if has(part::MODEL) {
        state.model = message.byte() as u16;
    }
    if has(part::FRAME) {
        state.frame = message.byte() as u16;
    }
    if has(part::COLORMAP) {
        state.colormap = message.byte() as u8;
    }
    if has(part::SKIN) {
        state.skin = message.byte() as u8;
    }
    let mut effects = 0;
    if has(part::EFFECTS) {
        effects = message.byte();
        set_effects(state, effects, players);
    }
    for (i, (origin, angle)) in [
        (part::ORIGIN_1, part::ANGLE_1),
        (part::ORIGIN_2, part::ANGLE_2),
        (part::ORIGIN_3, part::ANGLE_3),
    ]
    .into_iter()
    .enumerate()
    {
        if has(origin) {
            state.origin[i] = from_eighths(message.short());
        }
        if has(angle) {
            state.angles[i] = from_byte_angle(message.byte() as i8);
        }
    }
    (parts, effects)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: Snapshot = Snapshot {
        time: 0.0,
        invalid: false,
        count: 0,
        states: [EntityState::DEFAULT; MAX_STATES],
    };

    /// Writes down what it is told. Baselines have a model.
    struct Log(Vec<(&'static str, u16)>, EntityState);

    impl Listener for Log {
        fn baseline(&self, _: u16) -> &EntityState {
            &self.1
        }
        fn copied(&mut self, number: u16) {
            self.0.push(("copied", number));
        }
        fn removed(&mut self, number: u16, is_mistake: bool) {
            let what = if is_mistake { "mistake" } else { "removed" };
            self.0.push((what, number));
        }
        fn found(&mut self, number: u16, is_known: bool) {
            self.0
                .push((if is_known { "changed" } else { "new" }, number));
        }
        fn updated(&mut self, _: &EntityState, _: i32, _: i32) {}
    }

    fn read(
        snapshots: &mut [Snapshot; SNAPSHOTS],
        place: usize,
        base: Base,
        words: &[u16],
    ) -> Vec<(&'static str, u16)> {
        let bytes: Vec<_> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
        let mut message = Reader {
            bytes: &bytes,
            position: 0,
            bad: false,
        };
        let baseline = EntityState {
            model: 7,
            ..EntityState::DEFAULT
        };
        let mut log = Log(Vec::new(), baseline);
        read_snapshot(&mut message, snapshots, place, base, 32, &mut log).unwrap();
        assert!(!message.bad);
        log.0
    }

    #[test]
    fn snapshots_build_on_each_other() {
        let mut snapshots = vec![EMPTY; SNAPSHOTS];
        let snapshots: &mut [_; SNAPSHOTS] = snapshots.first_chunk_mut().unwrap();
        let log = read(snapshots, 1, Base::Baselines, &[40, 50, 60, 0]);
        assert_eq!(log, [("new", 40), ("new", 50), ("new", 60)]);
        let remove = part::REMOVE as u16;
        // The second one moves to 1/8, 0, 0.
        let words = [remove | 40, part::ORIGIN_1 as u16 | 50, 1, 55, 0];
        let log = read(snapshots, 2, Base::Snapshot(1), &words);
        let expected = [
            ("removed", 40),
            ("changed", 50),
            ("new", 55),
            ("copied", 60),
        ];
        assert_eq!(log, expected);
        let states = snapshots[2].states();
        assert_eq!(states[0].origin, [0.125, 0.0, 0.0]);
        assert!(states.iter().all(|state| state.model == 7));
        let log = read(snapshots, 3, Base::Baselines, &[remove | 40, 0]);
        assert_eq!(log, [("mistake", 40)]);
    }

    #[test]
    fn old_snapshots_are_not_used() {
        assert_eq!(Base::new(u32::MAX, 5), Base::Baselines);
        assert_eq!(Base::new(70, 132), Base::Snapshot(6));
        assert_eq!(Base::new(70, 133), Base::TooOld);
        assert_eq!(Base::new(70, 69), Base::TooOld);
    }

    #[test]
    fn only_one_kind_of_light_counts() {
        let effects = |number: u16, effects: i32| {
            let mut state = EntityState {
                number,
                ..EntityState::DEFAULT
            };
            set_effects(&mut state, effects, 32);
            (state.effects, state.internal_effects)
        };
        assert_eq!(effects(33, 255), (1 | 2 | 16 | 32 | 64 | 128, 0));
        assert_eq!(effects(32, 255), (1 | 2 | 64 | 128, 3));
        assert_eq!(effects(1, 4 | 8 | 32), (4, 2));
        assert_eq!(effects(1, 8), (8, 0));
    }
}
