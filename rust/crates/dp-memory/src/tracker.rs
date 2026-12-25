//! Where blocks come from and how long they live.
//!
//! The tables are ordinary Rust collections. Their memory doesn't come from the pools, so that
//! they can grow while a block is allocated.

use core::ffi::{CStr, c_char};
use core::hash::{BuildHasherDefault, Hasher};
use std::collections::HashMap;
use std::vec::Vec;

use crate::block::{Moment, NAME, Origin, Place};
use crate::subsystem;

/// All blocks from one place in the code in pools with one name.
#[derive(Clone, Copy, Debug)]
pub struct Record {
    /// The place.
    pub place: Place,
    /// The number of the name of the pool.
    pub name: u32,
    /// How many blocks there are.
    pub blocks: usize,
    /// Their size together.
    pub size: usize,
    /// The most that this has been.
    pub peak: usize,
    /// How many blocks there have been.
    pub made: u64,
    /// The bytes of all those together.
    pub made_bytes: u64,
    /// How long those that were freed have existed, for all together, in nanoseconds.
    pub time: u64,
    /// The longest of these times.
    pub longest: u64,
    /// How many were freed in the frame that allocated them.
    pub same_frame: u64,
    /// The part of the engine.
    pub subsystem: &'static str,
    /// How many blocks there were at the mark, and their size together.
    pub marked: (usize, usize),
}

/// Something that C allows, but that can be a mistake.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Notice {
    /// Another subsystem freed a block.
    FreedElsewhere {
        /// The number of the record of the block.
        record: u32,
        /// Where.
        by: Place,
    },
    /// A block got another size in another pool.
    Moved {
        /// As above.
        record: u32,
        /// Where.
        by: Place,
        /// The number of the name of the new pool.
        to: u32,
    },
    /// Two threads used the same pool.
    Shared {
        /// The number of its name.
        pool: u32,
        /// The first one.
        first: u32,
        /// The other one.
        second: u32,
    },
}

/// The name of a file as text.
///
/// # Safety
///
/// It must be a constant of the program, or null.
unsafe fn text<'a>(file: *const c_char) -> &'a str {
    if file.is_null() {
        return "";
    }
    // SAFETY: the caller guarantees this.
    unsafe { CStr::from_ptr(file) }.to_str().unwrap_or("")
}

/// A name, up to a zero.
pub type Name = [c_char; NAME];

/// Good enough for a few numbers that are far apart, and fast.
#[derive(Default)]
pub(crate) struct Mix(u64);

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(byte.into());
        }
    }

    fn write_i32(&mut self, number: i32) {
        self.write_u64(number as u64);
    }

    fn write_u32(&mut self, number: u32) {
        self.write_u64(number.into());
    }

    fn write_usize(&mut self, number: usize) {
        self.write_u64(number as u64);
    }

    fn write_u64(&mut self, number: u64) {
        self.0 = (self.0.rotate_left(26) ^ number).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

pub(crate) type Table<K, V> = HashMap<K, V, BuildHasherDefault<Mix>>;
type Numbers<K> = Table<K, u32>;

/// What is known about blocks in diagnostic builds.
pub struct Tracker {
    sequence: u64,
    records: Vec<Record>,
    numbers: Numbers<(usize, u32, u32)>,
    names: Vec<Name>,
    name_numbers: Numbers<Name>,
    /// Parts of the engine by the name of a file and the number of the name of a pool.
    parts: Table<(usize, u32), &'static str>,
    notices: Table<Notice, u64>,
    /// The frame of the mark, if there is one.
    mark: Option<u32>,
}

impl Default for Tracker {
    fn default() -> Self {
        Self {
            sequence: 0,
            records: Vec::new(),
            numbers: Numbers::default(),
            // For pools from before this, which have the number 0.
            names: Vec::from([[0; NAME]]),
            name_numbers: Numbers::default(),
            parts: Table::default(),
            notices: Table::default(),
            mark: None,
        }
    }
}

impl Tracker {
    /// The number of a name of a pool.
    pub fn name_number(&mut self, name: Name) -> u32 {
        *self.name_numbers.entry(name).or_insert_with(|| {
            self.names.push(name);
            (self.names.len() - 1) as u32
        })
    }

    /// The names of pools so far.
    pub fn names(&self) -> &[Name] {
        &self.names
    }

    /// All places so far.
    pub fn records(&self) -> &[Record] {
        &self.records
    }

    /// What was noticed, and how often.
    pub fn notices(&self) -> impl Iterator<Item = (Notice, u64)> {
        self.notices.iter().map(|(&notice, &count)| (notice, count))
    }

    /// Counts a notice.
    pub fn notice(&mut self, notice: Notice) {
        *self.notices.entry(notice).or_default() += 1;
    }

    /// The part of the engine that uses this place for a pool with this name.
    ///
    /// # Safety
    ///
    /// The name of the file must be a constant of the program, or null.
    unsafe fn part(&mut self, place: Place, name: u32) -> &'static str {
        let names = &self.names;
        let key = (place.file.addr(), name);
        self.parts.entry(key).or_insert_with(|| {
            let pool: Vec<u8> = names[name as usize].iter().map(|&c| c as u8).collect();
            let pool = CStr::from_bytes_until_nul(&pool).unwrap_or_default();
            // SAFETY: the caller guarantees this.
            let file = unsafe { text(place.file) };
            subsystem(file, pool.to_str().unwrap_or(""))
        })
    }

    /// Remembers how many blocks there are now.
    pub fn set_mark(&mut self, frame: u32) {
        self.mark = Some(frame);
        for record in &mut self.records {
            record.marked = (record.blocks, record.size);
        }
    }

    /// The frame of the mark, if there is one.
    pub fn mark(&self) -> Option<u32> {
        self.mark
    }

    /// Counts a new block.
    ///
    /// # Safety
    ///
    /// The name of the file must be a constant of the program, or null.
    pub unsafe fn add(&mut self, place: Place, name: u32, size: usize, moment: Moment) -> Origin {
        let key = (place.file.addr(), place.line as u32, name);
        // SAFETY: the caller guarantees this.
        let subsystem = unsafe { self.part(place, name) };
        let number = *self.numbers.entry(key).or_insert_with(|| {
            self.records.push(Record {
                place,
                name,
                blocks: 0,
                size: 0,
                peak: 0,
                made: 0,
                made_bytes: 0,
                time: 0,
                longest: 0,
                same_frame: 0,
                subsystem,
                marked: (0, 0),
            });
            (self.records.len() - 1) as u32
        });
        let record = &mut self.records[number as usize];
        record.blocks += 1;
        record.size += size;
        record.peak = record.peak.max(record.size);
        record.made += 1;
        record.made_bytes += size as u64;
        self.sequence += 1;
        Origin {
            moment,
            sequence: self.sequence,
            place: number,
            guarded: 0,
        }
    }

    /// Counts the end of a block. Those from before this started have no number. `by` is who
    /// freed it, if it was freed by itself and not with its pool.
    ///
    /// # Safety
    ///
    /// As for [`Tracker::add`].
    pub unsafe fn remove(
        &mut self,
        origin: Origin,
        size: usize,
        by: Option<Place>,
        moment: Moment,
    ) {
        if origin.sequence == 0 {
            return;
        }
        // The number may be wrong if something wrote over it.
        let Some(record) = self.records.get_mut(origin.place as usize) else {
            return;
        };
        record.blocks = record.blocks.saturating_sub(1);
        record.size = record.size.saturating_sub(size);
        let time = moment.time.saturating_sub(origin.moment.time);
        record.time = record.time.saturating_add(time);
        record.longest = record.longest.max(time);
        record.same_frame += u64::from(moment.frame == origin.moment.frame);
        let (name, subsystem) = (record.name, record.subsystem);
        // SAFETY: the caller guarantees this.
        if let Some(by) = by.filter(|&by| unsafe { self.part(by, name) } != subsystem) {
            self.notice(Notice::FreedElsewhere {
                record: origin.place,
                by,
            });
        }
    }
}
