//! Entities that the game sends to clients with a program of their own. The game writes
//! each update itself. What a client is told is remembered for a while, so that what
//! gets lost can be sent again.

use crate::entity::MAX_ENTITIES;

/// How many frames are remembered.
pub const FRAMES: usize = 256;
/// How many entities fit in each.
pub const FRAME_ENTITIES: usize = 256;

/// The flags for an update with everything. The game decides what each bit means.
const EVERYTHING: u32 = 0x00ff_ffff;
/// Stands for a removal in the history.
const REMOVED: i32 = -1;

/// Bits of [`SharedEntities::scope`].
pub mod scope {
    /// It has to be removed. Never together with [`UPDATE`].
    pub const REMOVE: u8 = 1;
    /// It has to be updated, if anything has changed.
    pub const UPDATE: u8 = 2;
    /// The client got it at some time.
    pub const EXISTED: u8 = 4;
    /// The client probably has it.
    pub const EXISTS: u8 = 8;
}
use scope::{EXISTED, EXISTS, REMOVE, UPDATE};

/// What was sent in a frame.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SentFrame {
    /// Its number, or -1 if there is none.
    pub number: i32,
    /// How many entities it has.
    pub count: i32,
    /// Their numbers.
    pub entities: [u16; FRAME_ENTITIES],
    /// The flags of each update, or a negative number for a removal.
    pub changes: [i32; FRAME_ENTITIES],
}

impl SentFrame {
    fn is_full(&self) -> bool {
        self.count >= FRAME_ENTITIES as i32
    }

    fn add(&mut self, entity: usize, change: i32) {
        let place = self.count as usize;
        if place < FRAME_ENTITIES {
            self.entities[place] = entity as u16;
            self.changes[place] = change;
            self.count += 1;
        }
    }

    fn iter(&self) -> impl Iterator<Item = (usize, i32)> {
        let count = usize::try_from(self.count).unwrap_or(0);
        let entities = self.entities.iter().map(|&entity| entity.into());
        entities.zip(self.changes).take(count)
    }
}

/// What a client knows about these entities. A part of `client_t`, so C code reads and
/// writes it too.
#[repr(C)]
#[derive(Debug)]
pub struct SharedEntities {
    /// How many entities there were at most.
    pub count: i32,
    /// See [`scope`].
    pub scope: [u8; MAX_ENTITIES],
    /// What has changed since the client got it.
    pub changes: [u32; MAX_ENTITIES],
    /// A ring of frames.
    pub frames: [SentFrame; FRAMES],
    /// Where the next frame goes, which is the oldest.
    pub next: i32,
    /// The frame in which everything was sent, or -1 if that comes next.
    pub last_reset: i32,
}

/// What [`SharedEntities::lose`] did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Loss {
    /// Dealt with it. In a damaged history, there can be some frames that are older than
    /// the lost one, but come after it.
    Handled {
        /// How many of those.
        misplaced: usize,
    },
    /// The frame isn't known any more, so everything has to be sent again. This is done
    /// with [`SharedEntities::lose_everything`].
    TooOld {
        /// The numbers of the oldest and the newest frame.
        known: [i32; 2],
    },
}

impl SharedEntities {
    /// The place of the next frame.
    fn start(&self) -> usize {
        self.next.rem_euclid(FRAMES as i32) as usize
    }

    /// How many entities there are, at most as many as there is space for.
    fn limit(&self) -> usize {
        usize::try_from(self.count).map_or(0, |count| count.min(MAX_ENTITIES))
    }

    /// Marks what was sent in a frame that got lost, unless it was sent again later.
    pub fn lose(&mut self, frame: i32) -> Loss {
        const NOTHING: Loss = Loss::Handled { misplaced: 0 };
        if self.last_reset < 0 || frame < self.last_reset {
            return NOTHING; // all of that is sent again anyway
        }
        let start = self.start();
        let (newer, older) = self.frames.split_at(start);
        let ring = || older.iter().chain(newer).filter(|sent| sent.number >= 0);
        if !ring().any(|sent| sent.number == frame) {
            return if ring().any(|sent| sent.number < frame) {
                NOTHING // it had none of these entities
            } else {
                let newest = &self.frames[(start + FRAMES - 1) % FRAMES];
                Loss::TooOld {
                    known: [self.frames[start].number, newest.number],
                }
            };
        }

        let mut lost = vec![0; self.limit()];
        let mut misplaced = 0;
        for sent in ring().skip_while(|sent| sent.number != frame) {
            if sent.number < frame {
                misplaced += 1;
                continue;
            }
            for (entity, change) in sent.iter() {
                let Some(lost) = lost.get_mut(entity) else {
                    continue;
                };
                if sent.number == frame {
                    *lost |= if change < 0 { REMOVED } else { change };
                } else if change < 0 {
                    // The client was told to remove it later, which counts. The rest of
                    // this frame isn't looked at (see `KNOWN_BUGS.md`).
                    *lost = 0;
                    break;
                } else {
                    *lost &= !change;
                }
            }
        }
        for ((lost, scope), changes) in lost.iter().zip(&mut self.scope).zip(&mut self.changes) {
            if *lost < 0 {
                *scope |= EXISTS; // so it gets removed again
            } else {
                *changes |= *lost as u32;
            }
        }
        Loss::Handled { misplaced }
    }

    /// Marks everything that the client ever got. `is_shared` tells whether the game
    /// still sends an entity.
    pub fn lose_everything(&mut self, is_shared: impl Fn(usize) -> bool) {
        for entity in 0..self.limit() {
            if self.scope[entity] & EXISTED != 0 {
                self.changes[entity] |= EVERYTHING;
                if !is_shared(entity) {
                    self.scope[entity] |= EXISTS; // so it gets removed again
                }
            }
        }
        self.last_reset = -1;
    }

    /// Adds an empty frame to the history, in place of the oldest. Returns its place.
    fn open(&mut self, frame: i32) -> usize {
        let place = self.start();
        self.next = ((place + 1) % FRAMES) as i32;
        self.frames[place].number = frame;
        self.frames[place].count = 0;
        place
    }

    /// The client doesn't see it any more.
    fn leave(&mut self, entity: usize) {
        let Some(scope) = self.scope.get_mut(entity) else {
            return;
        };
        *scope &= !(REMOVE | UPDATE);
        if *scope & EXISTS != 0 {
            *scope |= REMOVE;
        }
        self.changes[entity] = EVERYTHING;
    }

    /// The client sees it.
    fn enter(&mut self, entity: usize) {
        if let Some(scope) = self.scope.get_mut(entity) {
            *scope = *scope & !(REMOVE | UPDATE) | UPDATE;
        }
    }
}

/// Who writes a frame for a client. Nothing of [`entities`](Self::entities) is kept while
/// [`send`](Self::send) runs, because the game can change it.
pub trait Sender {
    /// What the client knows.
    fn entities(&mut self) -> &mut SharedEntities;
    /// How many entities the game has.
    fn entity_count(&self) -> i32;
    /// Whether the game sends this entity itself.
    fn is_shared(&self, entity: usize) -> bool;
    /// How many bytes the message has.
    fn size(&self) -> i32;
    /// Removes everything behind the first `size` bytes, also after there was too much.
    fn rewind(&mut self, size: i32);
    /// Starts the part of the message with these entities.
    fn write_start(&mut self);
    /// Writes the number of an entity, with the highest bit for a removal, or 0 for the
    /// end.
    fn write_number(&mut self, number: u16);
    /// Lets the game write an update. Returns whether it wants the client to have it.
    fn send(&mut self, entity: usize, changes: i32) -> bool;
    /// Called when an entity is written. The message had `start` bytes before. `changes` is
    /// 0 for a removal.
    fn written(&mut self, entity: usize, start: i32, changes: i32);
    /// The next number of the C library's random sequence.
    fn random(&mut self) -> i32;
}

/// Space for the end of these entities, and so that the next part of the message fits.
const MARGIN: i32 = 24;
/// Space that one more entity needs at least.
const ENTITY_MARGIN: i32 = 17;

/// Tells a client about the entities with the numbers in `visible`, which are ascending,
/// in at most `capacity` bytes. What doesn't fit has to wait. The first `players` entities
/// go first. With `shuffle`, the others start at a random one, so that each gets its turn.
/// Returns whether there was anything to tell.
pub fn write_frame<S: Sender>(
    sender: &mut S,
    capacity: i32,
    visible: &[u16],
    frame: i32,
    players: usize,
    shuffle: bool,
) -> bool {
    let entities = sender.entities();
    let place = entities.open(frame);
    if entities.last_reset < 0 {
        entities.last_reset = frame;
    }
    let capacity = capacity.saturating_sub(MARGIN);
    if sender.size() + 32 >= capacity {
        return false;
    }
    let count = sender.entity_count();
    let entities = sender.entities();
    entities.count = entities.count.max(count);
    let end = entities.limit();

    // Find out what has to be sent.
    let mut entity = 1;
    for &number in visible {
        for hidden in entity..usize::from(number) {
            sender.entities().leave(hidden);
        }
        entity = entity.max(number.into());
        if sender.is_shared(entity) {
            sender.entities().enter(entity);
        } else {
            sender.entities().leave(entity);
        }
        entity += 1;
    }
    for hidden in entity..end {
        sender.entities().leave(hidden);
    }

    let mut writer = Writer {
        sender,
        place,
        capacity,
        started: false,
    };
    // Breaks when there is no more space.
    let _full = writer.write(end, players, shuffle);
    let started = writer.started;
    if started {
        sender.write_number(0);
    }
    // A frame without entities would only take the place of another.
    let entities = sender.entities();
    if entities.frames[place].count == 0 {
        entities.frames[place].number = -1;
        entities.next = place as i32;
    }
    started
}

/// No more space.
struct Full;

struct Writer<'a, S> {
    sender: &'a mut S,
    /// Where the frame is in the history.
    place: usize,
    capacity: i32,
    /// Whether something is in the message.
    started: bool,
}

impl<S: Sender> Writer<'_, S> {
    fn frame(&mut self) -> &mut SentFrame {
        &mut self.sender.entities().frames[self.place]
    }

    /// The scope and changes of an entity that has to be sent, if there is still space in
    /// the history.
    fn wanted(&mut self, entity: usize) -> Result<Option<(u8, i32)>, Full> {
        let entities = self.sender.entities();
        let scope = entities.scope[entity];
        if scope & (REMOVE | UPDATE) == 0 {
            return Ok(None);
        }
        if entities.frames[self.place].is_full() {
            return Err(Full);
        }
        Ok(Some((scope, entities.changes[entity] as i32)))
    }

    /// The changes of an entity that has to be updated and has any.
    fn changed(&mut self, entity: usize) -> Result<Option<(u8, i32)>, Full> {
        let wanted = self.wanted(entity)?;
        Ok(wanted.filter(|&(scope, changes)| scope & REMOVE == 0 && changes != 0))
    }

    /// Remembers what was written.
    fn written(&mut self, entity: usize, start: i32, change: i32, report: i32) -> Result<(), Full> {
        self.frame().add(entity, change);
        self.started = true;
        self.sender.written(entity, start, report);
        if self.sender.size() + ENTITY_MARGIN >= self.capacity {
            return Err(Full);
        }
        Ok(())
    }

    fn remove(&mut self, entity: usize, changes: u32) -> Result<(), Full> {
        let start = self.sender.size();
        self.sender.write_number(entity as u16 | 0x8000);
        let entities = self.sender.entities();
        entities.scope[entity] &= !(REMOVE | UPDATE | EXISTS);
        entities.changes[entity] = changes;
        self.written(entity, start, REMOVED, 0)
    }

    fn write(&mut self, end: usize, players: usize, shuffle: bool) -> Result<(), Full> {
        let first = players + 1;
        let mut others = 0;
        for entity in 1..end {
            match self.wanted(entity)? {
                Some((scope, _)) if scope & REMOVE != 0 => {
                    if !self.started {
                        self.sender.write_start();
                    }
                    // If it comes back, everything has to be sent.
                    self.remove(entity, EVERYTHING)?;
                }
                Some((_, changes)) if changes != 0 && entity > players => others += 1,
                _ => {}
            }
        }

        let mut split = first;
        if shuffle && others > 0 {
            let mut left = self.sender.random() % others;
            for entity in 1..end {
                if self.changed(entity)?.is_some() && entity > players {
                    if left == 0 {
                        split = entity;
                        break;
                    }
                    left -= 1;
                }
            }
        }

        for entity in (1..end.min(first)).chain(split..end).chain(first..split) {
            if let Some((scope, changes)) = self.changed(entity)? {
                self.update(entity, scope, changes)?;
            }
        }
        Ok(())
    }

    fn update(&mut self, entity: usize, scope: u8, changes: i32) -> Result<(), Full> {
        let changes = if scope & EXISTS == 0 {
            EVERYTHING as i32
        } else {
            changes
        };
        let before = self.sender.size();
        if !self.sender.is_shared(entity) {
            self.sender.rewind(before);
            return Ok(());
        }
        if !self.started {
            self.sender.write_start();
        }
        let start = self.sender.size();
        self.sender.write_number(entity as u16);
        if !self.sender.send(entity, changes) {
            // The game doesn't want the client to have it.
            let entities = self.sender.entities();
            if entities.scope[entity] & EXISTS != 0 {
                self.sender.rewind(start);
                return self.remove(entity, 0);
            }
            entities.scope[entity] &= !(REMOVE | UPDATE);
            entities.changes[entity] = 0;
            self.sender.rewind(before);
        } else if self.sender.size() + 2 <= self.capacity {
            let entities = self.sender.entities();
            entities.changes[entity] = 0;
            let scope = &mut entities.scope[entity];
            *scope = *scope & !(REMOVE | UPDATE) | EXISTED | EXISTS;
            return self.written(entity, start, changes, changes);
        } else {
            // It was too much for this message. Try again next time.
            self.sender.rewind(before);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game with `COUNT` entities (the first one is the world), each of which writes
    /// `length` bytes.
    struct Game {
        known: Box<SharedEntities>,
        size: i32,
        length: i32,
        /// The entity that the game doesn't want the client to have.
        refused: usize,
        /// What was told: the entity and the changes, 0 for a removal.
        told: Vec<(usize, i32)>,
    }
    const COUNT: i32 = 6;
    const ALL: i32 = EVERYTHING as i32;

    impl Game {
        fn new() -> Self {
            let empty = SentFrame {
                number: -1,
                count: 0,
                entities: [0; FRAME_ENTITIES],
                changes: [0; FRAME_ENTITIES],
            };
            let known = Box::new(SharedEntities {
                count: 0,
                scope: [0; MAX_ENTITIES],
                changes: [EVERYTHING; MAX_ENTITIES],
                frames: [empty; FRAMES],
                next: 0,
                last_reset: -1,
            });
            let (size, length, refused, told) = (0, 10, 0, Vec::new());
            Self {
                known,
                size,
                length,
                refused,
                told,
            }
        }

        fn frame(&mut self, number: i32, visible: &[u16]) -> Vec<(usize, i32)> {
            self.size = 0;
            write_frame(self, 100, visible, number, 1, false);
            std::mem::take(&mut self.told)
        }
    }

    impl Sender for Game {
        fn entities(&mut self) -> &mut SharedEntities {
            &mut self.known
        }
        fn entity_count(&self) -> i32 {
            COUNT
        }
        fn is_shared(&self, entity: usize) -> bool {
            entity != 0
        }
        fn size(&self) -> i32 {
            self.size
        }
        fn rewind(&mut self, size: i32) {
            self.size = size;
        }
        fn write_start(&mut self) {
            self.size += 1;
        }
        fn write_number(&mut self, _: u16) {
            self.size += 2;
        }
        fn send(&mut self, entity: usize, _: i32) -> bool {
            self.size += self.length;
            entity != self.refused
        }
        fn written(&mut self, entity: usize, _: i32, changes: i32) {
            self.told.push((entity, changes));
        }
        fn random(&mut self) -> i32 {
            0
        }
    }

    #[test]
    fn only_changes_are_sent() {
        let mut game = Game::new();
        assert_eq!(game.frame(1, &[1, 3]), [(1, ALL), (3, ALL)]);
        assert_eq!(game.frame(2, &[1, 3]), []);
        game.known.changes[3] |= 4;
        assert_eq!(game.frame(3, &[1, 3]), [(3, 4)]);
        assert_eq!(game.frame(4, &[1]), [(3, 0)]);
        assert_eq!(game.frame(5, &[1, 3]), [(3, ALL)]);
        game.refused = 1;
        game.known.changes[1] |= 1;
        assert_eq!(game.frame(6, &[1, 3]), [(1, 0)]);
    }

    #[test]
    fn what_does_not_fit_waits() {
        let mut game = Game::new();
        game.length = 30;
        assert_eq!(game.frame(1, &[1, 2, 3, 4]), [(1, ALL), (2, ALL)]);
        assert_eq!(game.frame(2, &[1, 2, 3, 4]), [(3, ALL), (4, ALL)]);
        assert_eq!(game.frame(3, &[1, 2, 3, 4]), []);
    }

    #[test]
    fn lost_changes_are_sent_again() {
        let mut game = Game::new();
        game.frame(1, &[1, 2, 3]);
        game.known.changes[1] = 3;
        game.known.changes[2] = 1;
        game.frame(2, &[1, 2]); // removes 3
        game.known.changes[1] = 1;
        game.frame(3, &[1, 2]);
        assert_eq!(game.known.lose(2), Loss::Handled { misplaced: 0 });
        assert_eq!(game.frame(4, &[1, 2]), [(3, 0), (1, 2), (2, 1)]);
    }

    #[test]
    fn a_forgotten_frame_means_everything_again() {
        let mut game = Game::new();
        for frame in 1..=300 {
            game.known.changes[1] |= 1;
            game.frame(frame, &[1, 2]);
        }
        let known = [45, 300];
        assert_eq!(game.known.lose(10), Loss::TooOld { known });
        game.known.lose_everything(|entity| entity != 2);
        assert_eq!(game.frame(301, &[1]), [(2, 0), (1, ALL)]);
        // Older frames don't matter any more.
        assert_eq!(game.known.lose(300), Loss::Handled { misplaced: 0 });
        assert_eq!(game.frame(302, &[1]), []);
    }
}
