//! Finds blocks that aren't used as they should be.
//!
//! All blocks are in a table outside of them, so that a pointer can be looked up before anything
//! is read there. Freed blocks are kept for some time, to see whether someone still writes to
//! them.

use std::collections::VecDeque;
use std::vec::Vec;

use crate::block::{Copied, Damage, Header, Moment, Origin, Place, Pool, Seed};
use crate::tracker::Table;

/// What is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The block was freed already, and is still kept.
    FreedTwice,
    /// There is no block at this address.
    NotAllocated,
    /// Something was written in front of the data.
    WrittenInFront,
    /// Something was written after the data.
    WrittenPastEnd,
    /// Something was written into a freed block.
    WrittenAfterFree,
    /// The links of a pool to its first or last block are wrong. The address is that of the pool.
    DamagedPool,
}

/// What is known about a block.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    /// Where its data is.
    pub address: usize,
    /// The size of its data.
    pub size: usize,
    /// Where it was allocated.
    pub place: Place,
    /// When it was allocated, and the number of its record.
    pub origin: Origin,
    /// Where and when it was freed, if it was.
    pub freed: Option<(Place, Moment)>,
}

/// All that is known about something wrong.
#[derive(Clone, Copy, Debug)]
pub struct Mistake {
    /// What it is.
    pub kind: Kind,
    /// The address that someone used, or that of the block.
    pub address: usize,
    /// The block, or the one that has the address inside.
    pub block: Option<Known>,
    /// The bytes that aren't as they should be.
    pub damage: Option<Damage>,
    /// Whether everything is as it should be again, so that the engine can go on.
    pub repaired: bool,
}

/// A freed block.
struct Kept {
    header: *mut Header,
    copy: Copied,
    freed: (Place, Moment),
}

/// Kept blocks up to this size together, if nothing else is said.
pub const KEEP: usize = 64 << 20;
/// Bytes after each block that are checked, if nothing else is said.
pub const WIDTH: usize = 32;

/// All blocks, and those that were freed not long ago.
pub struct Strict {
    /// By the address of the header.
    blocks: Table<usize, (*mut Header, Copied)>,
    kept: VecDeque<Kept>,
    /// Which addresses are kept.
    kept_places: Table<usize, u64>,
    /// How many blocks have left the front of `kept`.
    gone: u64,
    kept_size: usize,
    keep: usize,
    width: usize,
}

impl Strict {
    /// Keeps freed blocks with this size together, and has check areas with this width.
    pub fn new(keep: usize, width: usize) -> Self {
        Self {
            blocks: Table::default(),
            kept: VecDeque::new(),
            kept_places: Table::default(),
            gone: 0,
            kept_size: 0,
            keep,
            width,
        }
    }

    /// The width of the check areas.
    pub fn width(&self) -> usize {
        self.width
    }

    /// How many freed blocks are kept, and their size together.
    pub fn kept(&self) -> (usize, usize) {
        (self.kept.len(), self.kept_size)
    }

    /// Notes a new block.
    ///
    /// # Safety
    ///
    /// The block must exist and have space for the check area.
    pub(crate) unsafe fn add(&mut self, header: *mut Header) {
        // SAFETY: the caller guarantees this.
        let copy = unsafe {
            let copy = Copied::new(header, self.width);
            copy.close(header);
            copy
        };
        self.blocks.insert(header.addr(), (header, copy));
    }

    /// The block with its data at this address.
    fn find(&self, address: usize) -> Option<&(*mut Header, Copied)> {
        self.blocks.get(&address.wrapping_sub(size_of::<Header>()))
    }

    fn known(header: *mut Header, copy: &Copied, freed: Option<(Place, Moment)>) -> Known {
        Known {
            address: header.addr() + size_of::<Header>(),
            size: copy.size(),
            place: copy.place(),
            origin: copy.origin(),
            freed,
        }
    }

    /// Tests a block before it is used, and says what is wrong. Repairs it, if possible.
    pub fn check(&self, address: usize, seed: Seed) -> Option<Mistake> {
        if let Some((header, copy)) = self.find(address) {
            // SAFETY: blocks in the table exist.
            return unsafe { self.check_block(*header, copy, seed) };
        }
        let mistake = |kind, block| Mistake {
            kind,
            address,
            block,
            damage: None,
            repaired: true,
        };
        let header = address.wrapping_sub(size_of::<Header>());
        if let Some(&number) = self.kept_places.get(&header) {
            let kept = &self.kept[(number - self.gone) as usize];
            let block = Self::known(kept.header, &kept.copy, Some(kept.freed));
            return Some(mistake(Kind::FreedTwice, Some(block)));
        }
        // It can be a place inside of another block. This is only done once for each mistake.
        let is_inside = |start: usize, size| (start..start + size).contains(&address);
        let all = self.blocks.values();
        let all = all.map(|(header, copy)| Self::known(*header, copy, None));
        let old = self.kept.iter();
        let old = old.map(|kept| Self::known(kept.header, &kept.copy, Some(kept.freed)));
        let block = all.chain(old).find(|one| is_inside(one.address, one.size));
        Some(mistake(Kind::NotAllocated, block))
    }

    /// # Safety
    ///
    /// The block must exist.
    unsafe fn check_block(
        &self,
        header: *mut Header,
        copy: &Copied,
        seed: Seed,
    ) -> Option<Mistake> {
        // SAFETY: the caller guarantees this, and pools exist as long as their blocks.
        unsafe {
            let known = |header| self.blocks.contains_key(&header);
            let linked = copy.is_linked(header, known);
            let damage = copy.damage(header, seed);
            if linked && damage.is_none() {
                return None;
            }
            copy.open(header);
            copy.repair(header, seed);
            copy.close(header);
            let past_end = damage.is_some_and(|damage| damage.offset >= 0);
            Some(Mistake {
                kind: if past_end && linked {
                    Kind::WrittenPastEnd
                } else {
                    Kind::WrittenInFront
                },
                address: header.addr() + size_of::<Header>(),
                block: Some(Self::known(header, copy, None)),
                damage,
                repaired: linked,
            })
        }
    }

    /// Says that a block is about to be freed, so that all of it can be used.
    ///
    /// # Safety
    ///
    /// The block must exist.
    pub(crate) unsafe fn open(&self, header: *mut Header) {
        if let Some((_, copy)) = self.blocks.get(&header.addr()) {
            // SAFETY: the caller guarantees this.
            unsafe { copy.open(header) };
        }
    }

    /// Keeps a block that was just taken out of its pool, if it isn't too large.
    ///
    /// # Safety
    ///
    /// The block must exist, but not be in a pool anymore.
    pub(crate) unsafe fn free(&mut self, header: *mut Header, by: Place, moment: Moment) -> bool {
        let Some((header, mut copy)) = self.blocks.remove(&header.addr()) else {
            return false;
        };
        if copy.size() > self.keep {
            return false;
        }
        // SAFETY: the caller guarantees this.
        unsafe {
            copy.retire(header);
            copy.close(header);
            copy.close_all(header);
        }
        let number = self.gone + self.kept.len() as u64;
        self.kept_places.insert(header.addr(), number);
        self.kept_size += copy.size();
        self.kept.push_back(Kept {
            header,
            copy,
            freed: (by, moment),
        });
        true
    }

    /// Forgets a block that was just taken out of its pool, whose pages will be closed.
    pub(crate) fn forget(&mut self, header: *mut Header) {
        self.blocks.remove(&header.addr());
    }

    /// Tests a kept block. Repairs it.
    fn check_kept(kept: &Kept, seed: Seed) -> Option<Mistake> {
        // SAFETY: kept blocks weren't given back to the system.
        let damage = unsafe {
            kept.copy.open(kept.header);
            let damage = kept.copy.damage(kept.header, seed);
            if damage.is_some() {
                kept.copy.repair(kept.header, seed);
            }
            let written = kept.copy.written(kept.header);
            if written.is_some() {
                kept.copy.fill(kept.header);
            }
            kept.copy.close(kept.header);
            kept.copy.close_all(kept.header);
            damage.or(written)
        };
        let block = Self::known(kept.header, &kept.copy, Some(kept.freed));
        damage.map(|damage| Mistake {
            kind: Kind::WrittenAfterFree,
            address: block.address,
            block: Some(block),
            damage: Some(damage),
            repaired: true,
        })
    }

    /// The oldest kept block, if they are too large together or `all` have to go: its memory,
    /// which can be given back to the system, and what was wrong with it.
    pub fn release(&mut self, all: bool, seed: Seed) -> Option<(*mut u8, Option<Mistake>)> {
        // Many tiny blocks need much more space than their data.
        let many = self.kept_size + self.kept.len() * (128 + self.width) > self.keep;
        if !many && !all {
            return None;
        }
        let kept = self.kept.pop_front()?;
        self.gone += 1;
        self.kept_size -= kept.copy.size();
        self.kept_places.remove(&kept.header.addr());
        let mistake = Self::check_kept(&kept, seed);
        // SAFETY: the block wasn't given back yet.
        unsafe { kept.copy.open(kept.header) };
        Some((kept.copy.base(), mistake))
    }

    /// Tests the links of a pool to its blocks.
    ///
    /// # Safety
    ///
    /// The pool must exist.
    pub(crate) unsafe fn check_pool(&self, pool: *mut Pool) -> Option<Mistake> {
        // SAFETY: the caller guarantees this, and blocks in the table exist.
        let linked = unsafe { Pool::is_linked(pool, |header| self.blocks.contains_key(&header)) };
        (!linked).then_some(Mistake {
            kind: Kind::DamagedPool,
            address: pool.addr(),
            block: None,
            damage: None,
            repaired: false,
        })
    }

    /// Tests everything, and returns `most` mistakes and how many there are. Those that can't be
    /// repaired come first, so that they are never left out.
    ///
    /// # Safety
    ///
    /// The pools must be all that exist.
    pub(crate) unsafe fn check_all(
        &self,
        pools: impl Iterator<Item = *mut Pool>,
        most: usize,
        seed: Seed,
    ) -> (Vec<Mistake>, usize) {
        // What comes after a damaged pool can't be trusted, so it isn't even asked for.
        let mut pools = pools;
        let mut is_right = true;
        let pools = core::iter::from_fn(|| {
            let pool = if is_right { pools.next()? } else { return None };
            // SAFETY: the caller guarantees this.
            unsafe {
                is_right = Pool::damage(pool, seed).is_none();
                Some(self.check_pool(pool))
            }
        });
        let pools = pools.flatten();
        let blocks = self.blocks.values();
        // SAFETY: blocks in the table exist.
        let blocks =
            blocks.filter_map(|(header, copy)| unsafe { self.check_block(*header, copy, seed) });
        let kept = self.kept.iter();
        let kept = kept.filter_map(|kept| Self::check_kept(kept, seed));
        let mut found = Vec::new();
        let mut count = 0;
        let mut not_repaired = 0;
        for mistake in pools.chain(blocks).chain(kept) {
            count += 1;
            let place = if mistake.repaired {
                found.len()
            } else {
                not_repaired += 1;
                not_repaired - 1
            };
            if place < most {
                found.insert(place, mistake);
                found.truncate(most);
            }
        }
        (found, count)
    }

    /// Whether a block exists.
    pub fn contains(&self, address: usize) -> bool {
        self.find(address).is_some()
    }
}
