//! Replaces `taskqueue.c`; declared in `taskqueue.h`.
//!
//! Threads that work on tasks. All tasks wait in one queue. When the main thread waits for
//! a task, it gives them to the other threads and does some itself. Those that have to wait
//! for another task go to the end of the queue again. Tasks belong to the C code, and other
//! threads change them, so this only has pointers to them.
//!
//! As in C, only the first thread gets tasks, and a thread without any doesn't sleep.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr::{self, NonNull};
use core::sync::atomic::{
    AtomicBool, AtomicI32, AtomicPtr, AtomicUsize,
    Ordering::{Acquire, Relaxed, Release},
};

use dp_tasks::{Inbox, Ring, Workload, thread_count};

use crate::engine::{self, OwnSetting, Setting};
use crate::raw;

const FILE: &CStr = c"taskqueue.rs";
const EVERYWHERE: c_uint = Setting::CLIENT | Setting::SERVER | Setting::ARCHIVE;

/// How many threads there are at least.
#[unsafe(no_mangle)]
pub static taskqueue_minthreads: OwnSetting = OwnSetting::new(
    EVERYWHERE,
    c"taskqueue_minthreads",
    c"0",
    c"minimum number of threads to keep active for executing tasks",
);
/// How many there are at most.
#[unsafe(no_mangle)]
pub static taskqueue_maxthreads: OwnSetting = OwnSetting::new(
    EVERYWHERE,
    c"taskqueue_maxthreads",
    c"32",
    c"maximum number of threads to start up as needed based on task count",
);
/// How many tasks a frame has for each thread.
#[unsafe(no_mangle)]
pub static taskqueue_tasksperthread: OwnSetting = OwnSetting::new(
    EVERYWHERE,
    c"taskqueue_tasksperthread",
    c"4000",
    c"expected amount of work that a single thread can do in a frame - the number of threads being used depends on the average workload in recent frames",
);

/// Works on a task. Sets [`done`](Task::done) when it is finished, or calls
/// [`TaskQueue_Yield`] to be called again later. Afterwards, the task may be gone.
pub type Function = unsafe extern "C" fn(task: *mut Task);

/// `taskqueue_task_t`. Whoever works on it can change it, and the others only look at
/// `done` then.
#[repr(C)]
#[derive(Debug)]
pub struct Task {
    /// Null, or a task that has to be done before this one.
    pub preceding: *mut Task,
    /// Not 0 when it is finished.
    pub done: AtomicI32,
    /// What to do.
    pub func: Option<Function>,
    /// For the function.
    pub p: [*mut c_void; 2],
    /// For the function.
    pub i: [usize; 2],
    /// How often it was put back into the queue.
    pub yieldcount: c_uint,
}

unsafe extern "C" {
    // These are in `thread_sdl.c`, or in `thread_null.c`, which does nothing. The last two
    // arguments are where the call is.
    fn _Thread_AtomicLock(lock: *mut c_int, file: *const c_char, line: c_int);
    fn _Thread_AtomicUnlock(lock: *mut c_int, file: *const c_char, line: c_int);
    /// Starts a thread. Returns null if that didn't work.
    fn _Thread_CreateThread(
        function: unsafe extern "C" fn(*mut c_void) -> c_int,
        data: *mut c_void,
        file: *const c_char,
        line: c_int,
    ) -> *mut c_void;
    /// Waits until a thread has ended.
    fn _Thread_WaitThread(
        thread: *mut c_void,
        result: c_int,
        file: *const c_char,
        line: c_int,
    ) -> c_int;
}

type Slot = Option<NonNull<Task>>;

/// The tasks that no thread has yet.
struct Waiting {
    ring: Ring,
    /// Memory for the ring, from the engine.
    slots: *mut Slot,
    capacity: usize,
    workload: Workload,
}

impl Waiting {
    /// The ring and its memory.
    fn parts(&mut self) -> (&mut Ring, &mut [Slot]) {
        // SAFETY: the memory has this size, and nothing else uses it.
        let slots = unsafe { raw::slice_mut(self.slots, self.capacity) };
        (&mut self.ring, slots)
    }
}

/// Something that only the thread with the lock uses. In a server the lock does nothing,
/// but it has no other threads.
struct Locked<T> {
    lock: AtomicI32,
    data: UnsafeCell<T>,
}

// SAFETY: the lock makes sure that only one thread uses it at a time.
unsafe impl<T> Sync for Locked<T> {}

impl<T> Locked<T> {
    /// Calls `f` while this thread has the lock. `f` must not do this again.
    fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        // SAFETY: only this thread has the data until it gives the lock back.
        unsafe {
            _Thread_AtomicLock(self.lock.as_ptr(), FILE.as_ptr(), line!() as c_int);
            let result = f(&mut *self.data.get());
            _Thread_AtomicUnlock(self.lock.as_ptr(), FILE.as_ptr(), line!() as c_int);
            result
        }
    }
}

static WAITING: Locked<Waiting> = Locked {
    lock: AtomicI32::new(0),
    data: UnsafeCell::new(Waiting {
        ring: Ring::new(),
        slots: ptr::null_mut(),
        capacity: 0,
        workload: Workload::new(),
    }),
};

/// A thread that works on tasks.
struct Worker {
    /// Only for the main thread. Null if it couldn't be started.
    handle: AtomicPtr<c_void>,
    /// Tells it to stop when it has nothing left to do.
    quit: AtomicBool,
    tasks: Inbox<Task>,
}

const LIMIT: usize = 1024;

static WORKERS: [Worker; LIMIT] = [const {
    Worker {
        handle: AtomicPtr::new(ptr::null_mut()),
        quit: AtomicBool::new(false),
        tasks: Inbox::new(),
    }
}; LIMIT];

/// How many threads there are. Only the main thread uses this.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Whether a task is finished. If so, this thread sees its results.
///
/// # Safety
///
/// `task` must exist.
unsafe fn is_done(task: *const Task) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { (*task).done.load(Acquire) != 0 }
}

/// Whether a task has to wait for another one.
///
/// # Safety
///
/// `task` must exist, also the one that it waits for, and no other thread may work on it.
unsafe fn has_to_wait(task: *const Task) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let preceding = (*task).preceding;
        !preceding.is_null() && !is_done(preceding)
    }
}

/// Works on a task, or puts it back into the queue if it has to wait. It may be gone
/// afterwards.
///
/// # Safety
///
/// As for [`has_to_wait`]. In the main thread, the function may leave with `longjmp`.
unsafe fn execute(task: *mut Task) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if has_to_wait(task) {
            TaskQueue_Yield(task);
        } else if let Some(function) = (*task).func {
            function(task);
        }
    }
}

/// What each thread does. `worker` is its [`Worker`].
unsafe extern "C" fn work(worker: *mut c_void) -> c_int {
    // SAFETY: it is one of [`WORKERS`]. Tasks in its queue belong to this thread.
    unsafe {
        let worker = &*worker.cast::<Worker>();
        loop {
            while let Some(task) = worker.tasks.front() {
                execute(task);
                worker.tasks.remove();
            }
            // With the lock, as in C: SDL lets other threads run while one waits for it.
            // Otherwise, threads without tasks would slow down everything else if there
            // are more of them than processors.
            if WAITING.with(|_| worker.quit.load(Acquire)) {
                return 0;
            }
        }
    }
}

/// Gives tasks to the threads, and works on one itself.
fn distribute() {
    let running = RUNNING.load(Relaxed);
    let task = WAITING.with(|waiting| {
        let (ring, slots) = waiting.parts();
        // Stops when no task was given away for so many attempts.
        let mut attempts = running;
        while attempts > 0 {
            attempts -= 1;
            let Some(task) = ring.front(slots) else {
                break;
            };
            // SAFETY: the tasks in the queue exist, and no thread works on them.
            if unsafe { has_to_wait(task.as_ptr()) } {
                ring.pop(slots);
                ring.push(slots, task);
            } else if WORKERS[0].tasks.push(task.as_ptr()) {
                ring.pop(slots);
                attempts = running;
            }
        }
        ring.pop(slots)
    });
    if let Some(task) = task {
        // SAFETY: it was in the queue, so only this thread has it now.
        unsafe { execute(task.as_ptr()) };
    }
}

/// Prepares this file.
#[unsafe(no_mangle)]
pub extern "C" fn TaskQueue_Init() {
    taskqueue_minthreads.register();
    taskqueue_maxthreads.register();
    taskqueue_tasksperthread.register();
}

/// Stops all threads.
#[unsafe(no_mangle)]
pub extern "C" fn TaskQueue_Shutdown() {
    if RUNNING.load(Relaxed) != 0 {
        TaskQueue_Frame(true);
    }
}

/// Puts tasks into the queue. Nothing works on them until [`TaskQueue_WaitForTaskDone`] or
/// the next frame. Any thread can call this.
///
/// # Safety
///
/// `tasks` must have so many tasks, which stay there until they are done.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn TaskQueue_Enqueue(numtasks: c_int, tasks: *mut Task) {
    let count = usize::try_from(numtasks).unwrap_or(0);
    WAITING.with(|waiting| {
        // SAFETY: the caller guarantees the tasks. The memory is from this pool.
        unsafe {
            if let Some(capacity) = waiting.ring.growth(waiting.capacity, count) {
                waiting.slots = engine::reallocate(
                    engine::zonemempool,
                    waiting.slots.cast(),
                    capacity * size_of::<Slot>(),
                    FILE,
                    line!(),
                )
                .cast();
                let before = core::mem::replace(&mut waiting.capacity, capacity);
                let (ring, slots) = waiting.parts();
                ring.grow(slots, before);
            }
            for i in 0..count {
                let task = NonNull::new_unchecked(tasks.add(i));
                if (*task.as_ptr()).yieldcount == 0 {
                    waiting.workload.add();
                }
                let (ring, slots) = waiting.parts();
                ring.push(slots, task);
            }
        }
    });
}

/// Puts a task back into the queue. For functions of tasks that can't be finished yet.
///
/// # Safety
///
/// As for [`TaskQueue_Enqueue`], and no other thread may work on the task.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn TaskQueue_Yield(t: *mut Task) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*t).yieldcount = (*t).yieldcount.wrapping_add(1);
        TaskQueue_Enqueue(1, t);
    }
}

/// Whether a task is finished.
///
/// # Safety
///
/// `t` must exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn TaskQueue_IsDone(t: *mut Task) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { is_done(t) }
}

/// Works on tasks until this one is finished.
///
/// # Safety
///
/// Only the main thread may call this. The task must be in the queue, or done.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn TaskQueue_WaitForTaskDone(t: *mut Task) {
    // SAFETY: the caller guarantees this.
    while !unsafe { is_done(t) } {
        distribute();
    }
}

/// Called once in each frame. Starts or stops threads, depending on how many tasks there
/// were. Only the main thread may call this.
#[unsafe(no_mangle)]
pub extern "C" fn TaskQueue_Frame(shutdown: bool) {
    let tasks = WAITING.with(|waiting| waiting.workload.next_frame());
    let wanted = if shutdown {
        0
    } else {
        thread_count(
            tasks,
            taskqueue_tasksperthread.integer(),
            taskqueue_minthreads.integer(),
            taskqueue_maxthreads.integer(),
            LIMIT,
        )
    };
    let running = RUNNING.load(Relaxed);
    if let Some(workers) = WORKERS.get(wanted..running) {
        for worker in workers {
            worker.quit.store(true, Release);
        }
        for worker in workers {
            let handle = worker.handle.swap(ptr::null_mut(), Relaxed);
            if !handle.is_null() {
                // SAFETY: a thread that is told to stop.
                unsafe { _Thread_WaitThread(handle, 0, FILE.as_ptr(), line!() as c_int) };
            }
        }
    }
    if let Some(workers) = WORKERS.get(running..wanted) {
        for worker in workers {
            worker.quit.store(false, Release);
            let data = ptr::from_ref(worker).cast_mut().cast();
            // SAFETY: the function gets what it needs, which is always there.
            let handle =
                unsafe { _Thread_CreateThread(work, data, FILE.as_ptr(), line!() as c_int) };
            worker.handle.store(handle, Relaxed);
        }
    }
    RUNNING.store(wanted, Relaxed);
    // Go on with tasks from the last frame.
    distribute();
}

/// Prepares a task. It still has to be put into the queue.
///
/// # Safety
///
/// `t` must have space for a task.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn TaskQueue_Setup(
    t: *mut Task,
    preceding: *mut Task,
    func: Option<Function>,
    i0: usize,
    i1: usize,
    p0: *mut c_void,
    p1: *mut c_void,
) {
    let task = Task {
        preceding,
        done: AtomicI32::new(0),
        func,
        p: [p0, p1],
        i: [i0, i1],
        yieldcount: 0,
    };
    // SAFETY: the caller guarantees this.
    unsafe { t.write(task) };
}

/// A [`Function`] that waits for all tasks of an array. Its number of tasks is `i[0]` and
/// its place is `p[0]`.
///
/// # Safety
///
/// No other thread may work on `t`, and the array must exist.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn TaskQueue_Task_CheckTasksDone(t: *mut Task) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let tasks = (*t).p[0].cast::<Task>();
        // The last one is usually the last to finish.
        for i in (0..(*t).i[0]).rev() {
            let task = tasks.add(i);
            if !is_done(task) {
                // Go on here when that one is finished.
                (*t).i[0] = i + 1;
                (*t).preceding = task;
                TaskQueue_Yield(t);
                return;
            }
        }
        (*t).done.store(1, Release);
    }
}
