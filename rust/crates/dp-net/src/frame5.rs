//! What a server knows about what a client with one of the protocols DP5 to DP8 knows.
//! Each entity has flags for what the client needs, and a priority, which grows while it
//! waits. What was sent is remembered until the client says that it got it.

use crate::entity::EntityState;
use crate::stats;
use crate::update5::{self, VIEW_MODEL, part};

/// How many messages are remembered.
pub const LOGS: usize = 64;
/// How many entities fit in a message.
pub const LOG_ENTITIES: usize = 1024;
/// How many priorities there are, without 0 for nothing to send.
pub const PRIORITIES: usize = 32;
/// The highest priority.
const HIGHEST: u8 = PRIORITIES as u8 - 1;

/// What was sent about an entity.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Change {
    /// The entity.
    pub entity: u32,
    /// Flags from [`part`].
    pub parts: u32,
}

/// What a message had.
#[repr(C)]
#[derive(Clone, Debug)]
pub struct Log {
    /// The number of the message, or 0 if this is free.
    pub number: i32,
    /// How many entities it had.
    pub count: i32,
    /// These entities.
    pub entities: [Change; LOG_ENTITIES],
    /// Which stats it had.
    pub stats: stats::Marks,
}

impl Log {
    /// Starts the log of a message.
    pub fn start(&mut self, number: i32) {
        self.number = number;
        self.count = 0;
        self.stats = [0; stats::COUNT / 8];
    }

    /// Notes that it had a stat.
    pub fn add_stat(&mut self, stat: u8) {
        self.stats[usize::from(stat / 8)] |= 1 << (stat % 8);
    }

    /// Whether another entity fits.
    pub fn has_space(&self) -> bool {
        self.count < LOG_ENTITIES as i32
    }

    /// Adds an entity, if there is space.
    pub fn add(&mut self, change: Change) {
        if let Some(place) = self.entities.get_mut(self.count as usize) {
            *place = change;
            self.count += 1;
        }
    }

    fn entities(&self) -> &[Change] {
        let count = usize::try_from(self.count).unwrap_or(0);
        &self.entities[..count.min(LOG_ENTITIES)]
    }
}

/// The entities by priority.
#[repr(C)]
#[derive(Clone, Debug, PartialEq)]
pub struct Queues {
    counts: [i32; PRIORITIES],
    entities: [[u16; LOG_ENTITIES]; PRIORITIES],
}

impl Queues {
    /// An entity in the queue of a priority.
    pub fn get(&self, priority: usize, place: usize) -> Option<usize> {
        let is_used = place < usize::try_from(self.counts[priority]).unwrap_or(0);
        let entity = self.entities[priority].get(place);
        entity.filter(|_| is_used).map(|&entity| entity.into())
    }

    fn add(&mut self, priority: u8, entity: usize) {
        let priority = usize::from(priority);
        let count = &mut self.counts[priority];
        if let Some(place) = self.entities[priority].get_mut(*count as usize) {
            *place = entity as u16;
            *count += 1;
        }
    }
}

/// All entities, by number. Everything has the same length, but `visible`.
#[derive(Debug)]
pub struct Known<'a> {
    /// What the client needs: flags from [`part`].
    pub changes: &'a mut [u32],
    /// How urgent that is.
    pub priorities: &'a mut [u8],
    /// The last message with each entity. Nothing uses this.
    pub sent: &'a mut [i32],
    /// How they are now.
    pub states: &'a mut [EntityState],
    /// One bit for each: whether the client sees it.
    pub visible: &'a mut [u8],
}

impl Known<'_> {
    /// How many entities there is space for.
    fn count(&self) -> usize {
        self.changes.len()
    }

    fn raise(&mut self, entity: usize, priority: u8) {
        let old = &mut self.priorities[entity];
        *old = priority.max(*old);
    }

    /// Forgets the entities of a range, which aren't visible any more.
    fn forget(&mut self, entities: core::ops::Range<usize>) {
        let mut entity = entities.start;
        while entity < entities.end {
            let (byte, mask) = (entity / 8, 1 << (entity % 8));
            if self.visible[byte] == 0 {
                entity = (byte + 1) * 8; // none of these eight
                continue;
            }
            if self.visible[byte] & mask != 0 {
                self.visible[byte] &= !mask;
                self.changes[entity] = part::EVERYTHING;
                self.raise(entity, 8); // because this takes only two bytes
                self.states[entity] = EntityState {
                    number: entity as u16,
                    ..EntityState::DEFAULT
                };
            }
            entity += 1;
        }
    }

    /// Takes the states of all visible entities, by ascending number, for a message.
    pub fn see<'a>(&mut self, states: impl Iterator<Item = &'a EntityState>, message: i32) {
        let mut next = 1;
        for state in states {
            let number = usize::from(state.number);
            if next < number {
                self.forget(next..number.min(self.count()));
                next = number;
            }
            if next >= self.count() {
                return; // there is always enough space
            }
            let (byte, mask) = (next / 8, 1 << (next % 8));
            if self.visible[byte] & mask == 0 {
                self.sent[next] = message;
                self.raise(next, 4); // so that projectiles are sent at once
            }
            self.visible[byte] |= mask;
            self.changes[next] |= update5::changes(&self.states[next], state);
            self.raise(next, 1);
            self.states[next] = EntityState {
                number: next as u16,
                ..*state
            };
            next += 1;
        }
        self.forget(next..self.count());
    }

    /// Takes everything that was sent up to a message for lost, unless it was sent again
    /// later. Frees the logs of these messages, and returns which stats they had.
    pub fn lose(&mut self, logs: &mut [Log; LOGS], message: i32) -> stats::Marks {
        let mut lost = vec![0; self.count()];
        let mut lost_stats = [0; stats::COUNT / 8];
        // The order matters, and should be that of the messages, but isn't (see
        // `KNOWN_BUGS.md`).
        for log in logs.iter_mut().filter(|log| log.number != 0) {
            let is_lost = log.number <= message;
            for change in log.entities() {
                match lost.get_mut(change.entity as usize) {
                    Some(lost) if is_lost => *lost |= change.parts,
                    Some(lost) => *lost &= !change.parts,
                    None => {}
                }
            }
            for (lost, sent) in lost_stats.iter_mut().zip(&log.stats) {
                if is_lost {
                    *lost |= sent;
                } else {
                    *lost &= !sent;
                }
            }
            if is_lost {
                log.number = 0;
            }
        }

        let entities = self.changes.iter_mut().zip(&mut *self.priorities);
        for (lost, (changes, priority)) in lost.into_iter().zip(entities) {
            let new = lost & !*changes;
            if new != 0 {
                *changes |= new;
                let least = if new & part::IMPORTANT != 0 { 4 } else { 1 };
                *priority = least.max(*priority);
            }
        }
        lost_stats
    }

    /// The next priority of an entity that has to be sent.
    fn priority(&self, entity: usize, view: View) -> Result<Priority, NoSpace> {
        let fine = |priority: u8| Priority {
            priority: priority.clamp(1, HIGHEST),
            endless: None,
        };
        if entity == view.viewer {
            return Ok(fine(HIGHEST));
        }
        // It grows each time.
        let mut priority = self.priorities[entity].saturating_add(1);
        if entity <= view.players {
            priority += 1;
        }
        if self.states[entity].active != crate::entity::ACTIVE_NETWORK {
            return Ok(fine(priority + 1));
        }
        if self.changes[entity] & part::NOTICEABLE != 0 {
            priority += 1;
        }

        // Whatever it is attached to decides how near it is.
        let mut root = entity;
        let mut endless = None;
        let mut steps = 0;
        let state = loop {
            let state = self.states.get(root).ok_or(NoSpace(root))?;
            if state.flags & VIEW_MODEL != 0 {
                root = view.viewer;
            } else if state.tag_entity != 0 {
                root = state.tag_entity.into();
            } else {
                break state;
            }
            if root >= self.count() {
                return Err(NoSpace(root));
            }
            steps += 1;
            if steps == 256 {
                endless = Some(root);
                break state;
            }
        };
        let eyes = self.states.get(view.viewer).ok_or(NoSpace(view.viewer))?;
        let [x, y, z] = [0, 1, 2].map(|i| eyes.center[i] - state.center[i]);
        if f64::from(x * x + y * y + z * z).sqrt() < 1024.0 {
            priority += 1;
        }
        let priority = priority.clamp(1, HIGHEST);
        Ok(Priority { priority, endless })
    }
}

/// Who a message is for.
#[derive(Clone, Copy, Debug)]
pub struct View {
    /// The player's entity.
    pub viewer: usize,
    /// How many entities are players. They are the first ones.
    pub players: usize,
}

struct Priority {
    priority: u8,
    /// An entity that is attached to itself in some way.
    endless: Option<usize>,
}

/// An entity is attached to one that there is no space for.
struct NoSpace(usize);

/// Who has the entities.
pub trait Owner {
    /// The entities.
    fn known(&mut self) -> Known<'_>;
    /// Makes space for an entity.
    fn grow(&mut self, entity: usize);
    /// Called for an entity that is attached to itself in some way.
    fn warn(&mut self, entity: usize);
}

/// Puts all entities that have to be sent into queues. Returns whether there are any.
pub fn make_queues(owner: &mut impl Owner, queues: &mut Queues, view: View) -> bool {
    queues.counts = [0; PRIORITIES];
    let mut found = false;
    let mut entity = 0;
    while entity < owner.known().count() {
        let known = owner.known();
        let mut missing = None;
        let mut endless = None;
        while let Some(&priority) = known.priorities.get(entity) {
            if priority != 0 {
                if known.changes[entity] == 0 {
                    known.priorities[entity] = 0;
                } else {
                    if priority < HIGHEST {
                        match known.priority(entity, view) {
                            Ok(new) => {
                                known.priorities[entity] = new.priority;
                                endless = new.endless;
                            }
                            Err(NoSpace(other)) => {
                                missing = Some(other);
                                break;
                            }
                        }
                    }
                    found |= entity != 0;
                    queues.add(known.priorities[entity], entity);
                }
            }
            entity += 1;
            if endless.is_some() {
                break;
            }
        }
        if let Some(entity) = missing {
            owner.grow(entity);
        }
        if let Some(entity) = endless {
            owner.warn(entity);
        }
    }
    found
}

/// Frees the logs of all messages up to one that arrived.
pub fn acknowledge(logs: &mut [Log; LOGS], message: i32) {
    for log in logs {
        if log.number <= message {
            log.number = 0;
        }
    }
}
