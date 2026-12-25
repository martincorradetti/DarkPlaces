extern crate std;

use core::mem::size_of;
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
        let i = self.given.iter().position(|&(one, _)| one == memory);
        let (_, size) = self.given.swap_remove(i.unwrap());
        // SAFETY: it comes from `take` with this size.
        unsafe { dealloc(memory, Layout::from_size_align(size, 16).unwrap()) };
    }

    fn pool(&mut self, name: &CStr, flags: c_uint) -> *mut Pool {
        let pool = self.take(size_of::<Pool>()).cast();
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
        unsafe { self.memory.insert(memory, pool, size, alignment, HERE) }
    }

    fn free(&mut self, block: *mut Header) {
        // SAFETY: the tests only free blocks that exist.
        let memory = unsafe {
            assert_eq!(Header::damage(block, self.memory.seed()), None);
            self.memory.remove(block).unwrap()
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
fn sizes_are_counted_as_in_c() {
    let mut all = Checked::new(1);
    let pool = all.pool(c"one", 1);
    let empty = all.memory.total();
    let data = all.block(pool, 100, 16);
    assert_eq!(all.memory.total(), empty + 100 + 16 + OVERHEAD);
    // SAFETY: the block and the pool exist.
    let summary = unsafe {
        all.free(Header::of(data));
        Pool::summary(pool)
    };
    assert_eq!(all.memory.total(), empty + 16);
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
        for (place, side) in [(0, Side::Front), (212, Side::End)] {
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
