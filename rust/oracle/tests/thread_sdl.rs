//! `thread_sdl.c` against its Rust replacement: the same calls to SDL, of which the parts
//! that are used here are made up, the same results, and the same behaviour with threads.

use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::thread;

use dp_ffi::thread_sdl::*;
use dp_oracle::sound::oracle_allocations;
use dp_oracle::taskqueue::{Work, oracle_locks, oracle_set_threads};
use dp_oracle::{Rng, console, thread_sdl::*};

type Name = *const c_char;
type Pointer = *mut c_void;

/// A version of the file.
#[derive(Clone, Copy)]
struct Version {
    init: unsafe extern "C" fn() -> c_int,
    shutdown: unsafe extern "C" fn(),
    has_threads: unsafe extern "C" fn() -> bool,
    create_mutex: unsafe extern "C" fn(Name, c_int) -> Pointer,
    destroy_mutex: unsafe extern "C" fn(Pointer, Name, c_int),
    lock: unsafe extern "C" fn(Pointer, Name, c_int) -> c_int,
    unlock: unsafe extern "C" fn(Pointer, Name, c_int) -> c_int,
    create_cond: unsafe extern "C" fn(Name, c_int) -> Pointer,
    destroy_cond: unsafe extern "C" fn(Pointer, Name, c_int),
    signal: unsafe extern "C" fn(Pointer, Name, c_int) -> c_int,
    broadcast: unsafe extern "C" fn(Pointer, Name, c_int) -> c_int,
    wait: unsafe extern "C" fn(Pointer, Pointer, Name, c_int) -> c_int,
    create_thread: unsafe extern "C" fn(Work, Pointer, Name, c_int) -> Pointer,
    wait_thread: unsafe extern "C" fn(Pointer, c_int, Name, c_int) -> c_int,
    create_barrier: unsafe extern "C" fn(c_uint, Name, c_int) -> Pointer,
    destroy_barrier: unsafe extern "C" fn(Pointer, Name, c_int),
    wait_barrier: unsafe extern "C" fn(Pointer, Name, c_int),
    get: unsafe extern "C" fn(*mut c_int, Name, c_int) -> c_int,
    set: unsafe extern "C" fn(*mut c_int, c_int, Name, c_int) -> c_int,
    add: unsafe extern "C" fn(*mut c_int, c_int, Name, c_int) -> c_int,
    increase: unsafe extern "C" fn(*mut c_int, Name, c_int),
    decrease: unsafe extern "C" fn(*mut c_int, Name, c_int) -> bool,
    try_lock: unsafe extern "C" fn(*mut c_int, Name, c_int) -> bool,
    spin_lock: unsafe extern "C" fn(*mut c_int, Name, c_int),
    spin_unlock: unsafe extern "C" fn(*mut c_int, Name, c_int),
}

const C: Version = Version {
    init: c_Thread_Init,
    shutdown: c_Thread_Shutdown,
    has_threads: c_Thread_HasThreads,
    create_mutex: c__Thread_CreateMutex,
    destroy_mutex: c__Thread_DestroyMutex,
    lock: c__Thread_LockMutex,
    unlock: c__Thread_UnlockMutex,
    create_cond: c__Thread_CreateCond,
    destroy_cond: c__Thread_DestroyCond,
    signal: c__Thread_CondSignal,
    broadcast: c__Thread_CondBroadcast,
    wait: c__Thread_CondWait,
    create_thread: c__Thread_CreateThread,
    wait_thread: c__Thread_WaitThread,
    create_barrier: c__Thread_CreateBarrier,
    destroy_barrier: c__Thread_DestroyBarrier,
    wait_barrier: c__Thread_WaitBarrier,
    get: c__Thread_AtomicGet,
    set: c__Thread_AtomicSet,
    add: c__Thread_AtomicAdd,
    increase: c__Thread_AtomicIncRef,
    decrease: c__Thread_AtomicDecRef,
    try_lock: c__Thread_AtomicTryLock,
    spin_lock: c__Thread_AtomicLock,
    spin_unlock: c__Thread_AtomicUnlock,
};

const RUST: Version = Version {
    init: Thread_Init,
    shutdown: Thread_Shutdown,
    has_threads: Thread_HasThreads,
    create_mutex: _Thread_CreateMutex,
    destroy_mutex: _Thread_DestroyMutex,
    lock: _Thread_LockMutex,
    unlock: _Thread_UnlockMutex,
    create_cond: _Thread_CreateCond,
    destroy_cond: _Thread_DestroyCond,
    signal: _Thread_CondSignal,
    broadcast: _Thread_CondBroadcast,
    wait: _Thread_CondWait,
    create_thread: _Thread_CreateThread,
    wait_thread: _Thread_WaitThread,
    create_barrier: _Thread_CreateBarrier,
    destroy_barrier: _Thread_DestroyBarrier,
    wait_barrier: _Thread_WaitBarrier,
    get: _Thread_AtomicGet,
    set: _Thread_AtomicSet,
    add: _Thread_AtomicAdd,
    increase: _Thread_AtomicIncRef,
    decrease: _Thread_AtomicDecRef,
    try_lock: _Thread_AtomicTryLock,
    spin_lock: _Thread_AtomicLock,
    spin_unlock: _Thread_AtomicUnlock,
};

const FILE: Name = c"some file.c".as_ptr();

thread_local! {
    /// The results of threads that nobody has waited for.
    static THREADS: RefCell<Vec<Option<thread::JoinHandle<c_int>>>> =
        const { RefCell::new(Vec::new()) };
}

/// Starts a real thread. There is none for null.
unsafe extern "C" fn start(work: Work, data: Pointer) -> Pointer {
    if data.is_null() {
        return data;
    }
    let data = data.addr();
    THREADS.with_borrow_mut(|threads| {
        // SAFETY: the tests only pass numbers, or pointers to what exists for longer.
        let work = move || unsafe { work(ptr::with_exposed_provenance_mut(data)) };
        threads.push(Some(thread::spawn(work)));
        ptr::without_provenance_mut(threads.len())
    })
}

unsafe extern "C" fn join(thread: Pointer) -> c_int {
    let thread = THREADS.with_borrow_mut(|threads| threads[thread.addr() - 1].take());
    thread.unwrap().join().unwrap()
}

unsafe extern "C" fn triple(data: Pointer) -> c_int {
    data.addr() as c_int * 3
}

/// All functions in one thread, in a random order.
fn run(version: Version, seed: u64) -> (Vec<c_int>, Vec<(&'static str, usize)>, String) {
    let mut rng = Rng(seed);
    let mut results = Vec::new();
    let mut objects: [Vec<Pointer>; 3] = Default::default();
    let mut number = 5;
    let mut spin = 0;
    // SAFETY: the pointers are from the same version and are destroyed once, and only the
    // other thread waits for something.
    unsafe {
        results.push((version.init)());
        results.push((version.has_threads)().into());
        let before = oracle_allocations();
        for _ in 0..rng.below(60) {
            let line = rng.below(1000) as c_int;
            let value = [c_int::MAX, c_int::MIN, 1, -1, 0, 77][rng.below(6)];
            set_broken(rng.below(8) == 0);
            // One of them, or null.
            let mut any = |objects: &[Pointer]| {
                let place = rng.below(objects.len() + 1);
                objects.get(place).copied().unwrap_or(ptr::null_mut())
            };
            let [mutex, cond] = [any(&objects[0]), any(&objects[1])];
            let result = match rng.below(20) {
                0 => {
                    objects[0].push((version.create_mutex)(FILE, line));
                    objects[0].last().unwrap().is_null().into()
                }
                1 => {
                    objects[1].push((version.create_cond)(FILE, line));
                    objects[1].last().unwrap().is_null().into()
                }
                // The memory for tests is different while the lock is taken.
                2 if spin == 0 => {
                    // One thread is enough for this one.
                    let barrier = (version.create_barrier)(1, FILE, line);
                    objects[2].push(barrier);
                    0
                }
                3 | 4 => (version.lock)(mutex, FILE, line),
                5 | 6 => (version.unlock)(mutex, FILE, line),
                7 => (version.signal)(cond, FILE, line),
                8 => (version.broadcast)(cond, FILE, line),
                9 => (version.wait)(ptr::null_mut(), mutex, FILE, line),
                10 => (version.wait)(cond, ptr::null_mut(), FILE, line),
                11 => match objects[2].last() {
                    Some(&barrier) => {
                        (version.wait_barrier)(barrier, FILE, line);
                        1
                    }
                    None => 0,
                },
                2 | 12 => (version.get)(&mut number, FILE, line),
                13 => (version.set)(&mut number, value, FILE, line),
                14 => (version.add)(&mut number, value, FILE, line),
                15 => {
                    (version.increase)(&mut number, FILE, line);
                    number
                }
                16 => (version.decrease)(&mut number, FILE, line).into(),
                17 => {
                    let taken = (version.try_lock)(&mut spin, FILE, line);
                    c_int::from(taken) + 10 * spin + 100 * oracle_locks()
                }
                18 => {
                    if spin != 0 {
                        (version.spin_unlock)(&mut spin, FILE, line);
                    } else {
                        (version.spin_lock)(&mut spin, FILE, line);
                    }
                    spin + 100 * oracle_locks()
                }
                _ => {
                    let data = ptr::without_provenance_mut(rng.below(3));
                    let thread = (version.create_thread)(triple, data, FILE, line);
                    assert_eq!(oracle_thread_name(), FILE);
                    (version.wait_thread)(thread, value, FILE, line)
                }
            };
            results.extend([result, number]);
        }
        set_broken(false);
        if spin != 0 {
            (version.spin_unlock)(&mut spin, FILE, 0);
        }
        for &mutex in &objects[0] {
            (version.destroy_mutex)(mutex, FILE, 0);
        }
        for &cond in &objects[1] {
            (version.destroy_cond)(cond, FILE, 0);
        }
        for &barrier in &objects[2] {
            (version.destroy_barrier)(barrier, FILE, 0);
        }
        (version.shutdown)();
        results.push(oracle_allocations() - before);
    }
    let messages = String::from_utf8_lossy(&console()).into_owned();
    (results, take_calls(), messages)
}

/// Threads that meet at a barrier, and count with every kind of lock.
struct Meeting {
    version: Version,
    barrier: Pointer,
    mutex: Pointer,
    cond: Pointer,
    spin: c_int,
    /// Behind the mutex, behind the lock, and with functions that need neither.
    counts: [c_int; 3],
    arrived: AtomicU32,
    missing: AtomicU32,
}

const COUNT: c_int = 2000;
const VISITORS: u32 = 5;

unsafe extern "C" fn visit(data: Pointer) -> c_int {
    let meeting = data.cast::<Meeting>();
    // SAFETY: this exists until all threads have ended, and the numbers are only used with
    // the locks. There are no references to what changes.
    unsafe {
        let version = (*meeting).version;
        (*meeting).arrived.fetch_add(1, SeqCst);
        (version.wait_barrier)((*meeting).barrier, FILE, 0);
        // Nobody gets here before all have arrived.
        if (*meeting).arrived.load(SeqCst) != VISITORS {
            (*meeting).missing.fetch_add(1, SeqCst);
        }
        let counts = (&raw mut (*meeting).counts).cast::<c_int>();
        for _ in 0..COUNT {
            (version.lock)((*meeting).mutex, FILE, 0);
            *counts += 1;
            (version.unlock)((*meeting).mutex, FILE, 0);
            (version.spin_lock)(&raw mut (*meeting).spin, FILE, 0);
            *counts.add(1) += 1;
            (version.spin_unlock)(&raw mut (*meeting).spin, FILE, 0);
            (version.add)(counts.add(2), 1, FILE, 0);
        }
        // The last one makes the main thread go on.
        (version.lock)((*meeting).mutex, FILE, 0);
        (version.decrease)(counts.add(2), FILE, 0);
        (version.signal)((*meeting).cond, FILE, 0);
        (version.unlock)((*meeting).mutex, FILE, 0);
    }
    take_calls().len() as c_int
}

#[test]
fn threads_match() {
    // SAFETY: these are like SDL's functions. The memory exists until the threads have ended.
    unsafe {
        oracle_set_threads(start, join);
        for i in 0..20_000 {
            assert_eq!(run(C, i), run(RUST, i), "{i}");
        }

        for version in [C, RUST] {
            for _ in 0..30 {
                let mut meeting = Meeting {
                    version,
                    barrier: (version.create_barrier)(VISITORS, FILE, 0),
                    mutex: (version.create_mutex)(FILE, 0),
                    cond: (version.create_cond)(FILE, 0),
                    spin: 0,
                    counts: [0; 3],
                    arrived: AtomicU32::new(0),
                    missing: AtomicU32::new(0),
                };
                let data = &raw mut meeting;
                data.expose_provenance();
                let threads: Vec<_> = (0..VISITORS)
                    .map(|_| (version.create_thread)(visit, data.cast(), FILE, 0))
                    .collect();
                // Until all have counted.
                let all = COUNT * VISITORS as c_int;
                let counts = (&raw mut (*data).counts).cast::<c_int>();
                (version.lock)((*data).mutex, FILE, 0);
                while *counts != all || (version.get)(counts.add(2), FILE, 0) != all - 5 {
                    assert_eq!((version.wait)((*data).cond, (*data).mutex, FILE, 0), 0);
                }
                (version.unlock)((*data).mutex, FILE, 0);
                for thread in threads {
                    // At the barrier: lock, unlock, and either wait, which is noted twice, or
                    // broadcast. Every other thread is woken too early and waits again.
                    let calls = (version.wait_thread)(thread, 0, FILE, 0) - 2 * COUNT - 3;
                    assert!(calls == 3 || calls > 3 && calls % 2 == 0, "{calls}");
                }
                assert_eq!((*data).counts, [all, all, all - 5]);
                assert_eq!((*data).missing.load(SeqCst), 0);
                assert_eq!(oracle_locks(), 0);
                (version.destroy_barrier)((*data).barrier, FILE, 0);
                (version.destroy_mutex)((*data).mutex, FILE, 0);
                (version.destroy_cond)((*data).cond, FILE, 0);
                console();
            }
        }
        take_calls();
        assert!(CStr::from_ptr(FILE).to_bytes().ends_with(b".c"));
    }
}
