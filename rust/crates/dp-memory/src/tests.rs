use std::alloc::{Layout, alloc, dealloc};
use std::vec::Vec;

use super::*;

/// Pools with memory from the system.
struct Checked {
    memory: Memory,
    given: Vec<(*mut u8, usize)>,
}

impl Checked {
    fn new(seed: u32) -> Self {
        Self {
            memory: Memory::new(seed),
            given: Vec::new(),
        }
    }

    fn take(&mut self, size: usize) -> *mut u8 {
        // SAFETY: the size isn't zero.
        let memory = unsafe { alloc(Layout::from_size_align(size, 16).unwrap()) };
        self.given.push((memory, size));
        memory
    }

    fn give(&mut self, memory: *mut u8) {
        // The strict mode keeps it.
        if memory.is_null() {
            return;
        }
        let i = self.given.iter().position(|&(one, _)| one == memory);
        let (_, size) = self.given.swap_remove(i.unwrap());
        // SAFETY: it comes from `take` with this size.
        unsafe { dealloc(memory, Layout::from_size_align(size, 16).unwrap()) };
    }

    fn pool(&mut self, name: &CStr, flags: c_uint) -> *mut Pool {
        let pool = self.take(POOL_SPACE).cast();
        // SAFETY: the memory is new.
        unsafe {
            self.memory
                .insert_pool(pool, name, flags, ptr::null_mut(), HERE);
        }
        pool
    }

    fn block(&mut self, pool: *mut Pool, size: usize, alignment: usize) -> *mut c_void {
        let memory = self.take(space(size, alignment).unwrap());
        // SAFETY: the memory is new, and the tests only use pools that exist.
        unsafe {
            self.memory
                .insert(memory, pool, size, alignment, HERE, Moment::default())
        }
    }

    fn free(&mut self, block: *mut Header) {
        // SAFETY: the tests only free blocks that exist.
        let memory = unsafe {
            assert_eq!(Header::damage(block, self.memory.seed()), None);
            self.memory
                .remove(block, HERE, true, Moment::default())
                .unwrap()
        };
        self.give(memory);
    }

    /// Gives everything back.
    fn end(mut self) {
        while let Some(pool) = self.memory.pools().next() {
            // SAFETY: the pool and its blocks exist, and nothing uses them.
            unsafe {
                while let Some(block) = Pool::block_after(pool, ptr::null_mut()) {
                    self.free(block);
                }
                self.memory.remove_pool(pool).unwrap();
            }
            self.give(pool.cast());
        }
        assert!(self.given.is_empty());
    }
}

const HERE: Place = Place {
    file: c"here".as_ptr(),
    line: 7,
};

/// How much there is in front of the data in diagnostic builds.
#[cfg(feature = "diagnostics")]
const FRONT: usize = EXTRA + size_of::<Header>();
/// How far the links are in front of the data.
#[cfg(feature = "diagnostics")]
const LINKS: usize = size_of::<Header>() - memory_layout()[1];

#[test]
fn blocks_are_aligned_and_apart() {
    let mut all = Checked::new(0x1234_5678);
    let pool = all.pool(c"one", 0);
    let mut blocks = Vec::new();
    for alignment in (0..13).map(|i| 1 << i) {
        for size in [1, 3, 16, 100, 5000] {
            let data = all.block(pool, size, alignment);
            assert_eq!(data.addr() % alignment, 0);
            // SAFETY: the block has this size.
            unsafe { data.cast::<u8>().write_bytes(alignment as u8, size) };
            blocks.push((data, size, alignment as u8));
        }
    }
    let memory = &all.memory;
    assert_eq!(memory.check(), Ok(()));
    for &(data, size, value) in &blocks {
        // SAFETY: as above, and all of it was written.
        let bytes = unsafe { core::slice::from_raw_parts(data.cast::<u8>(), size) };
        assert!(bytes.iter().all(|&byte| byte == value));
        assert!(memory.contains(data.addr()) && !memory.contains(data.addr() + 1));
        // SAFETY: the block exists.
        assert_eq!(unsafe { Header::size(Header::of(data)) }, size);
    }
    // The newest one comes first.
    // SAFETY: the pool and its blocks exist.
    let order: Vec<_> = unsafe { Blocks::of(pool).map(|block| Header::data(block)).collect() };
    assert!(order.iter().rev().eq(blocks.iter().map(|(data, ..)| data)));
    all.end();
}

#[test]
fn sizes_are_counted() {
    let mut all = Checked::new(1);
    let pool = all.pool(c"one", 1);
    let empty = all.memory.total();
    let data = all.block(pool, 100, 16);
    assert_eq!(all.memory.total(), empty + 100 + 16 + OVERHEAD);
    // SAFETY: the blocks and the pool exist.
    let summary = unsafe {
        for alignment in [1, 8, 4096] {
            let other = all.block(pool, 7, alignment);
            let more = 7 + alignment + OVERHEAD;
            assert_eq!(all.memory.total(), empty + 100 + 16 + OVERHEAD + more);
            all.free(Header::of(other));
        }
        all.free(Header::of(data));
        Pool::summary(pool)
    };
    assert_eq!(all.memory.total(), empty);
    assert!(summary.is_empty && summary.size == 0 && summary.flags == 1);
    all.end();
    assert!(space(usize::MAX, 16).is_none() && space(usize::MAX - 70, 16).is_none());
}

#[test]
fn overwritten_check_values_are_found() {
    let mut all = Checked::new(0x9abc_def0);
    let pool = all.pool(c"one", 0);
    let data = all.block(pool, 5, 1);
    let memory = &mut all.memory;
    // SAFETY: the pool and the block exist, and only their check values are changed.
    unsafe {
        for (place, side) in [
            (5, Side::End),
            (8, Side::End),
            (-1, Side::Front),
            (-4, Side::Front),
        ] {
            let byte = data.cast::<u8>().offset(place);
            *byte ^= 1;
            assert_eq!(Header::damage(Header::of(data), memory.seed()), Some(side));
            assert_eq!(memory.check(), Err(Violation::Block(side, HERE)));
            *byte ^= 1;
        }
        for (place, side) in [(0, Side::Front), (memory_layout()[18], Side::End)] {
            let byte = pool.cast::<u8>().add(place);
            *byte ^= 1;
            assert_eq!(memory.check(), Err(Violation::Pool(side, HERE)));
            assert_eq!(memory.remove_pool(pool), Err(Violation::Pool(side, HERE)));
            *byte ^= 1;
        }
    }
    all.end();
}

#[test]
fn pools_come_and_go() {
    let mut all = Checked::new(4);
    let long = std::ffi::CString::new([b'x'; 300]).unwrap();
    let pools = [c"one", &long, c"three"].map(|name| all.pool(name, 0));
    // SAFETY: the pool exists.
    let name = unsafe { CStr::from_ptr(Pool::name(pools[1])).to_bytes() };
    assert_eq!(name, [b'x'; NAME - 1]);
    for i in [1, 2, 0] {
        // SAFETY: the pool exists the first time, and isn't in the list the second time.
        unsafe {
            all.memory.remove_pool(pools[i]).unwrap();
            let again = all.memory.remove_pool(pools[i]);
            assert_eq!(again, Err(Violation::UnknownPool));
        }
        assert!(!all.memory.has_pool(pools[i]));
        all.give(pools[i].cast());
    }
    // SAFETY: null is in no list.
    let none = unsafe { all.memory.remove_pool(ptr::null_mut()) };
    assert_eq!(none, Err(Violation::UnknownPool));
    all.end();
}

#[test]
fn counters_follow_the_blocks() {
    let mut pools = Checked::new(7);
    let (one, two) = (pools.pool(c"one", 0), pools.pool(c"two", 0));
    let a = pools.block(one, 100, 16);
    let b = pools.block(two, 50, 1);
    let summary = |pool| {
        // SAFETY: the pools exist.
        let summary = unsafe { Pool::summary(pool) };
        (summary.size, summary.counters)
    };
    let counters = |peak, blocks, made, made_bytes| Counters {
        peak,
        blocks,
        made,
        made_bytes,
    };
    assert_eq!(pools.memory.counters(), (150, counters(150, 2, 2, 150)));
    // SAFETY: both blocks exist.
    unsafe {
        pools.free(Header::of(a));
        let c = pools.block(two, 10, 16);
        assert_eq!(summary(one), (0, counters(100, 0, 1, 100)));
        assert_eq!(summary(two), (60, counters(60, 2, 2, 60)));
        assert_eq!(pools.memory.counters(), (60, counters(150, 2, 3, 160)));
        pools.free(Header::of(b));
        pools.free(Header::of(c));
    }
    assert_eq!(pools.memory.counters(), (0, counters(150, 0, 3, 160)));
    for pool in [one, two] {
        // SAFETY: they exist and are empty.
        unsafe { pools.memory.remove_pool(pool).unwrap() };
        pools.give(pool.cast());
    }
}

#[test]
fn frames_without_allocations_are_counted() {
    let mut frames = Frames::new();
    frames.advance(0);
    frames.count(1000);
    frames.advance(3);
    assert_eq!((frames.start.blocks, frames.start.bytes), (1, 1000));
    for _ in 0..12 {
        frames.count(5);
    }
    frames.advance(4);
    frames.advance(3);
    frames.count(100);
    // The current frame isn't over.
    assert_eq!(frames.whole.all.blocks, 12);
    frames.advance(9);
    let whole = frames.whole;
    assert_eq!(whole.groups, [1, 1, 0, 0]);
    assert_eq!((whole.most.0, whole.largest.0), (3, 4));
    assert_eq!((whole.all.blocks, whole.all.bytes), (13, 160));
    // The frames 1, 2 and 5 to 8 had none.
    assert_eq!(whole.frames(9), (8, 6));
    frames.restart();
    assert_eq!(frames.recent.frames(9), (0, 0));
    for _ in 0..1000 {
        frames.count(0);
    }
    frames.advance(10);
    assert_eq!(frames.recent.groups, [0, 0, 0, 1]);
    assert_eq!(frames.recent.frames(10), (1, 0));
    assert_eq!(frames.whole.groups, [1, 1, 0, 1]);
}

#[test]
fn files_and_pools_name_the_subsystem() {
    for (file, pool, part) in [
        ("gl_rmain.c", "Renderer", "renderer"),
        ("snd_mem.rs", "sound", "sound"),
        ("fs.c", "sound", "sound"),
        ("fs.c", "Temporary Memory", "temporary"),
        ("zone.rs", "maps/stormkeep.bsp", "maps and models"),
        ("fs.c", "progs.dat", "game programs"),
        ("../../../console.c", "Zone", "console"),
        ("../../../zone.c", "sound", "sound"),
        ("prvm_edict/strings.rs", "Server Progs", "game programs"),
        ("cl_particles.c", "client (long term memory)", "renderer"),
        ("cl_main.c", "client (long term memory)", "client"),
        ("unknown.c", "unknown", "other"),
    ] {
        assert_eq!(subsystem(file, pool), part, "{file} {pool}");
    }
}

#[cfg(feature = "diagnostics")]
#[test]
fn origins_and_lifetimes_are_tracked() {
    let mut pools = Checked::new(3);
    let before = pools.pool(c"early", 0);
    let early = pools.block(before, 8, 16);
    pools.memory.tracker = Some(Tracker::default());
    let (one, two) = (pools.pool(c"one", 0), pools.pool(c"two", 0));
    let mut blocks = Vec::new();
    for (i, pool) in [one, two, one].into_iter().enumerate() {
        for alignment in [1, 8, 16, 4096] {
            let memory = pools.take(space(20, alignment).unwrap());
            let moment = Moment {
                frame: 5,
                thread: 1,
                time: 100 * i as u64,
            };
            // SAFETY: the memory is new, and the pool exists.
            let data = unsafe {
                pools
                    .memory
                    .insert(memory, pool, 20, alignment, HERE, moment)
            };
            assert_eq!(data.addr() % alignment, 0);
            blocks.push(data);
        }
    }
    let records = |pools: &Checked| pools.memory.tracker.as_ref().unwrap().records().to_vec();
    let found = records(&pools);
    assert_eq!(found.len(), 2);
    assert_eq!(
        (found[0].blocks, found[0].size, found[0].peak),
        (8, 160, 160)
    );
    assert_eq!((found[1].blocks, found[1].made_bytes), (4, 80));
    // SAFETY: all blocks exist until they are freed here.
    unsafe {
        let last = Header::origin(Header::of(blocks[11]));
        assert_eq!((last.sequence, last.place, last.moment.time), (12, 0, 200));
        for (frame, time, block) in [(6, 1300, blocks[1]), (5, 250, blocks[0])] {
            let moment = Moment {
                frame,
                thread: 1,
                time,
            };
            let memory = pools
                .memory
                .remove(Header::of(block), HERE, true, moment)
                .unwrap();
            pools.give(memory);
        }
        // This one isn't known.
        pools.free(Header::of(early));
        let found = records(&pools)[0];
        let sizes = (found.blocks, found.size, found.peak, found.made);
        assert_eq!(sizes, (6, 120, 160, 8));
        let times = (found.time, found.longest, found.same_frame);
        assert_eq!(times, (1550, 1300, 1));
        for &block in &blocks[2..] {
            pools.free(Header::of(block));
        }
    }
    for pool in [before, two, one] {
        // SAFETY: they exist and are empty.
        unsafe { pools.memory.remove_pool(pool).unwrap() };
        pools.give(pool.cast());
    }
}

#[cfg(feature = "diagnostics")]
#[test]
fn strict_mode_finds_mistakes() {
    const OTHER: Place = Place {
        file: c"sound.c".as_ptr(),
        line: 9,
    };
    let mut pools = Checked::new(11);
    let seed = pools.memory.seed();
    pools.memory.tracker = Some(Tracker::default());
    pools.memory.strict = Some(Strict::new(300, 40));
    let pool = pools.pool(c"one", 0);
    let block = |pools: &mut Checked, size, alignment| {
        let memory = pools.take(space(size, alignment).unwrap() + 40);
        // SAFETY: the memory is new, and the pool exists.
        let memory = unsafe {
            pools
                .memory
                .insert(memory, pool, size, alignment, HERE, Moment::default())
        };
        memory.cast::<u8>()
    };
    let check = |pools: &Checked, address: usize| {
        let strict = pools.memory.strict.as_ref().unwrap();
        strict.check(address, seed)
    };
    let kind = |pools: &Checked, address| check(pools, address).unwrap().kind;
    let first = block(&mut pools, 10, 1);
    let second = block(&mut pools, 100, 16);
    let third = block(&mut pools, 3, 64);
    assert!(check(&pools, second.addr()).is_none());

    // SAFETY: all these bytes are in the memory of the blocks.
    unsafe {
        // Each byte after the data and in front of it is noticed, and is right again afterwards.
        for (data, size) in [(first, 10), (second, 100), (third, 3)] {
            for i in 0..45 {
                *data.add(size + i) ^= 1;
                let mistake = check(&pools, data.addr()).unwrap();
                let damage = mistake.damage.unwrap();
                assert_eq!(mistake.kind, Kind::WrittenPastEnd);
                assert_eq!((damage.offset, damage.count), ((size + i) as isize, 1));
                assert!(mistake.repaired && mistake.block.unwrap().size == size);
                assert!(check(&pools, data.addr()).is_none());
            }
            for i in 1..=FRONT {
                // The links are only right or wrong as a whole.
                if (LINKS - 2 * size_of::<usize>() + 1..=LINKS).contains(&i) {
                    continue;
                }
                *data.sub(i) ^= 1;
                let mistake = check(&pools, data.addr()).unwrap();
                assert_eq!(mistake.kind, Kind::WrittenInFront);
                assert_eq!(mistake.damage.unwrap().offset, -(i as isize));
                assert!(mistake.repaired);
                assert!(check(&pools, data.addr()).is_none(), "{i}");
            }
        }
        second.add(105).write_bytes(1, 20);
        let damage = check(&pools, second.addr()).unwrap().damage.unwrap();
        assert_eq!((damage.count, damage.found), (20, [1; 16]));
        // Wrong links can't be repaired.
        let link = second.sub(LINKS).cast::<*mut c_void>();
        let right = link.read();
        link.write(ptr::without_provenance_mut(64));
        let mistake = check(&pools, second.addr()).unwrap();
        assert!(mistake.kind == Kind::WrittenInFront && !mistake.repaired);
        link.write(right);
        assert!(check(&pools, second.addr()).is_none());

        // An address that isn't a block, but in one.
        let mistake = check(&pools, second.addr() + 5).unwrap();
        assert_eq!(mistake.kind, Kind::NotAllocated);
        assert_eq!(mistake.block.unwrap().address, second.addr());
        assert!(check(&pools, 4096).unwrap().block.is_none());

        // Freed blocks are kept.
        let moment = Moment {
            frame: 7,
            thread: 2,
            time: 5,
        };
        let header = Header::of(second.cast());
        let memory = pools.memory.remove(header, OTHER, true, moment).unwrap();
        assert!(memory.is_null());
        assert_eq!(kind(&pools, second.addr()), Kind::FreedTwice);
        let freed = check(&pools, second.addr()).unwrap().block.unwrap().freed;
        assert_eq!(freed, Some((OTHER, moment)));
        assert_eq!(kind(&pools, second.addr() + 1), Kind::NotAllocated);
        let all = |pools: &Checked| pools.memory.check_strictly(10).unwrap();
        assert_eq!(all(&pools).1, 0);
        // The links of a freed block are checked, too, and all other bytes around it.
        for i in (1..=FRONT).map(|i| -(i as isize)).chain(100..145) {
            *second.offset(i) ^= 1;
            let (found, count) = all(&pools);
            assert_eq!((found[0].kind, count), (Kind::WrittenAfterFree, 1), "{i}");
            assert_eq!(found[0].damage.unwrap().offset, i);
            assert_eq!(all(&pools).1, 0);
        }
        *second.add(50) = 0;
        *first.add(10) ^= 1;
        let (found, count) = all(&pools);
        assert_eq!((found.len(), count), (2, 2));
        let written = found.iter().find(|one| one.kind == Kind::WrittenAfterFree);
        assert_eq!(written.unwrap().damage.unwrap().offset, 50);
        assert_eq!(all(&pools).1, 0);

        // The oldest one goes when there are too many.
        *second.add(99) = 0;
        assert!(
            pools
                .memory
                .strict
                .as_mut()
                .unwrap()
                .release(false, seed)
                .is_none()
        );
        let large = block(&mut pools, 200, 16);
        pools.free(Header::of(large.cast()));
        let strict = pools.memory.strict.as_mut().unwrap();
        assert_eq!(strict.kept(), (2, 300));
        let (memory, mistake) = strict.release(false, seed).unwrap();
        assert_eq!(mistake.unwrap().damage.unwrap().offset, 99);
        pools.give(memory);
        // The next one is still known, although it isn't at the same place of the list.
        let known = check(&pools, large.addr()).unwrap();
        assert_eq!(known.kind, Kind::FreedTwice);
        assert_eq!(known.block.unwrap().size, 200);
        let another = block(&mut pools, 1, 1);
        pools.free(Header::of(another.cast()));
        for (data, size) in [(large, 200), (another, 1)] {
            let known = check(&pools, data.addr()).unwrap();
            assert_eq!(known.kind, Kind::FreedTwice);
            assert_eq!(known.block.unwrap().size, size);
        }
        let strict = pools.memory.strict.as_mut().unwrap();
        let (memory, mistake) = strict.release(false, seed).unwrap();
        assert!(mistake.is_none() && strict.kept() == (1, 1));
        pools.give(memory);
        // Tiny blocks need more than their size: 128 bytes and the check area.
        let strict = pools.memory.strict.as_mut().unwrap();
        assert!(strict.release(false, seed).is_none());
        let another = block(&mut pools, 1, 1);
        pools.free(Header::of(another.cast()));
        let strict = pools.memory.strict.as_mut().unwrap();
        let (memory, _) = strict.release(false, seed).unwrap();
        pools.give(memory);
        let strict = pools.memory.strict.as_mut().unwrap();
        assert!(strict.release(false, seed).is_none());
        let (memory, _) = strict.release(true, seed).unwrap();
        pools.give(memory);
        // One that is too large isn't kept at all.
        let large = block(&mut pools, 301, 16);
        let header = Header::of(large.cast());
        let memory = pools.memory.remove(header, HERE, true, moment).unwrap();
        assert!(!memory.is_null());
        pools.give(memory);

        // What the tracker noticed: other parts of the engine and other threads.
        let tracker = pools.memory.tracker.as_ref().unwrap();
        let notices: Vec<_> = tracker.notices().collect();
        assert_eq!(notices.len(), 2, "{notices:?}");
        for data in [first, third] {
            pools.free(Header::of(data.cast()));
        }
        while let Some((memory, _)) = pools.memory.strict.as_mut().unwrap().release(true, seed) {
            pools.give(memory);
        }
        pools.memory.remove_pool(pool).unwrap();
    }
    pools.give(pool.cast());
}

#[cfg(feature = "diagnostics")]
#[test]
fn damaged_lists_are_found_first() {
    let mut pools = Checked::new(12);
    pools.memory.tracker = Some(Tracker::default());
    pools.memory.strict = Some(Strict::new(0, 0));
    let pool = pools.pool(c"one", 0);
    let empty = pools.pool(c"empty", 0);
    let blocks: Vec<_> = (0..20)
        .map(|_| pools.block(pool, 5, 16).cast::<u8>())
        .collect();
    let all = |pools: &Checked, most| pools.memory.check_strictly(most).unwrap();
    assert_eq!(all(&pools, 1).1, 0);
    // SAFETY: all of this is in the memory of the blocks and pools.
    unsafe {
        // Wrong links aren't followed, whatever is there.
        for most in [1, 2, 3, 30] {
            for data in &blocks {
                *data.add(6) ^= 1;
            }
            let link = blocks[10].sub(LINKS).cast::<*mut c_void>();
            let right = link.read();
            link.write(ptr::without_provenance_mut(64));
            let (found, count) = all(&pools, most);
            assert_eq!((found.len(), count), (most.min(20), 20));
            // Only this block has wrong links, so its neighbours aren't known by it.
            let broken = found.iter().filter(|one| !one.repaired).count();
            assert!(broken >= 1 && !found[0].repaired);
            assert!(found[broken..].iter().all(|one| one.repaired));
            link.write(right);
            assert_eq!(all(&pools, most).1, 0);
        }
        for (pool, is_empty) in [(pool, false), (empty, true)] {
            for i in 0..2 {
                let link = pool.byte_add(memory_layout()[8]).cast::<*mut c_void>();
                let link = link.add(i);
                let old = link.read();
                // Another block of the pool is wrong, too.
                let other = blocks[7].sub(LINKS).cast();
                for wrong in [ptr::without_provenance_mut(64), other, ptr::null_mut()] {
                    link.write(wrong);
                    let (found, _) = all(&pools, 1);
                    assert_eq!(found[0].kind, Kind::DamagedPool);
                    assert_eq!((found[0].address, found[0].repaired), (pool.addr(), false));
                    assert!(pools.memory.check_links(pool).is_some());
                }
                link.write(old);
                assert!(pools.memory.check_links(pool).is_none());
            }
            assert_eq!(Pool::summary(pool).is_empty, is_empty);
        }
    }
    assert_eq!(all(&pools, 1).1, 0);
    pools.end();
}

/// Pages that are only marked as closed, for the tests of [`Guard`].
#[cfg(feature = "diagnostics")]
mod pages {
    use super::*;
    use core::cell::RefCell;

    std::thread_local! {
        /// Where the closed pages are.
        static CLOSED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
        /// How many pages can be open.
        static LEFT: RefCell<usize> = const { RefCell::new(0) };
    }

    pub const PAGE: usize = 256;

    pub fn is_closed(address: usize) -> bool {
        CLOSED.with_borrow(|closed| closed.contains(&(address & !(PAGE - 1))))
    }

    unsafe fn open(start: *mut u8, size: usize) -> bool {
        assert!(size % PAGE == 0 && start.addr() % PAGE == 0);
        let count = size / PAGE;
        if LEFT.with_borrow(|left| *left < count) {
            return false;
        }
        LEFT.with_borrow_mut(|left| *left -= count);
        for i in 0..count {
            let page = start.addr() + i * PAGE;
            CLOSED.with_borrow_mut(|closed| {
                let place = closed.iter().position(|&one| one == page);
                closed.swap_remove(place.expect("a page is used twice"));
            });
        }
        true
    }

    unsafe fn close(start: *mut u8, size: usize) {
        LEFT.with_borrow_mut(|left| *left += size / PAGE);
        // SAFETY: the pages are open. The next block must not need what is there.
        unsafe { start.write_bytes(0x99, size) };
        CLOSED.with_borrow_mut(|closed| {
            closed.extend((0..size / PAGE).map(|i| start.addr() + i * PAGE));
        });
    }

    fn layouts(count: usize) -> [Layout; 2] {
        [
            Layout::from_size_align(count * PAGE, PAGE).unwrap(),
            Layout::array::<Page>(count).unwrap(),
        ]
    }

    /// Gives all back when nothing uses it.
    pub fn end(range: Range) {
        let [start, table] = layouts(range.count);
        // SAFETY: both are from `range`.
        unsafe {
            dealloc(range.start, start);
            dealloc(range.pages.cast(), table);
        }
    }

    /// Closed pages, of which not more than `most` can be open.
    pub fn range(count: usize, most: usize) -> Range {
        // SAFETY: the sizes aren't zero.
        let [start, table] =
            layouts(count).map(|layout| unsafe { std::alloc::alloc_zeroed(layout) });
        CLOSED.set((0..count).map(|i| start.addr() + i * PAGE).collect());
        LEFT.set(most);
        Range {
            start,
            pages: table.cast(),
            count,
            page: PAGE,
            open,
            close,
        }
    }
}

#[cfg(feature = "diagnostics")]
#[test]
fn guarded_blocks_have_their_own_pages() {
    use pages::{PAGE, is_closed};

    let mut all = Checked::new(77);
    let range = pages::range(40, 30);
    all.memory.tracker = Some(Tracker::default());
    all.memory.strict = Some(Strict::new(1000, 32));
    // SAFETY: the range is new.
    all.memory.guard = Some(unsafe { Guard::new(range, 6, b"maps,sound*") });
    let pool = all.pool(c"sound: files", 0);
    let other = all.pool(c"map", 0);
    let name = |pool| {
        // SAFETY: the pool exists.
        unsafe { Pool::summary(pool).name }
    };
    let guard = |all: &Checked, pool| all.memory.guard.as_ref().unwrap().wants(&name(pool));
    assert!(guard(&all, pool) && !guard(&all, other));

    let place = |line| Place { line, ..HERE };
    let moment = |frame| Moment {
        frame,
        ..Moment::default()
    };
    let make = |all: &mut Checked, size, alignment, line| {
        let guard = all.memory.guard.as_mut().unwrap();
        let memory = guard.take(size, alignment)?;
        // SAFETY: the memory is for this block.
        let data = unsafe {
            let place = place(line);
            all.memory
                .insert(memory, pool, size, alignment, place, moment(line as u32))
        };
        // SAFETY: the block has this size.
        unsafe { data.write_bytes(3, size) };
        Some(data)
    };
    let free = |all: &mut Checked, data, line| {
        // SAFETY: the block exists.
        unsafe {
            let (block, place) = (Header::of(data), place(line));
            assert_eq!(all.memory.check_use(data.addr()).map(|_| ()), None);
            assert_eq!(Header::damage(block, all.memory.seed()), None);
            let memory = all.memory.remove(block, place, true, moment(line as u32));
            assert!(memory.unwrap().is_null());
        }
    };
    let header = |data| {
        // SAFETY: the tests only have data of blocks.
        unsafe { Header::of(data) }
    };
    let find = |address| {
        // SAFETY: the table stays until the end.
        unsafe { look_up(&range, address) }
    };

    // The data ends as close to the closed page as the alignment allows.
    let mut line = 0;
    let mut last = 0;
    for size in [
        1,
        8,
        13,
        100,
        PAGE - FRONT,
        PAGE - FRONT + 1,
        PAGE,
        3 * PAGE + 5,
    ] {
        for alignment in [1, 2, 16, 64, PAGE] {
            line += 1;
            let data = make(&mut all, size, alignment, line).unwrap();
            assert_eq!(data.addr() % alignment.max(align_of::<Origin>()), 0);
            let end = data.addr() + size.next_multiple_of(alignment.max(align_of::<Origin>()));
            assert!(end % PAGE == 0 && is_closed(end) && !is_closed(end - 1));
            for address in [
                data.addr() - FRONT,
                data.addr(),
                end - 1,
                end,
                end + PAGE - 1,
            ] {
                let found = find(address).unwrap();
                assert_eq!(found.block.address, data.addr());
                assert_eq!((found.block.size, found.block.place.line), (size, line));
                assert!(found.block.freed.is_none());
                assert_eq!(found.pool, name(pool));
            }
            assert_eq!(all.memory.check(), Ok(()));
            // The rest of the page is checked.
            if size % alignment.max(align_of::<Origin>()) != 0 {
                // SAFETY: this is in the page of the block.
                unsafe { data.cast::<u8>().add(size).write(1) };
                let block = header(data);
                // SAFETY: the block exists.
                let damage = unsafe { Header::damage(block, all.memory.seed()) };
                assert_eq!(damage, Some(Side::End));
                let mistake = all.memory.check_use(data.addr()).unwrap();
                assert_eq!(mistake.kind, Kind::WrittenPastEnd);
                assert_eq!(mistake.damage.unwrap().offset, size as isize);
            }
            free(&mut all, data, -line);
            assert!(is_closed(data.addr()) && is_closed(end - 1));
            let mistake = all.memory.check_use(data.addr()).unwrap();
            assert_eq!(mistake.kind, Kind::FreedTwice);
            let known = mistake.block.unwrap();
            assert_eq!(known.freed, Some((place(-line), moment(-line as u32))));
            assert_eq!(known.origin.moment, moment(line as u32));
            if size > 1 {
                let mistake = all.memory.check_use(data.addr() + 1).unwrap();
                assert_eq!(mistake.kind, Kind::NotAllocated);
                assert_eq!(mistake.block.unwrap().address, data.addr());
            }
            // Addresses aren't used again at once.
            assert_ne!(data.addr(), last);
            last = data.addr();
        }
    }

    // There are limits for blocks, pages, sizes and alignments.
    let blocks: Vec<_> = (0..6).map(|i| make(&mut all, 40, 16, i).unwrap()).collect();
    assert!(make(&mut all, 40, 16, 6).is_none());
    free(&mut all, blocks[3], 1);
    assert!(make(&mut all, 40, 2 * PAGE, 6).is_none());
    assert!(make(&mut all, 10 * PAGE + 1, 16, 6).is_none());
    assert!(make(&mut all, usize::MAX, 16, 6).is_none());
    // The space between blocks is found, too.
    let large = make(&mut all, 7 * PAGE, 16, 6).unwrap();
    free(&mut all, large, 1);
    free(&mut all, blocks[0], 1);
    let large = [0, 1].map(|_| make(&mut all, 5 * PAGE, 16, 7));
    assert!(large[0].is_some() && large[1].is_some());
    assert!(make(&mut all, 5 * PAGE, 16, 7).is_none());
    assert_eq!(all.memory.guard.as_ref().unwrap().counts().0, 6);
    assert!(find(range.start.addr() + 40 * PAGE).is_none());
    assert!(find(range.start.addr() - 1).is_none());

    // Other blocks are as in the strict mode, and the pool can have both.
    let memory = all.take(space(20, 16).unwrap() + 32);
    // SAFETY: the memory is new.
    unsafe {
        let data = all.memory.insert(memory, pool, 20, 16, HERE, moment(1));
        assert_eq!(all.memory.check(), Ok(()));
        let kept = all.memory.remove(Header::of(data), HERE, true, moment(1));
        assert!(kept.unwrap().is_null());
        let (seed, strict) = (all.memory.seed(), all.memory.strict.as_mut().unwrap());
        let (memory, mistake) = strict.release(true, seed).unwrap();
        assert!(mistake.is_none());
        all.give(memory);
    }
    let (_, counters) = all.memory.counters();
    assert_eq!(counters.blocks, 6);
    all.end();
    pages::end(range);
}

/// If the system can't open pages, there is no block, and nothing is noted.
#[cfg(feature = "diagnostics")]
#[test]
fn pages_that_stay_closed_are_not_used() {
    use pages::{PAGE, is_closed};

    let range = pages::range(40, 10);
    // SAFETY: the range is new.
    let mut guard = unsafe { Guard::new(range, 6, b"*") };
    let first = guard.take(7 * PAGE, 16).unwrap();
    let next = first.addr() + 9 * PAGE;
    assert!(guard.take(3 * PAGE, 16).is_none());
    assert_eq!(guard.counts(), (1, 1));
    assert!(is_closed(next));
    // SAFETY: the table stays until the end.
    let find = |address| unsafe { look_up(&range, address) };
    assert!(find(next).is_none());
    // SAFETY: as above.
    let near = |address| unsafe { look_up_before(&range, address) };
    assert_eq!(near(next + 5 * PAGE).unwrap().block.size, 7 * PAGE);
    assert!(near(first.addr()).is_none() && near(first.addr() - 1).is_none());
    assert!(range.contains(next) && range.contains(range.start.addr()));
    assert!(!range.contains(range.start.addr() - 1));
    assert!(!range.contains(range.start.addr() + 40 * PAGE));
    let second = guard.take(20, 16).unwrap();
    assert_eq!(second.addr(), next);
    assert_eq!(guard.counts(), (2, 2));
    pages::end(range);
}
