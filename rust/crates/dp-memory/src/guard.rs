//! Blocks with pages of their own.
//!
//! These blocks come from one large range of addresses. Each one ends at a page that nothing can
//! use, and all of its pages are closed when it is freed. Addresses are used again as late as
//! possible, because each search for free pages starts after the last block.
//!
//! What is known about the pages is in a table with one [`Page`] for each. It never moves, so
//! that [`look_up`] can read it when the program is about to crash, whoever has the lock.

use core::ffi::c_char;
use core::ptr;
use std::vec::Vec;

use crate::block::{FRONT, Moment, NAME, Origin, Place, guarded_size};
use crate::poison::allow;
use crate::strict::Known;

/// What is known about one page. Everything except for `first` is about the block that starts
/// there. All zeros is a page that was never used.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Page {
    /// The number of the first page of the block, plus one.
    first: u32,
    /// How many pages it has, with the closed one at the end.
    count: u32,
    state: u32,
    /// The name of its pool.
    name: [c_char; NAME],
    address: usize,
    size: usize,
    place: Place,
    origin: Origin,
    freed: (Place, Moment),
}

const FREE: u32 = 0;
const USED: u32 = 1;

/// The range of addresses, and how to change its pages.
#[derive(Clone, Copy)]
pub struct Range {
    /// Where it starts, which is the start of a page.
    pub start: *mut u8,
    /// One for each page, all zeros at the beginning.
    pub pages: *mut Page,
    /// How many pages there are.
    pub count: usize,
    /// The size of a page, a power of two.
    pub page: usize,
    /// Makes this many bytes usable. They can have any value. Returns whether it worked.
    pub open: unsafe fn(*mut u8, usize) -> bool,
    /// Makes them unusable, and gives their memory back.
    pub close: unsafe fn(*mut u8, usize),
}

/// What an address belongs to.
#[derive(Clone, Copy, Debug)]
pub struct Found {
    /// The block.
    pub block: Known,
    /// The name of its pool, with the zero at the end.
    pub pool: [c_char; NAME],
}

/// All blocks with pages of their own.
pub struct Guard {
    range: Range,
    /// Where the next search starts.
    next: usize,
    /// How many blocks there are now, how many there may be, and how many there have been.
    blocks: usize,
    most: usize,
    made: u64,
    /// The names of pools that get such blocks. One that ends with `*` stands for all that start
    /// like this.
    pools: Vec<Vec<u8>>,
}

impl Guard {
    /// For at most this many blocks at the same time, from pools with these names.
    ///
    /// # Safety
    ///
    /// The range must be as described there, for this only, and closed.
    pub unsafe fn new(range: Range, most: usize, pools: &[u8]) -> Self {
        Self {
            range,
            next: 0,
            blocks: 0,
            most,
            made: 0,
            pools: pools
                .split(|&byte| byte == b',')
                .map(<[u8]>::to_vec)
                .collect(),
        }
    }

    /// How many blocks there are now and how many there have been.
    pub fn counts(&self) -> (usize, u64) {
        (self.blocks, self.made)
    }

    /// Whether blocks of a pool with this name should come from here.
    pub fn wants(&self, name: &[c_char; NAME]) -> bool {
        let is_same = |pattern: &[u8]| {
            pattern
                .iter()
                .zip(name)
                .all(|(&byte, &c)| byte == c as u8 && c != 0)
        };
        self.pools.iter().any(|pattern| match &pattern[..] {
            [start @ .., b'*'] => start.len() <= NAME && is_same(start),
            all => all.len() < NAME && is_same(all) && name[all.len()] == 0,
        })
    }

    fn page(&self, number: usize) -> *mut Page {
        debug_assert!(number < self.range.count);
        // SAFETY: callers only have numbers of pages.
        unsafe { self.range.pages.add(number) }
    }

    /// The start of `count` pages that nothing uses.
    fn search(&self, count: usize) -> Option<usize> {
        // SAFETY: all pages are in the table, and `first` is a page of it.
        let used_until = |number: usize| unsafe {
            let first = (*self.page(number)).first.checked_sub(1)? as usize;
            let page = self.page(first);
            let end = first + (*page).count as usize;
            ((*page).state == USED && number < end).then_some(end)
        };
        for (mut start, end) in [
            (self.next, self.range.count),
            (0, (self.next + count).min(self.range.count)),
        ] {
            while start + count <= end {
                match (start..start + count).find_map(used_until) {
                    Some(until) => start = until,
                    None => return Some(start),
                }
            }
        }
        None
    }

    /// Memory for a block with this size and alignment, or `None` if there can't be more.
    pub fn take(&mut self, size: usize, alignment: usize) -> Option<*mut u8> {
        let page = self.range.page;
        if self.blocks >= self.most || alignment > page || size > self.range.count * page / 4 {
            return None;
        }
        let used = guarded_size(size, alignment);
        let inside = (FRONT + used).div_ceil(page);
        let first = self.search(inside + 1)?;
        // SAFETY: nothing uses these pages, and the block fits in them.
        unsafe {
            let start = self.range.start.add(first * page);
            if !(self.range.open)(start, inside * page) {
                return None;
            }
            // Older blocks were in these pages.
            allow(start, inside * page);
            for number in first..=first + inside {
                (*self.page(number)).first = first as u32 + 1;
            }
            self.page(first).write(Page {
                first: first as u32 + 1,
                count: inside as u32 + 1,
                state: USED,
                address: start.addr() + inside * page - used,
                size,
                name: [0; NAME],
                place: Place {
                    file: ptr::null(),
                    line: 0,
                },
                origin: Origin::default(),
                freed: (
                    Place {
                        file: ptr::null(),
                        line: 0,
                    },
                    Moment::default(),
                ),
            });
            self.next = (first + inside + 1) % self.range.count;
            self.blocks += 1;
            self.made += 1;
            Some(start)
        }
    }

    /// The number of the first page, if this memory is from [`Guard::take`].
    fn first(&self, memory: *mut u8) -> Option<usize> {
        let offset = memory.addr().checked_sub(self.range.start.addr())?;
        let number = offset / self.range.page;
        (number < self.range.count).then_some(number)
    }

    /// Where the data of this memory has to be, and how many bytes come after it.
    pub(crate) fn data(&self, memory: *mut u8) -> Option<(*mut u8, usize)> {
        let first = self.first(memory)?;
        // SAFETY: the page is in the table, and the data is in the same range as the memory.
        unsafe {
            let page = *self.page(first);
            let end = memory.addr() + (page.count as usize - 1) * self.range.page;
            let data = memory.add(page.address - memory.addr());
            Some((data, end - page.address - page.size))
        }
    }

    /// Notes what is known about a new block. `name` is that of its pool.
    pub(crate) fn describe(
        &mut self,
        memory: *mut u8,
        place: Place,
        origin: Origin,
        name: [c_char; NAME],
    ) {
        let Some(first) = self.first(memory) else {
            return;
        };
        // SAFETY: the page is in the table.
        unsafe {
            let page = self.page(first);
            (*page).name = name;
            (*page).place = place;
            (*page).origin = origin;
        }
    }

    /// Closes the pages of a block, if it has any. Returns whether that is so.
    ///
    /// # Safety
    ///
    /// The memory must be that of a block that nothing uses anymore.
    pub(crate) unsafe fn free(&mut self, memory: *mut u8, by: Place, moment: Moment) -> bool {
        let Some(first) = self.first(memory) else {
            return false;
        };
        // SAFETY: the page is in the table, and the last page is closed already.
        unsafe {
            let page = self.page(first);
            (*page).state = FREE;
            (*page).freed = (by, moment);
            (self.range.close)(memory, ((*page).count as usize - 1) * self.range.page);
        }
        self.blocks -= 1;
        true
    }

    /// The block that an address belongs to.
    pub fn find(&self, address: usize) -> Option<Found> {
        // SAFETY: the range and its table exist as long as this.
        unsafe { look_up(&self.range, address) }
    }
}

/// The block that an address belongs to, or belonged to when it was used last. The closed page
/// after a block belongs to it.
///
/// This only reads the table, and nothing else than it. If another thread changes the entry at
/// the same moment, some of what it says can be wrong.
///
/// # Safety
///
/// The table must exist.
pub unsafe fn look_up(range: &Range, address: usize) -> Option<Found> {
    let number = address.checked_sub(range.start.addr())? / range.page;
    if number >= range.count {
        return None;
    }
    // SAFETY: both pages are in the table.
    unsafe {
        let first = (&raw const (*range.pages.add(number)).first)
            .read_volatile()
            .checked_sub(1)? as usize;
        let page = range.pages.add(first).read_volatile();
        // Later blocks can have taken the start of an old one.
        if number >= first + page.count as usize {
            return None;
        }
        Some(Found {
            block: Known {
                address: page.address,
                size: page.size,
                place: page.place,
                origin: page.origin,
                freed: (page.state == FREE).then_some(page.freed),
            },
            pool: page.name,
        })
    }
}

/// What [`look_up`] says about the nearest page in front of the one with this address about which
/// it knows something.
///
/// # Safety
///
/// The same.
pub unsafe fn look_up_before(range: &Range, address: usize) -> Option<Found> {
    let start = range.start.addr();
    let number = (address.checked_sub(start)? / range.page).min(range.count);
    // SAFETY: the caller guarantees this.
    (0..number)
        .rev()
        .find_map(|number| unsafe { look_up(range, start + number * range.page) })
}

impl Range {
    /// Whether an address is in one of the pages.
    pub fn contains(&self, address: usize) -> bool {
        (address.wrapping_sub(self.start.addr())) / self.page < self.count
    }
}
