//! The latest frames that were sent to a client, for protocols DP1 to DP3.
//!
//! A frame is the state of all entities that a client sees. The next one is sent
//! as the difference from the last one that arrived, so both sides have to keep
//! what may still be needed.

use crate::entity::{EntityState, MAX_ENTITIES};

/// The most frames that are kept.
pub const MAX_FRAMES: usize = 64;

/// The most entity states that are kept, in all frames together.
pub const MAX_STATES: usize = MAX_ENTITIES * 2;

/// All entities at one time (`entity_frame_t`). This is 12 MB, so it has to stay
/// where it is.
#[repr(C)]
pub struct Frame {
    /// When it was made.
    pub time: f64,
    /// Its number, or -1.
    pub number: i32,
    /// How many of the states are used.
    pub count: i32,
    first_entity: i32,
    last_entity: i32,
    /// Where the player looks from.
    pub eye: [f32; 3],
    /// The entities, by ascending number.
    pub states: [EntityState; MAX_STATES],
}

impl Frame {
    /// Starts a new frame without entities.
    pub fn clear(&mut self, eye: [f32; 3], number: i32) {
        self.time = 0.0;
        self.number = number;
        self.count = 0;
        self.eye = eye;
    }

    /// The entities.
    pub fn states(&self) -> &[EntityState] {
        let count = usize::try_from(self.count).unwrap_or(0);
        &self.states[..count.min(MAX_STATES)]
    }

    /// Adds an entity, and returns its copy.
    ///
    /// # Errors
    ///
    /// When there is no space left.
    pub fn push(&mut self, state: &EntityState) -> Result<&mut EntityState, Full> {
        let place = usize::try_from(self.count).unwrap_or(0);
        let new = self.states.get_mut(place).ok_or(Full)?;
        *new = *state;
        self.count = place as i32 + 1;
        Ok(new)
    }

    /// Adds entities that were like this at the time of the frame, too.
    ///
    /// # Errors
    ///
    /// When there isn't enough space.
    pub fn extend(&mut self, states: &[EntityState]) -> Result<(), Full> {
        let time = self.time;
        for state in states {
            self.push(state)?.time = time;
        }
        Ok(())
    }
}

/// A frame has [`MAX_STATES`] entities already.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Full;

/// Why a frame can't be added to the history: its number isn't larger than all others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Disorder {
    /// It is the same as the last one.
    Repeated,
    /// Anything else.
    Older,
}

/// Where the states of a frame are (`entity_frameinfo_t`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameInfo {
    /// When it was made.
    pub time: f64,
    /// Its number.
    pub number: i32,
    /// Its first state, and the one after its last. These only ever increase:
    /// they wrap around at [`MAX_STATES`] when they are used as an index.
    pub first: i32,
    /// See [`first`](Self::first).
    pub end: i32,
}

/// The frames that may still be needed, in order: the first part of
/// `entityframe_database_t`. This is 12 MB too.
#[repr(C)]
pub struct History {
    count: i32,
    /// The number of the last frame that a server has sent.
    pub latest: i32,
    /// The number of the last frame that the other side has received.
    pub acknowledged: i32,
    eye: [f32; 3],
    frames: [FrameInfo; MAX_FRAMES],
    states: [EntityState; MAX_STATES],
}

impl History {
    fn frames(&self) -> &[FrameInfo] {
        let count = usize::try_from(self.count).unwrap_or(0);
        &self.frames[..count.min(MAX_FRAMES)]
    }

    /// The number of the last frame, or -1.
    pub fn latest_number(&self) -> i32 {
        self.frames().last().map_or(-1, |frame| frame.number)
    }

    /// Where the player looks from.
    pub fn set_eye(&mut self, eye: [f32; 3]) {
        self.eye = eye;
    }

    /// Whether another frame with so many entities can be added.
    pub fn has_space(&self, count: usize) -> bool {
        let frames = self.frames();
        let (Some(first), Some(last)) = (frames.first(), frames.last()) else {
            return true;
        };
        let used = usize::try_from(last.end.wrapping_sub(first.first)).unwrap_or(MAX_STATES);
        used + count <= MAX_STATES && frames.len() < MAX_FRAMES
    }

    /// Adds a frame, for which there has to be space.
    ///
    /// # Errors
    ///
    /// When a later frame, or this one, is already there.
    pub fn add(&mut self, number: i32, states: &[EntityState]) -> Result<(), Disorder> {
        let [end, beginning] = self.reserve(number, states.len())?;
        let (states, rest) = states.split_at(end.len());
        end.copy_from_slice(states);
        beginning.copy_from_slice(rest);
        Ok(())
    }

    /// Adds a frame with so many entities, for which there has to be space. Returns where
    /// their states go. They continue at the beginning if there isn't enough space at the end,
    /// so there are two parts.
    ///
    /// # Errors
    ///
    /// When a later frame, or this one, is already there.
    pub fn reserve(
        &mut self,
        number: i32,
        states: usize,
    ) -> Result<[&mut [EntityState]; 2], Disorder> {
        let count = self.frames().len();
        let latest = self.frames().last().copied();
        let first = latest.map_or(0, |frame| frame.end);
        let new = &mut self.frames[count];
        new.number = number;
        // C has this limit, too. Frames of the game begin with 1.
        let mut previous = -1000;
        for frame in &self.frames[..=count] {
            if previous >= frame.number {
                return Err(if previous == number {
                    Disorder::Repeated
                } else {
                    Disorder::Older
                });
            }
            previous = frame.number;
        }
        let new = &mut self.frames[count];
        new.first = first;
        new.end = first.wrapping_add(states as i32);
        self.count = count as i32 + 1;

        let start = first.rem_euclid(MAX_STATES as i32) as usize;
        let (beginning, end) = self.states.split_at_mut(start);
        let in_end = states.min(end.len());
        Ok([&mut end[..in_end], &mut beginning[..states - in_end]])
    }

    /// The position of the first frame that isn't older than a number.
    fn position(&self, number: i32) -> usize {
        let frames = self.frames();
        frames
            .iter()
            .position(|frame| frame.number >= number)
            .unwrap_or(frames.len())
    }

    /// The other side has received a frame, so older ones aren't needed any more.
    pub fn acknowledge(&mut self, number: i32) {
        self.acknowledged = number;
        let old = self.position(number);
        let count = self.frames().len();
        self.frames.copy_within(old..count, 0);
        self.count = (count - old) as i32;
    }

    /// Copies a frame. If it isn't there, the result has no entities and the
    /// number -1.
    pub fn fetch(&self, number: i32, out: &mut Frame) {
        out.clear([0.0; 3], -1);
        let found = self.frames().get(self.position(number));
        let Some(info) = found.filter(|info| info.number == number) else {
            return;
        };
        let count = usize::try_from(info.end.wrapping_sub(info.first)).unwrap_or(0);
        let count = count.min(MAX_STATES);
        let start = info.first.rem_euclid(MAX_STATES as i32) as usize;
        // The states may continue at the beginning.
        let split = count.min(MAX_STATES - start);
        out.states[..split].copy_from_slice(&self.states[start..start + split]);
        out.states[split..count].copy_from_slice(&self.states[..count - split]);
        out.number = number;
        out.count = count as i32;
        out.eye = self.eye;
    }
}
