//! Counts the memory that Rust code uses on its own, which isn't in any pool.
//!
//! Rust asks for memory at any time and in any thread, also while the pools are locked. So this
//! has no lock and no list, and can only say how much there is.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use dp_memory::Counters;

/// The allocator of the system, with counters.
pub struct Counting {
    size: AtomicUsize,
    peak: AtomicUsize,
    freed: AtomicU64,
    made: AtomicU64,
    made_bytes: AtomicU64,
}

/// What the engine uses. The tests have their own.
#[cfg_attr(not(feature = "oracle"), global_allocator)]
pub static RUST_MEMORY: Counting = Counting::new();

impl Default for Counting {
    fn default() -> Self {
        Self::new()
    }
}

impl Counting {
    /// Without any memory.
    pub const fn new() -> Self {
        Self {
            size: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            freed: AtomicU64::new(0),
            made: AtomicU64::new(0),
            made_bytes: AtomicU64::new(0),
        }
    }

    fn add(&self, size: usize) {
        let now = self.size.fetch_add(size, Relaxed) + size;
        if now > self.peak.load(Relaxed) {
            self.peak.fetch_max(now, Relaxed);
        }
        self.made.fetch_add(1, Relaxed);
        self.made_bytes.fetch_add(size as u64, Relaxed);
    }

    fn remove(&self, size: usize) {
        self.size.fetch_sub(size, Relaxed);
        self.freed.fetch_add(1, Relaxed);
    }

    /// The bytes in use, and what has happened to all blocks. The numbers can be from slightly
    /// different times.
    pub fn counters(&self) -> (usize, Counters) {
        let freed = self.freed.load(Relaxed);
        let made = self.made.load(Relaxed);
        let counters = Counters {
            peak: self.peak.load(Relaxed),
            blocks: made.saturating_sub(freed) as usize,
            made,
            made_bytes: self.made_bytes.load(Relaxed),
        };
        (self.size.load(Relaxed), counters)
    }
}

// SAFETY: the system does the work, and gets what the caller guarantees. The counters don't
// change what is returned.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as above.
        let memory = unsafe { System.alloc(layout) };
        if !memory.is_null() {
            self.add(layout.size());
        }
        memory
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as above.
        let memory = unsafe { System.alloc_zeroed(layout) };
        if !memory.is_null() {
            self.add(layout.size());
        }
        memory
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        // SAFETY: as above.
        unsafe { System.dealloc(memory, layout) };
        self.remove(layout.size());
    }

    unsafe fn realloc(&self, memory: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        // SAFETY: as above.
        let memory = unsafe { System.realloc(memory, layout, size) };
        if !memory.is_null() {
            self.remove(layout.size());
            self.add(size);
        }
        memory
    }
}
