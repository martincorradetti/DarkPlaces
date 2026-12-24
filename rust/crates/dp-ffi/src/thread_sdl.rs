//! Replaces `thread_sdl.c`; declared in `thread.h`. Only the client has it, the server has
//! `thread_null.c`.
//!
//! Threads, and what they need to wait for each other, from SDL. The rest of the engine
//! only knows them as pointers. The last two arguments of most functions are where the call
//! is.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::sync::atomic::{AtomicI32, Ordering::SeqCst};

use crate::engine;

const FILE: &CStr = c"thread_sdl.rs";

/// What a thread does. The number is its result.
type Work = unsafe extern "C" fn(*mut c_void) -> c_int;

// The functions with a number as the result return 0 if they worked.
unsafe extern "C" {
    fn SDL_CreateMutex() -> *mut c_void;
    fn SDL_DestroyMutex(mutex: *mut c_void);
    fn SDL_LockMutex(mutex: *mut c_void) -> c_int;
    fn SDL_UnlockMutex(mutex: *mut c_void) -> c_int;
    fn SDL_CreateCond() -> *mut c_void;
    fn SDL_DestroyCond(cond: *mut c_void);
    fn SDL_CondSignal(cond: *mut c_void) -> c_int;
    fn SDL_CondBroadcast(cond: *mut c_void) -> c_int;
    fn SDL_CondWait(cond: *mut c_void, mutex: *mut c_void) -> c_int;
    /// Doesn't change the result if there is no thread.
    fn SDL_WaitThread(thread: *mut c_void, result: *mut c_int);
    // These return 0 for false.
    fn SDL_AtomicTryLock(lock: *mut c_int) -> c_int;
    fn SDL_AtomicLock(lock: *mut c_int);
    fn SDL_AtomicUnlock(lock: *mut c_int);

    /// Starts a thread. This is in `rust/bridge_sdl.c`, because it is a macro on Windows.
    fn Bridge_CreateThread(work: Work, name: *const c_char, data: *mut c_void) -> *mut c_void;
}

/// Starts to use threads. Returns 0.
#[unsafe(no_mangle)]
pub extern "C" fn Thread_Init() -> c_int {
    0
}

/// Ends the use of threads.
#[unsafe(no_mangle)]
pub extern "C" fn Thread_Shutdown() {}

/// Whether there can be more than one thread.
#[unsafe(no_mangle)]
pub extern "C" fn Thread_HasThreads() -> bool {
    true
}

/// Makes a mutex, which a thread can lock more than once. Returns null if that didn't work.
#[unsafe(no_mangle)]
pub extern "C" fn _Thread_CreateMutex(_file: *const c_char, _line: c_int) -> *mut c_void {
    // SAFETY: this has no conditions.
    unsafe { SDL_CreateMutex() }
}

/// Frees a mutex.
///
/// # Safety
///
/// `mutex` must be from [`_Thread_CreateMutex`], and nothing may use it any more. Null is
/// allowed here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_DestroyMutex(
    mutex: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_DestroyMutex(mutex) };
}

/// Waits for a mutex and locks it. Returns 0 if that worked.
///
/// # Safety
///
/// `mutex` must be from [`_Thread_CreateMutex`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_LockMutex(
    mutex: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_LockMutex(mutex) }
}

/// Gives a mutex back. Returns 0 if that worked.
///
/// # Safety
///
/// `mutex` must be from [`_Thread_CreateMutex`], and this thread must have locked it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_UnlockMutex(
    mutex: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_UnlockMutex(mutex) }
}

/// Makes a condition variable. Returns null if that didn't work.
#[unsafe(no_mangle)]
pub extern "C" fn _Thread_CreateCond(_file: *const c_char, _line: c_int) -> *mut c_void {
    // SAFETY: this has no conditions.
    unsafe { SDL_CreateCond() }
}

/// Frees a condition variable.
///
/// # Safety
///
/// `cond` must be from [`_Thread_CreateCond`], and nothing may use it any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_DestroyCond(
    cond: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_DestroyCond(cond) };
}

/// Wakes one of the threads that wait. Returns 0 if that worked.
///
/// # Safety
///
/// `cond` must be from [`_Thread_CreateCond`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_CondSignal(
    cond: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_CondSignal(cond) }
}

/// Wakes all threads that wait. Returns 0 if that worked.
///
/// # Safety
///
/// `cond` must be from [`_Thread_CreateCond`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_CondBroadcast(
    cond: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_CondBroadcast(cond) }
}

/// Gives the mutex back, waits until another thread wakes this one, and locks the mutex
/// again. Returns 0 if that worked.
///
/// # Safety
///
/// `cond` must be from [`_Thread_CreateCond`] and `mutex` from [`_Thread_CreateMutex`]. This
/// thread must have locked the mutex.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_CondWait(
    cond: *mut c_void,
    mutex: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_CondWait(cond, mutex) }
}

/// Starts a thread, whose name is the file of the call. Returns null if that didn't work.
///
/// # Safety
///
/// It must be safe to call `work` with `data` in another thread. `file` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_CreateThread(
    work: Work,
    data: *mut c_void,
    file: *const c_char,
    _line: c_int,
) -> *mut c_void {
    // SAFETY: the caller guarantees this.
    unsafe { Bridge_CreateThread(work, file, data) }
}

/// Waits until a thread has ended, and frees it. Returns its result, or `result` if there is
/// no thread.
///
/// # Safety
///
/// `thread` must be null or from [`_Thread_CreateThread`], and nothing may use it afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_WaitThread(
    thread: *mut c_void,
    mut result: c_int,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_WaitThread(thread, &mut result) };
    result
}

/// `barrier_t`: where threads wait until there are enough of them.
struct Barrier {
    needed: c_uint,
    /// How many wait. Whoever has the mutex can use this.
    called: c_uint,
    mutex: *mut c_void,
    cond: *mut c_void,
}

/// Makes a barrier for so many threads.
#[unsafe(no_mangle)]
pub extern "C" fn _Thread_CreateBarrier(
    count: c_uint,
    _file: *const c_char,
    _line: c_int,
) -> *mut c_void {
    let barrier = Barrier {
        needed: count,
        called: 0,
        mutex: _Thread_CreateMutex(FILE.as_ptr(), line!() as c_int),
        cond: _Thread_CreateCond(FILE.as_ptr(), line!() as c_int),
    };
    // SAFETY: the engine makes the pool when it starts, and it returns enough memory.
    unsafe {
        let size = size_of::<Barrier>();
        let place = engine::allocate(engine::zonemempool, size, FILE, line!()).cast::<Barrier>();
        place.write(barrier);
        place.cast()
    }
}

/// Frees what a barrier uses, but not its own memory (see `KNOWN_BUGS.md`).
///
/// # Safety
///
/// `barrier` must be from [`_Thread_CreateBarrier`], and nothing may use it any more.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_DestroyBarrier(
    barrier: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) {
    let barrier = barrier.cast::<Barrier>();
    // SAFETY: the caller guarantees this.
    unsafe {
        SDL_DestroyMutex((*barrier).mutex);
        SDL_DestroyCond((*barrier).cond);
    }
}

/// Waits until enough threads do this. If one of them waits again at once, others can miss
/// it (see `KNOWN_BUGS.md`).
///
/// # Safety
///
/// `barrier` must be from [`_Thread_CreateBarrier`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_WaitBarrier(
    barrier: *mut c_void,
    _file: *const c_char,
    _line: c_int,
) {
    let barrier = barrier.cast::<Barrier>();
    // SAFETY: the caller guarantees this. The first two never change, and only a thread with
    // the mutex uses `called`. There are no references to it, because others change it
    // during `SDL_CondWait`.
    unsafe {
        let (mutex, cond) = ((*barrier).mutex, (*barrier).cond);
        let called = &raw mut (*barrier).called;
        SDL_LockMutex(mutex);
        *called = (*called).wrapping_add(1);
        if *called == (*barrier).needed {
            *called = 0;
            SDL_CondBroadcast(cond);
        } else {
            loop {
                SDL_CondWait(cond, mutex);
                if *called == 0 {
                    break;
                }
            }
        }
        SDL_UnlockMutex(mutex);
    }
}

/// A number that several threads use.
///
/// # Safety
///
/// It must exist for as long as the result is used, and be used only by these functions.
unsafe fn atomic<'a>(number: *mut c_int) -> &'a AtomicI32 {
    // SAFETY: the caller guarantees this.
    unsafe { AtomicI32::from_ptr(number) }
}

/// Reads a number that several threads use.
///
/// # Safety
///
/// `a` must be a number that is only used by these functions, here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicGet(
    a: *mut c_int,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { atomic(a) }.load(SeqCst)
}

/// Changes a number. Returns what it was.
///
/// # Safety
///
/// As for [`_Thread_AtomicGet`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicSet(
    a: *mut c_int,
    v: c_int,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { atomic(a) }.swap(v, SeqCst)
}

/// Adds to a number. Returns what it was.
///
/// # Safety
///
/// As for [`_Thread_AtomicGet`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicAdd(
    a: *mut c_int,
    v: c_int,
    _file: *const c_char,
    _line: c_int,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { atomic(a) }.fetch_add(v, SeqCst)
}

/// Adds 1 to a number.
///
/// # Safety
///
/// As for [`_Thread_AtomicGet`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicIncRef(a: *mut c_int, _file: *const c_char, _line: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { atomic(a) }.fetch_add(1, SeqCst);
}

/// Subtracts 1 from a number. Returns whether it is 0 then.
///
/// # Safety
///
/// As for [`_Thread_AtomicGet`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicDecRef(
    a: *mut c_int,
    _file: *const c_char,
    _line: c_int,
) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { atomic(a) }.fetch_sub(1, SeqCst) == 1
}

/// Takes a lock if no thread has it. Returns whether that worked.
///
/// # Safety
///
/// `lock` must be a number that is 0 at first, and that only these functions use, here and
/// below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicTryLock(
    lock: *mut c_int,
    _file: *const c_char,
    _line: c_int,
) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_AtomicTryLock(lock) != 0 }
}

/// Waits for a lock and takes it. This keeps the processor busy, so it is only for work that
/// doesn't take long.
///
/// # Safety
///
/// As for [`_Thread_AtomicTryLock`]. This thread must not have the lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicLock(lock: *mut c_int, _file: *const c_char, _line: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_AtomicLock(lock) };
}

/// Gives a lock back.
///
/// # Safety
///
/// As for [`_Thread_AtomicTryLock`]. This thread must have the lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn _Thread_AtomicUnlock(
    lock: *mut c_int,
    _file: *const c_char,
    _line: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe { SDL_AtomicUnlock(lock) };
}
