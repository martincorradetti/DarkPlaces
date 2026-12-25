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
            for i in 1..=88 {
                // The links are only right or wrong as a whole.
                if (33..=48).contains(&i) {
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
        let link = second.sub(48).cast::<*mut c_void>();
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
        let all = |pools: &Checked| {
            let strict = pools.memory.strict.as_ref().unwrap();
            strict.check_all(10, seed)
        };
        assert_eq!(all(&pools).1, 0);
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
        let strict = pools.memory.strict.as_mut().unwrap();
        let (memory, mistake) = strict.release(false, seed).unwrap();
        assert!(mistake.is_none() && strict.kept() == (0, 0));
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
