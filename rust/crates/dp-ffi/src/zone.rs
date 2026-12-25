//! Replaces `zone.c`; declared in `zone.h`.
//!
//! The memory of the engine, in pools that can be freed together. The pools and blocks are in
//! `dp-memory`; this asks the system for memory, locks, prints and ends the engine if something
//! is wrong.
//!
//! No function of the engine is called while the lock is held or while anything refers to
//! [`STATE`]: printing can allocate memory, and has a lock of its own. So messages come before
//! or after a change, and lists are copied in pieces before they are printed.

#![cfg_attr(feature = "oracle", allow(non_snake_case))]
#![allow(non_upper_case_globals, reason = "these are the names in C")]

pub mod counting;
#[cfg(feature = "memory_diagnostics")]
mod diagnostics;
#[cfg(feature = "memory_diagnostics")]
mod guard;
mod report;
#[cfg(feature = "memory_diagnostics")]
pub use diagnostics::{MEMORY_GO_ON, MEMORY_REPORTS};

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering::Relaxed};
use std::hash::{BuildHasher, Hasher, RandomState};

use dp_memory::{
    Blocks, Memory, Moment, OVERHEAD, POOL_SPACE, Place, Seed, Side, Summary, Violation, space,
};
pub use dp_memory::{Header, Pool, memory_layout};

use crate::engine::{self, Sys_Error};
pub use crate::engine::{OwnSetting, Setting};

const FILE: &CStr = c"zone.rs";

/// `POOLFLAG_TEMP`: everything in the pool should be freed soon.
const TEMPORARY: c_uint = 1;
const BOTH: c_uint = Setting::CLIENT | Setting::SERVER;
const READ_ONLY: c_uint = 1 << 6;
const MEGABYTE: f64 = 1_048_576.0;

/// Whether to print a message for each block that is allocated or freed.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static developer_memory: OwnSetting = OwnSetting::new(
    BOTH,
    c"developer_memory",
    c"0",
    c"prints debugging information about memory allocations",
);

/// Whether to test blocks more often.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static developer_memorydebug: OwnSetting = OwnSetting::new(
    BOTH,
    c"developer_memorydebug",
    c"0",
    c"enables memory corruption checks (very slow)",
);

/// From which size on, in megabytes, to print a message for a block that is allocated.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static developer_memoryreportlargerthanmb: OwnSetting = OwnSetting::new(
    BOTH,
    c"developer_memorylargerthanmb",
    c"16",
    c"prints debugging information about memory allocations over this size",
);

/// The memory of the computer in megabytes.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static sys_memsize_physical: OwnSetting = OwnSetting::new(
    BOTH | READ_ONLY,
    c"sys_memsize_physical",
    c"",
    c"physical memory size in MB (or empty if unknown)",
);

/// The memory that a program can use, in megabytes.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static sys_memsize_virtual: OwnSetting = OwnSetting::new(
    BOTH | READ_ONLY,
    c"sys_memsize_virtual",
    c"",
    c"virtual memory size in MB (or empty if unknown)",
);

/// Whether numbers start with their highest byte in memory.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static mut mem_bigendian: bool = false;

/// The pool for things that are freed soon.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static mut tempmempool: *mut Pool = ptr::null_mut();

/// The pool for everything without one of its own.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub static mut zonemempool: *mut Pool = ptr::null_mut();

/// All pools. Only [`with`] uses it.
struct State(UnsafeCell<Memory>);

// SAFETY: `with` has the lock. Without one, the engine has no other threads.
unsafe impl Sync for State {}

static STATE: State = State(UnsafeCell::new(Memory::new(0)));
/// The seed of `STATE`. It only changes in `Memory_Init`.
static SEED: AtomicU32 = AtomicU32::new(0);
/// A mutex, or null if there can't be other threads.
static LOCK: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
/// Where the engine counts frames, or null before the start.
static FRAMES: AtomicPtr<c_uint> = AtomicPtr::new(ptr::null_mut());

unsafe extern "C" {
    fn malloc(size: usize) -> *mut c_void;
    fn free(memory: *mut c_void);
    fn atoi(text: *const c_char) -> c_int;
    fn Thread_HasThreads() -> bool;
    fn _Thread_CreateMutex(file: *const c_char, line: c_int) -> *mut c_void;
    fn _Thread_DestroyMutex(mutex: *mut c_void, file: *const c_char, line: c_int);
    fn _Thread_LockMutex(mutex: *mut c_void, file: *const c_char, line: c_int) -> c_int;
    fn _Thread_UnlockMutex(mutex: *mut c_void, file: *const c_char, line: c_int) -> c_int;
    #[cfg(windows)]
    fn Sys_Sleep(seconds: f64) -> f64;
    /// Where the engine counts frames.
    fn Bridge_FrameCounter() -> *mut c_uint;
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
    /// Adds a command for the console.
    fn Cmd_AddCommand(
        flags: c_uint,
        name: *const c_char,
        function: unsafe extern "C" fn(*mut c_void),
        description: *const c_char,
    );
}

/// Uses the pools with the lock. `work` must not call functions of the engine or this function.
fn with<R>(work: impl FnOnce(&mut Memory) -> R) -> R {
    let lock = LOCK.load(Relaxed);
    diagnostics::check_thread(!lock.is_null());
    // SAFETY: the mutex exists. Nothing else refers to the state, because all others wait for
    // the lock and `work` doesn't come back here, and because without a lock, there is only the
    // main thread.
    unsafe {
        if !lock.is_null() {
            _Thread_LockMutex(lock, FILE.as_ptr(), line!() as c_int);
        }
        let result = work(&mut *STATE.0.get());
        if !lock.is_null() {
            _Thread_UnlockMutex(lock, FILE.as_ptr(), line!() as c_int);
        }
        result
    }
}

/// The number of the frame, which other threads see a bit later.
fn frame() -> u32 {
    let frames = FRAMES.load(Relaxed);
    if frames.is_null() {
        return 0;
    }
    // SAFETY: a variable of the engine, which is only a number.
    unsafe { AtomicU32::from_ptr(frames).load(Relaxed) }
}

/// Now, as far as it is needed.
fn moment() -> Moment {
    let mut moment = Moment {
        frame: frame(),
        ..Moment::default()
    };
    diagnostics::add_to(&mut moment);
    moment
}

fn seed() -> Seed {
    Seed(SEED.load(Relaxed))
}

/// Memory from the system for `place`, or null.
fn system_memory(size: usize, place: Place) -> *mut u8 {
    // Windows can need some time to make its file for memory larger.
    let attempts = if cfg!(windows) { 500 } else { 1 };
    let mut memory = ptr::null_mut();
    for _ in 0..attempts {
        // SAFETY: this has no conditions.
        memory = unsafe { malloc(size) };
        if memory.is_null() && diagnostics::release(true, place) {
            // The freed blocks that were kept are gone now.
            // SAFETY: as above.
            memory = unsafe { malloc(size) };
        }
        if !memory.is_null() {
            break;
        }
        #[cfg(windows)]
        // SAFETY: as above.
        unsafe {
            Sys_Sleep(1000.0);
        }
    }
    if !memory.is_null() && developer_memorydebug.integer() != 0 {
        // SAFETY: the memory has this size.
        unsafe { memory.cast::<u8>().write_bytes(0xaf, size) };
    }
    memory.cast()
}

/// Shows what uses the memory, before the engine ends because there is none left. This isn't
/// done again meanwhile, because the console can need memory, too, for the file that it writes.
fn show_all() {
    static SHOWING: AtomicBool = AtomicBool::new(false);
    if SHOWING.swap(true, Relaxed) {
        return;
    }
    for smallest in [0, 1 << 30] {
        Mem_PrintList(smallest);
        Mem_PrintStats();
    }
    SHOWING.store(false, Relaxed);
}

/// For messages, if what says where something was allocated can be wrong, too.
const UNKNOWN: Place = Place {
    file: c"unknown".as_ptr(),
    line: 0,
};

/// Ends the engine because a check value of a block has changed.
///
/// # Safety
///
/// `place` must have the name of a file, and `allocated`, too, if the damage is at the end.
unsafe fn damaged_block(side: Side, allocated: Place, what: &CStr, place: Place) -> ! {
    let (side, allocated) = match side {
        Side::Front => (c"head", UNKNOWN),
        Side::End => (c"tail", allocated),
    };
    // SAFETY: the format fits the arguments, and the caller guarantees the rest.
    unsafe {
        Sys_Error(
            c"Mem_Free: trashed %s sentinel (alloc at %s:%i, %s at %s:%i)".as_ptr(),
            side.as_ptr(),
            allocated.file,
            allocated.line,
            what.as_ptr(),
            place.file,
            place.line,
        )
    }
}

/// The same for a pool.
///
/// # Safety
///
/// As above.
unsafe fn damaged_pool(function: &CStr, side: Side, made: Place, what: &CStr, place: Place) -> ! {
    let (side, made): (c_int, _) = match side {
        Side::Front => (1, UNKNOWN),
        Side::End => (2, made),
    };
    // SAFETY: as above.
    unsafe {
        Sys_Error(
            c"%s: trashed pool sentinel %i (allocpool at %s:%i, %s at %s:%i)".as_ptr(),
            function.as_ptr(),
            side,
            made.file,
            made.line,
            what.as_ptr(),
            place.file,
            place.line,
        )
    }
}

/// Allocates a block, and returns where its data is. The data is zero, or that of an old block,
/// which is freed then, as far as it fits. A size of 0 frees the old block and returns null.
/// Without a pool, it is that of the old block.
///
/// # Safety
///
/// The pool and `old` must exist or be null, the alignment must be a power of two, and `file` a
/// constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_Alloc(
    pool: *mut Pool,
    old: *mut c_void,
    size: usize,
    alignment: usize,
    file: *const c_char,
    line: c_int,
) -> *mut c_void {
    let place = Place { file, line };
    // SAFETY: the caller guarantees this, the formats fit the arguments, and the new block has
    // space for its size.
    unsafe {
        if size == 0 {
            if !old.is_null() {
                _Mem_Free(old, file, line);
            }
            return ptr::null_mut();
        }
        // If the old block doesn't exist, this is only about a new one.
        let old = if old.is_null() || diagnostics::can_use(old, place) {
            old
        } else {
            ptr::null_mut()
        };
        let pool = if !pool.is_null() {
            pool
        } else if !old.is_null() {
            Header::pool(Header::of(old))
        } else {
            Sys_Error(
                c"Mem_Alloc: pool == NULL (alloc at %s:%i)".as_ptr(),
                file,
                line,
            )
        };
        if !diagnostics::has_pool(pool, place) {
            let text = c"Mem_Alloc: there is no such pool (alloc at %s:%i)".as_ptr();
            Sys_Error(text, file, line);
        }
        let reported = developer_memoryreportlargerthanmb.value() * MEGABYTE as f32;
        if developer_memory.integer() != 0 || size as f32 >= reported {
            engine::Con_DPrintf(
                c"Mem_Alloc: pool %s, file %s:%i, size %f bytes (%f MB)\n".as_ptr(),
                Pool::name(pool),
                file,
                line,
                size as f64,
                size as f64 / MEGABYTE,
            );
        }
        let mut memory = diagnostics::guarded_memory(pool, size, alignment);
        if memory.is_null() {
            let space = space(size, alignment);
            let space = space.and_then(|space| space.checked_add(diagnostics::width()));
            memory = space.map_or(ptr::null_mut(), |space| system_memory(space, place));
        }
        if memory.is_null() {
            // What diagnostic builds need in addition isn't shown.
            let space = size.saturating_add(alignment + OVERHEAD);
            with(|_| Pool::count(pool, size, space));
            show_all();
            Sys_Error(
                c"Mem_Alloc: out of memory (alloc of size %f (%.3fMB) at %s:%i)".as_ptr(),
                space as f64,
                space as f64 / MEGABYTE,
                file,
                line,
            );
        }
        let now = moment();
        let data = with(|all| all.insert(memory, pool, size, alignment, place, now));
        let mut kept = 0;
        if !old.is_null() {
            let block = Header::of(old);
            if let Some(side) = Header::damage(block, seed()) {
                damaged_block(side, Header::place(block), c"free", place);
            }
            kept = Header::size(block).min(size);
            data.copy_from_nonoverlapping(old, kept);
            diagnostics::note_move(old, pool, place);
            _Mem_Free(old, file, line);
        }
        data.byte_add(kept).write_bytes(0, size - kept);
        data
    }
}

/// Prints that a block is freed, if the user wants to know it.
///
/// # Safety
///
/// The name must be a string, and both places must have names of files.
unsafe fn say_freed(pool: *const c_char, allocated: Place, place: Place, size: usize) {
    // SAFETY: the format fits the arguments, and the caller guarantees the rest.
    unsafe {
        engine::Con_DPrintf(
            c"Mem_Free: pool %s, alloc %s:%i, free %s:%i, size %i bytes\n".as_ptr(),
            pool,
            allocated.file,
            allocated.line,
            place.file,
            place.line,
            size as c_int,
        );
    }
}

/// Ends the engine because the neighbours of a block don't know it.
fn not_linked(place: Place) -> ! {
    // SAFETY: the format fits, and names of files are constants.
    unsafe {
        Sys_Error(
            c"Mem_Free: not allocated or double freed (free at %s:%i)".as_ptr(),
            place.file,
            place.line,
        )
    }
}

/// Frees the block with this data, `alone` or with its whole pool. Returns whether there was one.
///
/// # Safety
///
/// It must exist, unless this is the strict mode.
unsafe fn free_block(data: *mut c_void, place: Place, alone: bool) -> bool {
    if diagnostics::is_strict() {
        let was_freed = diagnostics::free_strictly(data, place, alone);
        if was_freed {
            diagnostics::release(false, place);
        }
        return was_freed;
    }
    // SAFETY: the caller guarantees this.
    unsafe {
        let block = Header::of(data);
        let allocated = Header::place(block);
        if let Some(side) = Header::damage(block, seed()) {
            damaged_block(side, allocated, c"free", place);
        }
        if developer_memory.integer() != 0 {
            let pool = Pool::name(Header::pool(block));
            say_freed(pool, allocated, place, Header::size(block));
        }
        let now = moment();
        match with(|all| all.remove(block, place, alone, now)) {
            Ok(memory) => free(memory.cast()),
            Err(_) => not_linked(place),
        }
    }
    true
}

/// Frees a block.
///
/// # Safety
///
/// It must exist or be null, and `file` be a constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_Free(data: *mut c_void, file: *const c_char, line: c_int) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        if data.is_null() {
            let text = c"Mem_Free: data == NULL (called at %s:%i)\n".as_ptr();
            engine::Con_DPrintf(text, file, line);
            return;
        }
        // The strict mode knows more about such an address.
        let test = developer_memorydebug.integer() != 0 && !diagnostics::is_strict();
        if test && !with(|all| all.contains(data.addr())) {
            let text = c"Mem_Free: data is not allocated (called at %s:%i)".as_ptr();
            Sys_Error(text, file, line);
        }
        free_block(data, Place { file, line }, true);
    }
}

/// Makes a pool.
///
/// # Safety
///
/// `name` must be a string, `parent` a pool or null, and `file` a constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_AllocPool(
    name: *const c_char,
    flags: c_uint,
    parent: *mut Pool,
    file: *const c_char,
    line: c_int,
) -> *mut Pool {
    // SAFETY: the caller guarantees this, the memory is new, and the format fits.
    unsafe {
        if developer_memorydebug.integer() != 0 {
            _Mem_CheckSentinelsGlobal(file, line);
        }
        let place = Place { file, line };
        let pool = system_memory(POOL_SPACE, place).cast::<Pool>();
        if pool.is_null() {
            show_all();
            let text = c"Mem_AllocPool: out of memory (allocpool at %s:%i)".as_ptr();
            Sys_Error(text, file, line);
        }
        let name = CStr::from_ptr(name);
        with(|all| all.insert_pool(pool, name, flags, parent, place));
        pool
    }
}

/// Frees all blocks of a pool.
///
/// # Safety
///
/// It must exist.
unsafe fn free_blocks(pool: *mut Pool, place: Place) {
    // SAFETY: the caller guarantees this.
    unsafe {
        while let Some(block) = with(|_| Pool::block_after(pool, ptr::null_mut())) {
            if !free_block(Header::data(block), place, false) {
                let text = c"The list of blocks of a pool is damaged (noticed at %s:%i)".as_ptr();
                Sys_Error(text, place.file, place.line);
            }
        }
    }
}

/// Frees a pool with its blocks and the pools that are a part of it, and sets the pointer to
/// null. Null does nothing.
///
/// # Safety
///
/// The pointer must be valid, the pool in it must exist or be null, and `file` be a constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_FreePool(pointer: *mut *mut Pool, file: *const c_char, line: c_int) {
    let place = Place { file, line };
    // SAFETY: the caller guarantees this, and the format fits the arguments.
    unsafe {
        let pool = *pointer;
        if developer_memorydebug.integer() != 0 {
            _Mem_CheckSentinelsGlobal(file, line);
        }
        if pool.is_null() {
            return;
        }
        match with(|all| all.remove_pool(pool)) {
            Ok(()) => {}
            Err(Violation::Pool(side, made)) => {
                damaged_pool(c"Mem_FreePool", side, made, c"freepool", place)
            }
            Err(_) => {
                let text = c"Mem_FreePool: pool already free (freepool at %s:%i)".as_ptr();
                Sys_Error(text, file, line)
            }
        }
        free_blocks(pool, place);
        while let Some(mut part) = with(|all| all.pools().find(|&part| Pool::parent(part) == pool))
        {
            _Mem_FreePool(&raw mut part, file, line);
        }
        free(pool.cast());
        *pointer = ptr::null_mut();
    }
}

/// Frees all blocks of a pool and of the pools that are a part of it.
///
/// # Safety
///
/// The pool must exist or be null, and `file` be a constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_EmptyPool(pool: *mut Pool, file: *const c_char, line: c_int) {
    let place = Place { file, line };
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let test = developer_memorydebug.integer() != 0;
        if test && !with(|all| all.has_pool(pool))
            || !pool.is_null() && !diagnostics::has_pool(pool, place)
        {
            let text = c"Mem_EmptyPool: pool is already free (emptypool at %s:%i)".as_ptr();
            Sys_Error(text, file, line);
        }
        if pool.is_null() {
            let text = c"Mem_EmptyPool: pool == NULL (emptypool at %s:%i)".as_ptr();
            Sys_Error(text, file, line);
        }
        if let Err(Violation::Pool(side, made)) = with(|all| all.pool_damage(pool)) {
            damaged_pool(c"Mem_EmptyPool", side, made, c"emptypool", place);
        }
        free_blocks(pool, place);
        for i in 0.. {
            let part = with(|all| {
                let mut parts = all.pools().filter(|&part| Pool::parent(part) == pool);
                parts.nth(i)
            });
            let Some(part) = part else { break };
            _Mem_EmptyPool(part, file, line);
        }
    }
}

/// Bytes that all pools together got from the system.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub extern "C" fn Mem_TotalAllocated() -> usize {
    with(|all| all.total())
}

/// Ends the engine if a check value next to the data of a block has changed.
///
/// # Safety
///
/// The block must exist or be null, and `file` be a constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_CheckSentinels(data: *mut c_void, file: *const c_char, line: c_int) {
    // SAFETY: the caller guarantees this, and the format fits the arguments.
    unsafe {
        if data.is_null() {
            let text = c"Mem_CheckSentinels: data == NULL (sentinel check at %s:%i)".as_ptr();
            Sys_Error(text, file, line);
        }
        let place = Place { file, line };
        if !diagnostics::can_use(data, place) {
            return;
        }
        let block = Header::of(data);
        if let Some(side) = Header::damage(block, seed()) {
            damaged_block(side, Header::place(block), c"sentinel check", place);
        }
    }
}

/// The same for all pools and blocks.
///
/// # Safety
///
/// `file` must be a constant.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_CheckSentinelsGlobal(file: *const c_char, line: c_int) {
    let place = Place { file, line };
    let what = c"sentinel check";
    if diagnostics::check_all(place).is_some_and(|count| count > 0) {
        // The list of a pool can be damaged if this is a part of ending the engine.
        return;
    }
    // SAFETY: the caller guarantees this, and pools and blocks have names of files.
    unsafe {
        match with(|all| all.check()) {
            Err(Violation::Pool(side, made)) => {
                damaged_pool(c"Mem_CheckSentinelsGlobal", side, made, what, place)
            }
            Err(Violation::Block(side, allocated)) => damaged_block(side, allocated, what, place),
            _ => {}
        }
    }
}

/// `Mem_CheckSentinelsGlobal`, if the user wants it.
fn check_if_wanted(line: u32) {
    if developer_memorydebug.integer() != 0 {
        // SAFETY: the name is a constant.
        unsafe { _Mem_CheckSentinelsGlobal(FILE.as_ptr(), line as c_int) };
    }
}

/// Whether a pool has a block with this data. Null stands for all pools.
///
/// # Safety
///
/// The pool must exist or be null. The data can be anything.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_IsAllocated(pool: *mut Pool, data: *const c_void) -> bool {
    with(|all| {
        if pool.is_null() {
            all.contains(data.addr())
        } else {
            // SAFETY: the caller guarantees this.
            unsafe { Memory::pool_contains(pool, data.addr()) }
        }
    })
}

/// A copy of a string, or null for null.
///
/// # Safety
///
/// As for [`_Mem_Alloc`], and `text` must be a string or null.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn _Mem_strdup(
    pool: *mut Pool,
    text: *const c_char,
    file: *const c_char,
    line: c_int,
) -> *mut c_char {
    if text.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: the caller guarantees this, and the block has space for all of the string.
    unsafe {
        let size = CStr::from_ptr(text).count_bytes() + 1;
        let copy = _Mem_Alloc(pool, ptr::null_mut(), size, 1, file, line).cast::<c_char>();
        copy.copy_from_nonoverlapping(text, size);
        copy
    }
}

/// What is known about each pool, the newest one first. Pools can come and go meanwhile.
fn summaries() -> impl Iterator<Item = Summary> {
    // The last one, and the one that came after it, which is used if the last one is gone.
    let mut known = [ptr::null_mut(); 2];
    (0..).map_while(move |number| {
        with(|all| {
            let place = |pool| all.pools().position(|other| other == pool);
            let next = place(known[0]).map(|place| place + 1);
            let number = next.or_else(|| place(known[1])).unwrap_or(number);
            let mut pools = all.pools().skip(number);
            let pool = pools.next()?;
            known = [pool, pools.next().unwrap_or(ptr::null_mut())];
            // SAFETY: pools in the list exist.
            Some(unsafe { Pool::summary(pool) })
        })
    })
}

/// Blocks at once that are copied to print them.
const PIECE: usize = 256;

/// Prints the blocks of a pool from this size on. It may go away meanwhile.
fn print_blocks(pool: *mut Pool, smallest: usize) {
    let mut done = 0;
    // The last block that was printed, and what `removals` was then.
    let mut last = None;
    loop {
        let mut piece = [(0, ptr::null::<c_char>(), 0); PIECE];
        let count = with(|all| {
            if !all.has_pool(pool) {
                return 0;
            }
            // SAFETY: the pool exists, and so does the last block if nothing was removed.
            let (blocks, skipped) = unsafe {
                match last {
                    Some((block, removals)) if removals == all.removals() => {
                        (Blocks::after(pool, block), 0)
                    }
                    _ => (Blocks::of(pool), done),
                }
            };
            // SAFETY: the blocks of a pool exist.
            let blocks = blocks.filter(|&block| unsafe { Header::size(block) } >= smallest);
            let mut count = 0;
            for (to, block) in piece.iter_mut().zip(blocks.skip(skipped)) {
                // SAFETY: as above.
                let (size, place) = unsafe { (Header::size(block), Header::place(block)) };
                *to = (size, place.file, place.line);
                last = Some((block, all.removals()));
                count += 1;
            }
            count
        });
        for &(size, file, line) in &piece[..count] {
            let text = c"%10lu bytes allocated at %s:%i\n".as_ptr();
            // SAFETY: the format fits the arguments, and names of files are constants.
            unsafe { engine::Con_Printf(text, size as c_ulong, file, line) };
        }
        done += count;
        if count < PIECE {
            return;
        }
    }
}

/// Prints how much memory is in use, and what is left in pools for things that are freed soon.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub extern "C" fn Mem_PrintStats() {
    check_if_wanted(line!());
    let (mut count, mut size, mut real_size) = (0_usize, 0_usize, 0_usize);
    with(|all| {
        for pool in all.pools() {
            // SAFETY: pools in the list exist.
            let summary = unsafe { Pool::summary(pool) };
            count += 1;
            size = size.wrapping_add(summary.size);
            real_size = real_size.wrapping_add(summary.real_size);
        }
    });
    // SAFETY: the formats fit the arguments.
    unsafe {
        engine::Con_Printf(
            c"%lu memory pools, totalling %lu bytes (%.3fMB)\n".as_ptr(),
            count as c_ulong,
            size as c_ulong,
            size as f64 / MEGABYTE,
        );
        engine::Con_Printf(
            c"total allocated size: %lu bytes (%.3fMB)\n".as_ptr(),
            real_size as c_ulong,
            real_size as f64 / MEGABYTE,
        );
    }
    for pool in summaries() {
        if pool.flags & TEMPORARY == 0 || pool.is_empty {
            continue;
        }
        // SAFETY: as above.
        unsafe {
            engine::Con_Printf(
                c"^3Memory pool %p has sprung a leak totalling %lu bytes (%.3fMB)!  Listing contents...\n"
                    .as_ptr(),
                pool.pool,
                pool.size as c_ulong,
                pool.size as f64 / MEGABYTE,
            );
            print_blocks(pool.pool, 0);
        }
    }
}

/// Prints all pools, and their blocks from this size on.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub extern "C" fn Mem_PrintList(smallest: usize) {
    check_if_wanted(line!());
    // SAFETY: a string.
    unsafe { engine::Con_Print(c"memory pool list:\nsize    name\n".as_ptr()) };
    for pool in summaries() {
        let kilobytes = |size: usize| (size.wrapping_add(1023) / 1024) as c_ulong;
        // SAFETY: as above, and the format fits the arguments.
        unsafe {
            engine::Con_Printf(
                c"%10luk (%10luk actual) %s (%+li byte change) %s\n".as_ptr(),
                kilobytes(pool.size),
                kilobytes(pool.real_size),
                pool.name.as_ptr(),
                pool.size.wrapping_sub(pool.shown_size) as c_long,
                if pool.flags & TEMPORARY != 0 {
                    c"TEMP".as_ptr()
                } else {
                    c"".as_ptr()
                },
            );
            with(|all| {
                if all.has_pool(pool.pool) {
                    Pool::set_shown(pool.pool, pool.size);
                }
            });
            print_blocks(pool.pool, smallest);
        }
    }
}

/// `memlist`, with the size from which on it shows blocks, in kilobytes.
unsafe extern "C" fn list(command: *mut c_void) {
    // SAFETY: the engine calls this for a command, and the arguments are strings.
    unsafe {
        match Bridge_ArgumentCount(command) {
            1 => Mem_PrintList(1 << 30),
            2 => {
                let kilobytes = atoi(Bridge_Argument(command, 1));
                Mem_PrintList(kilobytes.wrapping_mul(1024) as usize);
            }
            _ => {
                let text = c"MemList_f: unrecognized options\nusage: memlist [all]\n";
                engine::Con_Print(text.as_ptr());
                return;
            }
        }
    }
    Mem_PrintStats();
}

/// `memstats`.
unsafe extern "C" fn stats(_command: *mut c_void) {
    check_if_wanted(line!());
    Mem_PrintStats();
}

/// Makes the first two pools.
///
/// # Safety
///
/// Only the main thread may call this, once, before everything else.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Memory_Init() {
    // SAFETY: nothing else uses these yet.
    unsafe {
        mem_bigendian = cfg!(target_endian = "big");
        // C code used a number of this sequence. Others depend on what comes next.
        engine::rand();
        let seed = RandomState::new().build_hasher().finish() as u32;
        SEED.store(seed, Relaxed);
        diagnostics::set_main_thread();
        with(|all| *all = Memory::new(seed));
        FRAMES.store(Bridge_FrameCounter(), Relaxed);
        diagnostics::start();
        let file = FILE.as_ptr();
        let none = ptr::null_mut();
        let (temporary, zone) = (c"Temporary Memory".as_ptr(), c"Zone".as_ptr());
        tempmempool = _Mem_AllocPool(temporary, TEMPORARY, none, file, line!() as c_int);
        zonemempool = _Mem_AllocPool(zone, 0, none, file, line!() as c_int);
        if Thread_HasThreads() {
            LOCK.store(_Thread_CreateMutex(file, line!() as c_int), Relaxed);
        }
    }
}

/// Removes the lock. The pools stay, because the system frees them faster.
///
/// # Safety
///
/// Only the main thread may call this, when there are no others anymore.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Memory_Shutdown() {
    diagnostics::check_all(Place {
        file: FILE.as_ptr(),
        line: line!() as c_int,
    });
    diagnostics::at_end();
    let lock = LOCK.swap(ptr::null_mut(), Relaxed);
    if !lock.is_null() {
        // SAFETY: nothing uses it anymore.
        unsafe { _Thread_DestroyMutex(lock, FILE.as_ptr(), line!() as c_int) };
    }
}

/// Adds the commands and settings, and finds out how much memory there is.
///
/// # Safety
///
/// Only the main thread may call this, once.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Memory_Init_Commands() {
    // SAFETY: C strings, and functions that can always be called for a command.
    unsafe {
        Cmd_AddCommand(
            BOTH,
            c"memstats".as_ptr(),
            stats,
            c"prints memory system statistics".as_ptr(),
        );
        Cmd_AddCommand(BOTH, c"memlist".as_ptr(), list, c"prints memory pool information (or if used as memlist 5 lists individual allocations of 5K or larger, 0 lists all allocations)".as_ptr());
    }
    report::add_commands();
    diagnostics::announce();
    developer_memory.register();
    developer_memorydebug.register();
    developer_memoryreportlargerthanmb.register();
    sys_memsize_physical.register();
    sys_memsize_virtual.register();
    computer::measure();
}

/// What `diagnostics.rs` does, in builds without it.
#[cfg(not(feature = "memory_diagnostics"))]
mod diagnostics {
    use core::ffi::c_void;

    use dp_memory::{Moment, Place, Pool};

    use super::{argument, engine};

    pub fn add_to(_moment: &mut Moment) {}

    pub fn width() -> usize {
        0
    }

    pub unsafe fn guarded_memory(_pool: *mut Pool, _size: usize, _alignment: usize) -> *mut u8 {
        core::ptr::null_mut()
    }

    pub fn set_main_thread() {}

    pub fn start() {}

    pub fn announce() {
        if argument(c"-memdebug").is_some_and(|mode| mode != b"count") {
            let text = c"^3-memdebug only works in builds with DP_ALLOC_DIAG=1\n";
            // SAFETY: a string.
            unsafe { engine::Con_Print(text.as_ptr()) };
        }
    }

    pub fn check_thread(_has_lock: bool) {}

    pub fn can_use(_data: *mut c_void, _place: Place) -> bool {
        true
    }

    pub fn has_pool(_pool: *mut Pool, _place: Place) -> bool {
        true
    }

    pub fn is_strict() -> bool {
        false
    }

    pub fn free_strictly(_data: *mut c_void, _place: Place, _alone: bool) -> bool {
        true
    }

    pub fn more_space() -> usize {
        0
    }

    pub unsafe fn note_move(_old: *mut c_void, _to: *mut Pool, _by: Place) {}

    pub fn release(_all_blocks: bool, _place: Place) -> bool {
        false
    }

    pub fn check_all(_place: Place) -> Option<usize> {
        None
    }

    pub fn mode() -> &'static str {
        "count"
    }

    pub fn summary() -> Option<String> {
        None
    }

    pub fn at_end() {}
}

/// What comes after an argument when the engine is started.
fn argument(name: &CStr) -> Option<&'static [u8]> {
    // SAFETY: a string that exists as long as the engine.
    engine::argument(name).map(|mode| unsafe { CStr::from_ptr(mode) }.to_bytes())
}

/// How much memory the computer has.
#[cfg(not(windows))]
mod computer {
    use super::{sys_memsize_physical, sys_memsize_virtual};

    pub fn measure() {
        // What a program can use, if nothing else is known.
        let limit = if cfg!(target_pointer_width = "32") {
            2048.0
        } else {
            268_435_456.0
        };
        sys_memsize_virtual.change(limit);
        // Linux has this, and BSD can have it.
        let Ok(text) = std::fs::read_to_string("/proc/meminfo") else {
            return;
        };
        for line in text.lines() {
            let mut words = line.split_ascii_whitespace();
            let (Some(name), Some(value)) = (words.next(), words.next()) else {
                continue;
            };
            let megabytes = value.parse().unwrap_or(0.0) / 1024.0;
            if name == "MemTotal:" {
                sys_memsize_physical.change(megabytes as f32);
            } else if name == "SwapTotal:" {
                let all = megabytes + f64::from(sys_memsize_physical.value());
                sys_memsize_virtual.change(all.min(sys_memsize_virtual.value().into()) as f32);
            }
        }
    }
}

/// The same on Windows.
#[cfg(windows)]
mod computer {
    use super::{MEGABYTE, sys_memsize_physical, sys_memsize_virtual};

    /// `MEMORYSTATUSEX`.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        size: u32,
        load: u32,
        physical: u64,
        free_physical: u64,
        page_file: u64,
        free_page_file: u64,
        address_space: u64,
        free_address_space: u64,
        free_extended: u64,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }

    pub fn measure() {
        // What a program can use, if nothing else is known.
        let limit = if cfg!(target_pointer_width = "32") {
            2048.0
        } else {
            8_388_608.0
        };
        sys_memsize_virtual.change(limit);
        let mut status = Status {
            size: size_of::<Status>() as u32,
            ..Status::default()
        };
        // SAFETY: a structure of this kind that knows its size.
        if unsafe { GlobalMemoryStatusEx(&mut status) } != 0 {
            sys_memsize_physical.change((status.physical as f64 / MEGABYTE) as f32);
            let all = status.address_space as f64 / MEGABYTE;
            sys_memsize_virtual.change(all.min(sys_memsize_virtual.value().into()) as f32);
        }
    }
}

/// `memexpandablearray_array_t`: records, and for each whether it is in use.
#[repr(C)]
pub struct Records {
    data: *mut u8,
    used: *mut bool,
    /// How many are in use.
    pub used_count: usize,
}

/// `memexpandablearray_t`: records that stay where they are when there are more.
#[repr(C)]
pub struct Array {
    pool: *mut Pool,
    record_size: usize,
    /// How many records are allocated at once.
    pub piece: usize,
    count: usize,
    space: usize,
    /// Where the records are.
    pub pieces: *mut Records,
}

/// Prepares an array without records.
///
/// # Safety
///
/// `array` must be writable, and the pool must exist as long as the array is used.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_ExpandableArray_NewArray(
    array: *mut Array,
    pool: *mut Pool,
    record_size: usize,
    piece: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        array.write(Array {
            pool,
            record_size,
            piece: piece as usize,
            count: 0,
            space: 0,
            pieces: ptr::null_mut(),
        });
    }
}

/// Frees all records of an array. It can't be used anymore.
///
/// # Safety
///
/// The array must be valid.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_ExpandableArray_FreeArray(array: *mut Array) {
    // SAFETY: the caller guarantees this, and all zeros is an array.
    unsafe {
        if (*array).space != 0 {
            for i in 0..(*array).count {
                let data = (*(*array).pieces.add(i)).data;
                _Mem_Free(data.cast(), FILE.as_ptr(), line!() as c_int);
            }
            _Mem_Free((*array).pieces.cast(), FILE.as_ptr(), line!() as c_int);
        }
        array.write_bytes(0, 1);
    }
}

/// Cleared memory for an array.
///
/// # Safety
///
/// The array must be valid.
unsafe fn allocate_for(array: *mut Array, size: usize, line: u32) -> *mut c_void {
    // SAFETY: the caller guarantees this.
    unsafe {
        let pool = (*array).pool;
        let alignment = align_of::<MostAligned>();
        _Mem_Alloc(
            pool,
            ptr::null_mut(),
            size,
            alignment,
            FILE.as_ptr(),
            line as c_int,
        )
    }
}

/// `max_align_t`.
#[repr(align(16))]
struct MostAligned;

/// A cleared record, the first one that isn't in use.
///
/// # Safety
///
/// The array must be valid.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_ExpandableArray_AllocRecord(array: *mut Array) -> *mut c_void {
    // SAFETY: the caller guarantees this. There is space for `space` pieces, `count` of them
    // have records, and each has space for `piece` records and as many flags.
    unsafe {
        let Array {
            record_size, piece, ..
        } = *array;
        for i in 0.. {
            if i == (*array).count {
                if i == (*array).space {
                    let old = (*array).pieces;
                    let space = (i * 2).max(128);
                    let size = space * size_of::<Records>();
                    let pieces = allocate_for(array, size, line!()).cast::<Records>();
                    if !old.is_null() {
                        pieces.copy_from_nonoverlapping(old, i);
                        _Mem_Free(old.cast(), FILE.as_ptr(), line!() as c_int);
                    }
                    (*array).space = space;
                    (*array).pieces = pieces;
                }
                let size = record_size.saturating_add(1).saturating_mul(piece);
                let data = allocate_for(array, size, line!()).cast::<u8>();
                (*array).pieces.add(i).write(Records {
                    data,
                    used: data.wrapping_add(record_size.wrapping_mul(piece)).cast(),
                    used_count: 0,
                });
                (*array).count += 1;
            }
            let records = (*array).pieces.add(i);
            if (*records).used_count >= piece {
                continue;
            }
            for j in 0..piece {
                let used = (*records).used.add(j);
                if !*used {
                    *used = true;
                    (*records).used_count += 1;
                    let record = (*records).data.add(record_size * j);
                    record.write_bytes(0, record_size);
                    return record.cast();
                }
            }
        }
    }
    unreachable!()
}

/// Makes a record free for others. Does nothing if it isn't in this array.
///
/// # Safety
///
/// The array must be valid.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_ExpandableArray_FreeRecord(array: *mut Array, record: *mut c_void) {
    // SAFETY: as for `Mem_ExpandableArray_AllocRecord`, and the formats fit the arguments.
    unsafe {
        let Array {
            record_size,
            piece,
            count,
            ..
        } = *array;
        for i in 0..count {
            let records = (*array).pieces.add(i);
            let Some(place) = record.addr().checked_sub((*records).data.addr()) else {
                continue;
            };
            if place >= record_size * piece {
                continue;
            }
            let used = (*records).used.add(place / record_size);
            if place % record_size != 0 {
                Sys_Error(
                    c"Mem_ExpandableArray_FreeRecord: no such record %p\n".as_ptr(),
                    record,
                );
            }
            if !*used {
                Sys_Error(
                    c"Mem_ExpandableArray_FreeRecord: record %p is already free!\n".as_ptr(),
                    record,
                );
            }
            *used = false;
            (*records).used_count -= 1;
            return;
        }
    }
}

/// The number after the last record in use.
///
/// # Safety
///
/// The array must be valid.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_ExpandableArray_IndexRange(array: *const Array) -> usize {
    // SAFETY: as for `Mem_ExpandableArray_AllocRecord`.
    unsafe {
        let piece = (*array).piece;
        for i in (0..(*array).count).rev() {
            let records = (*array).pieces.add(i);
            if (*records).used_count == 0 {
                continue;
            }
            let last = (0..piece).rev().find(|&j| *(*records).used.add(j));
            if let Some(last) = last {
                return piece * i + last + 1;
            }
        }
        0
    }
}

/// The record with this number, or null if it isn't in use.
///
/// # Safety
///
/// The array must be valid.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Mem_ExpandableArray_RecordAtIndex(
    array: *const Array,
    index: usize,
) -> *mut c_void {
    // SAFETY: as for `Mem_ExpandableArray_AllocRecord`.
    unsafe {
        let Array {
            record_size,
            piece,
            count,
            ..
        } = *array;
        let Some(i) = index.checked_div(piece) else {
            return ptr::null_mut();
        };
        if i >= count {
            return ptr::null_mut();
        }
        let (records, j) = ((*array).pieces.add(i), index % piece);
        if !*(*records).used.add(j) {
            return ptr::null_mut();
        }
        (*records).data.add(j * record_size).cast()
    }
}
