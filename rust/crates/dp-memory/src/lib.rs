//! The memory of the engine: blocks in named pools, which can be freed together.
//!
//! [`Memory`] has the list of pools and does what `zone.c` did. It never prints, never ends the
//! engine, doesn't lock anything and doesn't ask the system for memory: the caller does all
//! that, and reports what is wrong when nothing here is in use anymore.
//!
//! It counts blocks and bytes for each pool, for all together and for each frame. With the
//! feature `diagnostics`, it can also track where each block comes from and how long it lives.

#![no_std]

#[cfg(any(feature = "diagnostics", test))]
extern crate std;

mod block;
mod frames;
#[cfg(feature = "diagnostics")]
mod guard;
#[cfg(feature = "diagnostics")]
mod poison;
#[cfg(feature = "diagnostics")]
mod strict;
mod subsystem;
#[cfg(feature = "diagnostics")]
mod tracker;

use core::ffi::{CStr, c_uint, c_void};
use core::ptr;

#[cfg(feature = "diagnostics")]
pub use block::{AREA, Damage, FREED};
pub use block::{
    Counters, EXTRA, Header, Moment, NAME, OVERHEAD, Origin, POOL_SPACE, Place, Pool, Seed, Side,
    Summary, memory_layout, space,
};
pub use frames::{Frames, GROUPS, Span, Usage};
#[cfg(feature = "diagnostics")]
pub use guard::{Found, Guard, Page, Range, look_up, look_up_before};
#[cfg(feature = "diagnostics")]
pub use strict::{KEEP, Kind, Known, Mistake, Strict, WIDTH};
pub use subsystem::{short, subsystem};
#[cfg(feature = "diagnostics")]
pub use tracker::{Name, Notice, Record, Tracker};

/// A block or pool that isn't as it should be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Violation {
    /// The check value next to the data of a block has changed. It was allocated there.
    Block(Side, Place),
    /// The check value of a pool has changed. It was made there.
    Pool(Side, Place),
    /// The neighbours of a block don't know it.
    NotLinked,
    /// The pool isn't in the list.
    UnknownPool,
}

/// All pools.
pub struct Memory {
    /// The newest one, or null.
    pools: *mut Pool,
    seed: Seed,
    /// Changes when a block or pool goes away.
    removals: usize,
    /// Bytes that were asked for.
    size: usize,
    counters: Counters,
    /// What was allocated in which frame.
    pub frames: Frames,
    /// Where blocks come from, if that is wanted.
    #[cfg(feature = "diagnostics")]
    pub tracker: Option<Tracker>,
    /// Finds mistakes, if that is wanted. Only with a tracker.
    #[cfg(feature = "diagnostics")]
    pub strict: Option<Strict>,
    /// Gives some blocks pages of their own, if that is wanted. Only with `strict`.
    #[cfg(feature = "diagnostics")]
    pub guard: Option<Guard>,
}

impl Memory {
    /// Without any pools. The seed should be different each time.
    pub const fn new(seed: u32) -> Self {
        Self {
            pools: ptr::null_mut(),
            seed: Seed(seed),
            removals: 0,
            size: 0,
            counters: Counters {
                peak: 0,
                blocks: 0,
                made: 0,
                made_bytes: 0,
            },
            frames: Frames::new(),
            #[cfg(feature = "diagnostics")]
            tracker: None,
            #[cfg(feature = "diagnostics")]
            strict: None,
            #[cfg(feature = "diagnostics")]
            guard: None,
        }
    }

    /// The bytes in all pools that were asked for, and what has happened to all blocks.
    pub fn counters(&self) -> (usize, Counters) {
        (self.size, self.counters)
    }

    /// A number that changes when a block or pool goes away. While it is the same, all that
    /// existed still does.
    pub fn removals(&self) -> usize {
        self.removals
    }

    /// How check values are made.
    pub fn seed(&self) -> Seed {
        self.seed
    }

    /// Makes a pool out of new memory.
    ///
    /// # Safety
    ///
    /// The memory must be for this only and have [`POOL_SPACE`], and `parent` a pool or null.
    pub unsafe fn insert_pool(
        &mut self,
        memory: *mut Pool,
        name: &CStr,
        flags: c_uint,
        parent: *mut Pool,
        place: Place,
    ) {
        // SAFETY: the caller guarantees this.
        unsafe { Pool::write(memory, name, flags, parent, self.pools, place, self.seed) };
        self.pools = memory;
        #[cfg(feature = "diagnostics")]
        if let Some(tracker) = &mut self.tracker {
            // SAFETY: the pool is complete now.
            unsafe {
                let number = tracker.name_number(Pool::summary(memory).name);
                Pool::set_name_number(memory, number);
            }
        }
    }

    /// Makes a block out of new memory, and returns where its data is, which isn't set yet.
    ///
    /// # Safety
    ///
    /// The memory must be for this only and have [`space`] for the size and alignment, which
    /// must be a power of two. The pool must exist. With [`Memory::strict`], there must be as much
    /// more space as its check areas are wide. Memory from [`Guard::take`] must be for the same
    /// size and alignment.
    pub unsafe fn insert(
        &mut self,
        memory: *mut u8,
        pool: *mut Pool,
        size: usize,
        alignment: usize,
        place: Place,
        moment: Moment,
    ) -> *mut c_void {
        // SAFETY: the caller guarantees this.
        unsafe {
            Pool::count(pool, size, alignment + OVERHEAD + size);
            #[cfg(feature = "diagnostics")]
            let guarded = self.guard.as_ref().and_then(|guard| guard.data(memory));
            #[cfg(feature = "diagnostics")]
            let block = if let Some((data, rest)) = guarded {
                let parts = (memory, data, rest);
                Header::write_guarded(parts, pool, size, alignment, place, self.seed)
            } else {
                Header::write(memory, pool, size, alignment, place, self.seed)
            };
            #[cfg(not(feature = "diagnostics"))]
            let block = Header::write(memory, pool, size, alignment, place, self.seed);
            Pool::link(pool, block);
            #[cfg(feature = "diagnostics")]
            if let Some(tracker) = &mut self.tracker {
                let name = Pool::name_number(pool);
                let guarded = Header::origin(block).guarded;
                let origin = Origin {
                    guarded,
                    ..tracker.add(place, name, size, moment)
                };
                Header::set_origin(block, origin);
                Self::note_thread(tracker, pool, moment);
                if let Some(guard) = &mut self.guard {
                    guard.describe(memory, place, origin, Pool::summary(pool).name);
                }
            }
            #[cfg(feature = "diagnostics")]
            if let Some(strict) = &mut self.strict {
                strict.add(block);
            }
            self.size = self.size.wrapping_add(size);
            let counters = &mut self.counters;
            counters.peak = counters.peak.max(self.size);
            counters.blocks += 1;
            counters.made += 1;
            counters.made_bytes += size as u64;
            self.frames.advance(moment.frame);
            self.frames.count(size);
            Header::data(block)
        }
    }

    /// Notices if a pool isn't used by one thread only.
    #[cfg(feature = "diagnostics")]
    unsafe fn note_thread(tracker: &mut Tracker, pool: *mut Pool, moment: Moment) {
        // SAFETY: the caller has a pool that exists.
        unsafe {
            let first = Pool::thread(pool);
            if first == 0 {
                Pool::set_thread(pool, moment.thread);
            } else if first != moment.thread {
                tracker.notice(Notice::Shared {
                    pool: Pool::name_number(pool),
                    first,
                    second: moment.thread,
                });
            }
        }
    }

    /// Notices if a block gets another size in another pool.
    ///
    /// # Safety
    ///
    /// The block and the pool must exist.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn note_move(&mut self, block: *mut Header, to: *mut Pool, by: Place) {
        let Some(tracker) = &mut self.tracker else {
            return;
        };
        // SAFETY: the caller guarantees this.
        unsafe {
            if Header::pool(block) != to {
                tracker.notice(Notice::Moved {
                    record: Header::origin(block).place,
                    by,
                    to: Pool::name_number(to),
                });
            }
        }
    }

    /// Takes a block out of its pool, and returns the memory that [`Memory::insert`] got, or null
    /// if [`Memory::strict`] keeps it or its pages are closed. Its check values have to be right,
    /// see [`Header::damage`]. `by` says who frees it, and `alone` that it isn't freed with the whole pool.
    ///
    /// # Safety
    ///
    /// The block must exist.
    #[cfg_attr(
        not(feature = "diagnostics"),
        expect(
            unused_variables,
            reason = "only diagnostic builds need to know who it was"
        )
    )]
    pub unsafe fn remove(
        &mut self,
        block: *mut Header,
        by: Place,
        alone: bool,
        moment: Moment,
    ) -> Result<*mut u8, Violation> {
        // SAFETY: the caller guarantees this.
        unsafe {
            if Header::is_linked(block) {
                self.removals = self.removals.wrapping_add(1);
                self.size = self.size.wrapping_sub(Header::size(block));
                self.counters.blocks -= 1;
                #[cfg(feature = "diagnostics")]
                if let Some(tracker) = &mut self.tracker {
                    let (origin, size) = (Header::origin(block), Header::size(block));
                    tracker.remove(origin, size, alone.then_some(by), moment);
                    Self::note_thread(tracker, Header::pool(block), moment);
                }
                #[cfg(feature = "diagnostics")]
                if let Some(strict) = &self.strict {
                    strict.open(block);
                }
                let memory = Header::unlink(block);
                #[cfg(feature = "diagnostics")]
                if let Some(strict) = &mut self.strict {
                    if let Some(guard) = &mut self.guard {
                        if guard.free(memory, by, moment) {
                            strict.forget(block);
                            return Ok(ptr::null_mut());
                        }
                    }
                    if strict.free(block, by, moment) {
                        return Ok(ptr::null_mut());
                    }
                }
                Ok(memory)
            } else {
                Err(Violation::NotLinked)
            }
        }
    }

    /// Tests a block before it is used, and says what is wrong. Repairs it, if possible.
    /// Without [`Memory::strict`], this knows of nothing wrong.
    #[cfg(feature = "diagnostics")]
    pub fn check_use(&self, address: usize) -> Option<Mistake> {
        let mistake = self.strict.as_ref()?.check(address, self.seed)?;
        if mistake.kind != Kind::NotAllocated || mistake.block.is_some() {
            return Some(mistake);
        }
        // Freed blocks with closed pages are only known here.
        let found = self.guard.as_ref().and_then(|guard| guard.find(address));
        let block = found.map(|found| found.block);
        let block = block.filter(|block| address.wrapping_sub(block.address) < block.size);
        let is_freed = block.is_some_and(|block| block.address == address);
        Some(Mistake {
            kind: if is_freed {
                Kind::FreedTwice
            } else {
                Kind::NotAllocated
            },
            block,
            ..mistake
        })
    }

    /// Tests everything, and returns `most` mistakes and how many there are. Those that can't be
    /// repaired come first. Without [`Memory::strict`], this is `None`.
    #[cfg(feature = "diagnostics")]
    pub fn check_strictly(&self, most: usize) -> Option<(std::vec::Vec<Mistake>, usize)> {
        let strict = self.strict.as_ref()?;
        // SAFETY: pools in the list exist.
        Some(unsafe { strict.check_all(self.pools(), most, self.seed) })
    }

    /// Tests the links of a pool to its blocks. Without [`Memory::strict`], this knows of nothing
    /// wrong.
    ///
    /// # Safety
    ///
    /// The pool must exist.
    #[cfg(feature = "diagnostics")]
    pub unsafe fn check_links(&self, pool: *mut Pool) -> Option<Mistake> {
        // SAFETY: the caller guarantees this.
        unsafe { self.strict.as_ref()?.check_pool(pool) }
    }

    /// Takes a pool out of the list, so that it can be emptied and its memory given back.
    ///
    /// # Safety
    ///
    /// The pool must exist, if it is in the list.
    pub unsafe fn remove_pool(&mut self, pool: *mut Pool) -> Result<(), Violation> {
        // SAFETY: only pools of the list are looked at, and they exist.
        unsafe {
            let mut before = ptr::null_mut();
            let mut current = self.pools;
            while current != pool {
                if current.is_null() {
                    return Err(Violation::UnknownPool);
                }
                before = current;
                current = Pool::next(current);
            }
            if current.is_null() {
                return Err(Violation::UnknownPool);
            }
            self.pool_damage(pool)?;
            self.removals = self.removals.wrapping_add(1);
            let next = Pool::next(pool);
            if before.is_null() {
                self.pools = next;
            } else {
                Pool::set_next(before, next);
            }
        }
        Ok(())
    }

    /// Whether the pool is in the list. It may be any pointer.
    pub fn has_pool(&self, pool: *mut Pool) -> bool {
        self.pools().any(|other| other == pool)
    }

    /// Tests the check values of a pool.
    ///
    /// # Safety
    ///
    /// The pool must exist.
    pub unsafe fn pool_damage(&self, pool: *mut Pool) -> Result<(), Violation> {
        // SAFETY: the caller guarantees this.
        unsafe {
            match Pool::damage(pool, self.seed) {
                Some(side) => Err(Violation::Pool(side, Pool::place(pool))),
                None => Ok(()),
            }
        }
    }

    /// Tests the check values of all pools, and then of all blocks.
    pub fn check(&self) -> Result<(), Violation> {
        // SAFETY: pools in the list exist, and so do their blocks.
        unsafe {
            for pool in self.pools() {
                self.pool_damage(pool)?;
            }
            for block in self.pools().flat_map(|pool| Blocks::of(pool)) {
                if let Some(side) = Header::damage(block, self.seed) {
                    return Err(Violation::Block(side, Header::place(block)));
                }
            }
        }
        Ok(())
    }

    /// Whether a block with its data at this address exists.
    pub fn contains(&self, data: usize) -> bool {
        // SAFETY: pools in the list exist, and so do their blocks.
        self.pools()
            .any(|pool| unsafe { Self::pool_contains(pool, data) })
    }

    /// Whether a pool has a block with its data at this address.
    ///
    /// # Safety
    ///
    /// The pool must exist.
    pub unsafe fn pool_contains(pool: *mut Pool, data: usize) -> bool {
        // SAFETY: the caller guarantees this.
        unsafe { Blocks::of(pool).any(|block| Header::data(block).addr() == data) }
    }

    /// All pools, the newest one first.
    pub fn pools(&self) -> Pools<'_> {
        Pools {
            next: self.pools,
            memory: core::marker::PhantomData,
        }
    }

    /// What is known about all pools, the newest one first.
    pub fn summaries(&self) -> impl Iterator<Item = Summary> {
        // SAFETY: pools in the list exist.
        self.pools().map(|pool| unsafe { Pool::summary(pool) })
    }

    /// The pools that are a part of this one, the newest one first. It may be any pointer.
    pub fn parts(&self, of: *mut Pool) -> impl Iterator<Item = *mut Pool> {
        // SAFETY: pools in the list exist.
        self.pools()
            .filter(move |&pool| unsafe { Pool::parent(pool) } == of)
    }

    /// Notes the size of a pool that was shown last, if it is in the list.
    pub fn set_shown(&mut self, pool: *mut Pool, size: usize) {
        if let Some(pool) = self.pools().find(|&other| other == pool) {
            // SAFETY: pools in the list exist.
            unsafe { Pool::set_shown(pool, size) };
        }
    }

    /// Bytes that all pools together got from the source.
    pub fn total(&self) -> usize {
        self.summaries()
            .map(|pool| pool.real_size)
            .fold(0, usize::wrapping_add)
    }

    /// Calls something for each block with its pool, and the size and place, unless the values in
    /// front of the block are damaged.
    pub fn for_each_block(&self, mut call: impl FnMut(*mut Pool, Option<(usize, Place)>)) {
        // SAFETY: pools in the list exist, and so do their blocks.
        unsafe {
            for pool in self.pools() {
                for block in Blocks::of(pool) {
                    let damaged = Header::damage(block, self.seed) == Some(Side::Front);
                    let known = || (Header::size(block), Header::place(block));
                    call(pool, (!damaged).then(known));
                }
            }
        }
    }

    /// Copies the sizes and places of the next blocks of a pool that aren't smaller than this, and
    /// returns how many. The pool may be any pointer: there is nothing to copy if it doesn't exist,
    /// or if its list is damaged and [`Memory::strict`] can tell.
    pub fn copy_blocks(
        &self,
        pool: *mut Pool,
        smallest: usize,
        position: &mut Position,
        to: &mut [(usize, Place)],
    ) -> usize {
        let Some(pool) = self.pools().find(|&other| other == pool) else {
            return 0;
        };
        // SAFETY: the pool exists, and so do its blocks, also the last one if nothing was removed.
        unsafe {
            let (blocks, skipped) = match position.last {
                Some((block, removals)) if removals == self.removals => (Blocks { pool, block }, 0),
                _ => {
                    #[cfg(feature = "diagnostics")]
                    if self.check_links(pool).is_some() {
                        return 0;
                    }
                    (Blocks::of(pool), position.done)
                }
            };
            let blocks = blocks.filter(|&block| Header::size(block) >= smallest);
            let mut count = 0;
            for (to, block) in to.iter_mut().zip(blocks.skip(skipped)) {
                *to = (Header::size(block), Header::place(block));
                position.last = Some((block, self.removals));
                count += 1;
            }
            position.done += count;
            count
        }
    }
}

/// How far [`Memory::copy_blocks`] is in a pool.
#[derive(Default)]
pub struct Position {
    done: usize,
    /// The last block, and what [`Memory::removals`] was then.
    last: Option<(*mut Header, usize)>,
}

/// See [`Memory::pools`].
pub struct Pools<'a> {
    next: *mut Pool,
    memory: core::marker::PhantomData<&'a Memory>,
}

impl Iterator for Pools<'_> {
    type Item = *mut Pool;

    fn next(&mut self) -> Option<*mut Pool> {
        let pool = self.next;
        if pool.is_null() {
            return None;
        }
        // SAFETY: pools in the list exist, and the list can't change while this borrows it.
        self.next = unsafe { Pool::next(pool) };
        Some(pool)
    }
}

/// The blocks of a pool, the newest one first.
struct Blocks {
    pool: *mut Pool,
    block: *mut Header,
}

impl Blocks {
    /// The blocks of this pool.
    ///
    /// # Safety
    ///
    /// The pool must exist and not change while this is in use.
    unsafe fn of(pool: *mut Pool) -> Self {
        Self {
            pool,
            block: ptr::null_mut(),
        }
    }
}

impl Iterator for Blocks {
    type Item = *mut Header;

    fn next(&mut self) -> Option<*mut Header> {
        // SAFETY: the pool exists and doesn't change, and the block belongs to it.
        self.block = unsafe { Pool::block_after(self.pool, self.block) }?;
        Some(self.block)
    }
}

#[cfg(test)]
mod tests;
