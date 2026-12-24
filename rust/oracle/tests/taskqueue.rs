//! `taskqueue.c` against its Rust replacement: the same tasks in the same order. The threads
//! here only do their work when the test waits for their end, so everything is
//! deterministic. `taskqueue_threads.rs` has real ones.

use std::cell::{Cell, RefCell};
use std::ffi::{c_int, c_void};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ptr;
use std::sync::atomic::Ordering::Relaxed;

use dp_ffi::taskqueue::*;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::sound::oracle_allocations;
use dp_oracle::{Rng, console, taskqueue::*};

unsafe extern "C" {
    fn oracle_last_allocation() -> usize;
}

type Setup = unsafe extern "C" fn(
    *mut Task,
    *mut Task,
    Option<Function>,
    usize,
    usize,
    *mut c_void,
    *mut c_void,
);

/// A version of the file.
struct Version {
    shutdown: unsafe extern "C" fn(),
    frame: unsafe extern "C" fn(bool),
    enqueue: unsafe extern "C" fn(c_int, *mut Task),
    give_back: unsafe extern "C" fn(*mut Task),
    is_done: unsafe extern "C" fn(*mut Task) -> bool,
    wait: unsafe extern "C" fn(*mut Task),
    setup: Setup,
    check: Function,
    /// At least, at most, and tasks for each thread.
    settings: [fn() -> *mut c_void; 3],
}

extern "C" fn frame(shutdown: bool) {
    TaskQueue_Frame(shutdown);
}

extern "C" fn shutdown() {
    TaskQueue_Shutdown();
}

static C: Version = Version {
    shutdown: c_TaskQueue_Shutdown,
    frame: c_TaskQueue_Frame,
    enqueue: c_TaskQueue_Enqueue,
    give_back: c_TaskQueue_Yield,
    is_done: c_TaskQueue_IsDone,
    wait: c_TaskQueue_WaitForTaskDone,
    setup: c_TaskQueue_Setup,
    check: c_TaskQueue_Task_CheckTasksDone,
    settings: [
        || (&raw mut c_taskqueue_minthreads).cast(),
        || (&raw mut c_taskqueue_maxthreads).cast(),
        || (&raw mut c_taskqueue_tasksperthread).cast(),
    ],
};

static RUST: Version = Version {
    shutdown,
    frame,
    enqueue: TaskQueue_Enqueue,
    give_back: TaskQueue_Yield,
    is_done: TaskQueue_IsDone,
    wait: TaskQueue_WaitForTaskDone,
    setup: TaskQueue_Setup,
    check: TaskQueue_Task_CheckTasksDone,
    settings: [
        || own(&taskqueue_minthreads),
        || own(&taskqueue_maxthreads),
        || own(&taskqueue_tasksperthread),
    ],
};

fn own<T>(setting: &'static T) -> *mut c_void {
    ptr::from_ref(setting).cast_mut().cast()
}

impl Version {
    fn set(&self, least: i32, most: i32, per_thread: i32) {
        for (setting, value) in self.settings.iter().zip([least, most, per_thread]) {
            // SAFETY: a setting of this version.
            unsafe { oracle_change_value(setting(), value as f32) };
        }
    }
}

/// A thread that doesn't run yet.
struct Thread {
    work: Work,
    data: *mut c_void,
}

thread_local! {
    static VERSION: Cell<&'static Version> = const { Cell::new(&C) };
    /// The numbers of the tasks that were called, in this order, and what happens to threads.
    static CALLS: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    static THREADS: RefCell<Vec<Option<Thread>>> = const { RefCell::new(Vec::new()) };
    /// Whether threads can't be started.
    static BROKEN: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "C" fn start(work: Work, data: *mut c_void) -> *mut c_void {
    CALLS.with_borrow_mut(|calls| calls.push(if BROKEN.get() { -1 } else { -2 }));
    if BROKEN.get() {
        return ptr::null_mut();
    }
    THREADS.with_borrow_mut(|threads| {
        threads.push(Some(Thread { work, data }));
        ptr::without_provenance_mut(threads.len())
    })
}

unsafe extern "C" fn wait(thread: *mut c_void) -> c_int {
    let number = thread.addr() - 1;
    CALLS.with_borrow_mut(|calls| calls.push(-10 - number as i64));
    let thread = THREADS.with_borrow_mut(|threads| threads[number].take().unwrap());
    // SAFETY: as a real thread would do it.
    unsafe { (thread.work)(thread.data) }
}

/// Notes the call. The number of the task is in `p[1]`.
unsafe fn note(task: *mut Task) {
    // SAFETY: one of the test's own tasks.
    let number = unsafe { (*task).p[1].addr() };
    CALLS.with_borrow_mut(|calls| calls.push(number as i64));
}

/// Is finished at once.
unsafe extern "C" fn plain(task: *mut Task) {
    // SAFETY: as above.
    unsafe {
        note(task);
        (*task).done.store(1, Relaxed);
    }
}

/// Is finished after `i[1]` more calls.
unsafe extern "C" fn slow(task: *mut Task) {
    // SAFETY: as above.
    unsafe {
        note(task);
        if (*task).i[1] > 0 {
            (*task).i[1] -= 1;
            (VERSION.get().give_back)(task);
        } else {
            (*task).done.store(-1, Relaxed);
        }
    }
}

/// Adds the `i[0]` tasks behind it.
unsafe extern "C" fn parent(task: *mut Task) {
    // SAFETY: as above, and they are prepared.
    unsafe {
        note(task);
        (VERSION.get().enqueue)((*task).i[0] as c_int, task.add(1));
        (*task).done.store(1, Relaxed);
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Seen {
    started: usize,
    failed: usize,
    stopped: usize,
    unfinished: usize,
}

/// Prepares `count` tasks from `first` on, and returns how many of them have to be put into the
/// queue at once. The others follow by themselves.
unsafe fn prepare(version: &Version, rng: &mut Rng, tasks: *mut Task, first: usize, count: usize) {
    let mut i = first;
    let end = first + count;
    // SAFETY: there are so many tasks.
    unsafe {
        while i < end {
            let task = tasks.add(i);
            let number = ptr::without_provenance_mut(i);
            let before = |rng: &mut Rng| match rng.below(3) {
                0 if i > 0 => tasks.add(i - 1 - rng.below(i.min(300))),
                _ => ptr::null_mut(),
            };
            match rng.below(12) {
                0 if i > 0 => {
                    let count = 1 + rng.below(i.min(500));
                    let array = tasks.add(i - count);
                    let before = before(rng);
                    (version.setup)(
                        task,
                        before,
                        Some(version.check),
                        count,
                        7,
                        array.cast(),
                        number,
                    );
                }
                1..4 => {
                    let calls = rng.below(4);
                    let before = before(rng);
                    (version.setup)(task, before, Some(slow), 5, calls, ptr::null_mut(), number);
                }
                // Waits for the next one.
                4 if i + 1 < end => {
                    let next = tasks.add(i + 1);
                    (version.setup)(task, next, Some(plain), 1, 2, tasks.cast(), number);
                    let number = ptr::without_provenance_mut(i + 1);
                    (version.setup)(
                        next,
                        ptr::null_mut(),
                        Some(plain),
                        0,
                        0,
                        tasks.cast(),
                        number,
                    );
                    i += 1;
                }
                _ => {
                    let before = before(rng);
                    (version.setup)(task, before, Some(plain), 3, 4, tasks.cast(), number);
                }
            }
            i += 1;
        }
    }
}

/// Does random things with one version. Returns what can be observed after each step.
///
/// # Safety
///
/// Nothing else may use this version.
unsafe fn run(
    version: &'static Version,
    seed: u64,
    size: usize,
    has_threads: bool,
    seen: &mut Seen,
) -> Vec<u64> {
    VERSION.set(version);
    let mut rng = Rng(seed);
    let mut steps = Vec::new();
    // Tasks point to each other.
    let mut memory: Vec<Task> = Vec::with_capacity(size);
    let tasks = memory.as_mut_ptr();
    let mut added = 0;
    let mut observe = |added: usize, more: u64| {
        let mut hash = DefaultHasher::new();
        let calls = CALLS.take();
        seen.started += calls.iter().filter(|&&call| call == -2).count();
        seen.failed += calls.iter().filter(|&&call| call == -1).count();
        seen.stopped += calls.iter().filter(|&&call| call <= -10).count();
        calls.hash(&mut hash);
        for i in 0..added {
            // SAFETY: this one is prepared.
            unsafe {
                let task = &*tasks.add(i);
                let index = |task: *mut Task| (task as isize - tasks as isize).max(-1);
                let done = task.done.load(Relaxed);
                (
                    index(task.preceding),
                    done,
                    task.i,
                    index(task.p[0].cast()).min(1 << 40),
                    task.p[1].addr(),
                    task.yieldcount,
                )
                    .hash(&mut hash);
                assert_eq!((version.is_done)(tasks.add(i)), done != 0);
            }
        }
        (console(), more).hash(&mut hash);
        // SAFETY: only numbers.
        unsafe {
            (oracle_allocations(), oracle_locks()).hash(&mut hash);
            assert_eq!(oracle_locks(), 0);
        }
        steps.push(hash.finish());
        calls.len()
    };
    // SAFETY: the tasks stay there until all are finished.
    unsafe {
        version.set(0, 0, 4000);
        while added < size {
            match rng.below(if has_threads { 14 } else { 10 }) {
                0..4 => {
                    let most = if rng.below(4) == 0 { size } else { 40 };
                    let count = (1 + rng.below(most)).min(size - added);
                    if rng.below(5) == 0 && count > 1 {
                        // One that adds the others.
                        let number = ptr::without_provenance_mut(added);
                        (version.setup)(
                            tasks.add(added),
                            ptr::null_mut(),
                            Some(parent),
                            count - 1,
                            0,
                            ptr::null_mut(),
                            number,
                        );
                        prepare(version, &mut rng, tasks, added + 1, count - 1);
                        (version.enqueue)(1, tasks.add(added));
                        if !has_threads {
                            (version.wait)(tasks.add(added));
                        }
                    } else {
                        prepare(version, &mut rng, tasks, added, count);
                        (version.enqueue)(count as c_int, tasks.add(added));
                    }
                    added += count;
                }
                4..8 => {
                    let most = if rng.below(3) == 0 { 700 } else { 4 };
                    for _ in 0..rng.below(most) {
                        (version.frame)(false);
                        CALLS.with_borrow_mut(|calls| calls.push(-3));
                    }
                }
                8 if !has_threads && added > 0 => (version.wait)(tasks.add(rng.below(added))),
                9 => (version.enqueue)(0, tasks),
                10 | 11 => {
                    let least = rng.below(5) as i32 - 1;
                    let most = [0, 1, 2, 5, 32][rng.below(5)];
                    let per_thread = [-1, 5, 10, 11, 50, 4000][rng.below(6)];
                    version.set(least, most, per_thread);
                    BROKEN.set(rng.below(8) == 0);
                }
                12 => (version.shutdown)(),
                13 => (version.frame)(true),
                _ => {}
            }
            seen.unfinished += usize::from(observe(added, 0) == 0);
        }
        // Finish everything.
        BROKEN.set(false);
        (version.shutdown)();
        if has_threads {
            version.set(1, 1, 4000);
            (version.frame)(false);
            (version.shutdown)();
        }
        version.set(0, 0, 4000);
        (version.frame)(false);
        for i in 0..size {
            (version.wait)(tasks.add(i));
        }
        assert!(THREADS.take().iter().all(Option::is_none));
        observe(size, 0);
    }
    steps
}

/// Puts so many tasks into the queue that its memory has to grow.
///
/// # Safety
///
/// As for [`run`].
unsafe fn grow(version: &'static Version, rounds: usize) -> Vec<(usize, Vec<i64>)> {
    VERSION.set(version);
    version.set(0, 0, 4000);
    let mut steps = Vec::new();
    let mut capacity = 1024;
    // SAFETY: as above.
    unsafe {
        for _ in 0..rounds {
            let counts = [1, capacity * 9 / 20, capacity * 3 / 5];
            let size = counts.iter().sum();
            let mut memory: Vec<Task> = Vec::with_capacity(size);
            let tasks = memory.as_mut_ptr();
            for i in 0..size {
                let number = ptr::without_provenance_mut(i);
                let nothing = ptr::null_mut();
                let task = tasks.add(i);
                (version.setup)(task, nothing, Some(plain), 0, 0, nothing.cast(), number);
            }
            let mut first = 0;
            for count in counts {
                (version.enqueue)(count as c_int, tasks.add(first));
                first += count;
                (0..9).for_each(|_| (version.frame)(false));
            }
            (version.wait)(tasks.add(size - 1));
            capacity = oracle_last_allocation() / 8;
            steps.push((capacity, CALLS.take()));
        }
    }
    steps
}

#[test]
fn tasks_match() {
    let mut seen = [Seen::default(); 2];
    // SAFETY: only this test uses these.
    unsafe {
        assert_eq!(oracle_task_size(), size_of::<Task>());
        oracle_set_threads(start, wait);
        c_TaskQueue_Init();
        TaskQueue_Init();

        let c = grow(&C, 4);
        assert!(c == grow(&RUST, 4));
        assert!(c.is_sorted_by(|a, b| a.0 < b.0) && c[3].0 > 10_000);

        for seed in 0..6000 {
            let has_threads = seed % 3 > 0;
            let size = if seed % 10 == 0 {
                3000
            } else {
                1 + seed as usize % 300
            };
            let [c_seen, rust_seen] = &mut seen;
            let c = run(&C, seed, size, has_threads, c_seen);
            let rust = run(&RUST, seed, size, has_threads, rust_seen);
            let differs = c.iter().zip(&rust).position(|(c, rust)| c != rust);
            assert!(
                differs.is_none() && c.len() == rust.len(),
                "step {differs:?} with {seed}"
            );
        }
        let seen = seen[0];
        println!("{seen:?}");
        assert!(seen.started > 5000 && seen.failed > 500, "{seen:?}");
        assert!(seen.stopped > 5000 && seen.unfinished > 5000, "{seen:?}");
    }
}
