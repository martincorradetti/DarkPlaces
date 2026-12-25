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
mod subsystem;
#[cfg(feature = "diagnostics")]
mod tracker;

use core::ffi::{CStr, c_uint, c_void};
use core::ptr;

pub use block::{
    Counters, Header, Moment, NAME, OVERHEAD, Origin, POOL_SPACE, Place, Pool, Seed, Side, Summary,
    memory_layout, space,
};
pub use frames::{Frames, GROUPS, Span, Usage};
pub use subsystem::{short, subsystem};
#[cfg(feature = "diagnostics")]
pub use tracker::{Name, Record, Tracker};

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
    /// must be a power of two. The pool must exist.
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
            let block = Header::write(memory, pool, size, alignment, place, self.seed);
            Pool::link(pool, block);
            #[cfg(feature = "diagnostics")]
            if let Some(tracker) = &mut self.tracker {
                let name = Pool::name_number(pool);
                Header::set_origin(block, tracker.add(place, name, size, moment));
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

    /// Takes a block out of its pool, and returns the memory that [`Memory::insert`] got. Its
    /// check values have to be right, see [`Header::damage`].
    ///
    /// # Safety
    ///
    /// The block must exist.
    #[cfg_attr(
        not(feature = "diagnostics"),
        expect(unused_variables, reason = "only the tracker needs the moment")
    )]
    pub unsafe fn remove(
        &mut self,
        block: *mut Header,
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
                    tracker.remove(Header::origin(block), Header::size(block), moment);
                }
                Ok(Header::unlink(block))
            } else {
                Err(Violation::NotLinked)
            }
        }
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

    /// Bytes that all pools together got from the source.
    pub fn total(&self) -> usize {
        // SAFETY: pools in the list exist.
        self.pools()
            .map(|pool| unsafe { Pool::summary(pool).real_size })
            .fold(0, usize::wrapping_add)
    }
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
pub struct Blocks {
    pool: *mut Pool,
    block: *mut Header,
}

impl Blocks {
    /// The blocks of this pool.
    ///
    /// # Safety
    ///
    /// The pool must exist and not change while this is in use.
    pub unsafe fn of(pool: *mut Pool) -> Self {
        Self {
            pool,
            block: ptr::null_mut(),
        }
    }

    /// Those that come after this block of the pool.
    ///
    /// # Safety
    ///
    /// The same, and the block must exist.
    pub unsafe fn after(pool: *mut Pool, block: *mut Header) -> Self {
        Self { pool, block }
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
