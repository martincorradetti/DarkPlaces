//! The Rust replacement of `taskqueue.c` with real threads. What they do at the same time
//! isn't the same each time, but the results are. `taskqueue.rs` compares it with C.

use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed, Ordering::Release};
use std::thread::ThreadId;

use dp_ffi::taskqueue::*;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::taskqueue::*;

/// What a task works on.
#[derive(Default)]
struct Item {
    input: u64,
    /// Written without any synchronisation, because only one thread should do that.
    output: u64,
    thread: Option<ThreadId>,
    calls: AtomicU32,
}

static STARTED: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn start(work: Work, data: *mut c_void) -> *mut c_void {
    STARTED.fetch_add(1, Relaxed);
    // SAFETY: this is only called for a new thread.
    unsafe { start_thread(work, data) }
}

/// Calculates something. Some need several calls.
unsafe extern "C" fn calculate(task: *mut Task) {
    // SAFETY: a task of this test, which only this thread has.
    unsafe {
        let item = &mut *(*task).p[0].cast::<Item>();
        item.calls.fetch_add(1, Relaxed);
        item.output = (0..200).fold(item.output ^ item.input, |sum, i| {
            sum.wrapping_mul(6_364_136_223_846_793_005).rotate_left(9) + i
        });
        item.thread = Some(std::thread::current().id());
        if (*task).i[1] > 0 {
            (*task).i[1] -= 1;
            TaskQueue_Yield(task);
        } else {
            (*task).done.store(1, Release);
        }
    }
}

/// Adds the `i[0]` tasks of the array in `p[0]`, and the one in `p[1]`, which waits for them.
unsafe extern "C" fn add_others(task: *mut Task) {
    // SAFETY: as above, and they are prepared.
    unsafe {
        TaskQueue_Enqueue((*task).i[0] as c_int, (*task).p[0].cast());
        TaskQueue_Enqueue(1, (*task).p[1].cast());
        (*task).done.store(1, Release);
    }
}

fn own<T>(setting: &'static T) -> *mut c_void {
    ptr::from_ref(setting).cast_mut().cast()
}

fn set(least: i32, most: i32) {
    // SAFETY: settings that nothing else uses.
    unsafe {
        oracle_change_value(own(&taskqueue_minthreads), least as f32);
        oracle_change_value(own(&taskqueue_maxthreads), most as f32);
        oracle_change_value(own(&taskqueue_tasksperthread), 4000.0);
    }
}

#[test]
fn threads_do_everything_once() {
    // SAFETY: the threads get what the replacement gives them.
    unsafe { oracle_set_threads(start, wait_for_thread) };
    let nothing: *mut c_void = ptr::null_mut();
    let mut elsewhere = 0;
    for round in 0..300_usize {
        let count = [10, 200, 257, 1500, 4000][round % 5] + round;
        set([0, 1, 1, 3, 1, 2][round % 6], 4);
        TaskQueue_Frame(false);

        let mut items: Vec<Item> = (0..count as u64)
            .map(|i| Item {
                input: i * 77 + round as u64,
                ..Item::default()
            })
            .collect();
        let mut tasks: Vec<Task> = Vec::with_capacity(count + 3);
        let (item, first) = (items.as_mut_ptr(), tasks.as_mut_ptr());
        // SAFETY: there are so many tasks and items, which stay there until they are done.
        unsafe {
            let calls = |i: usize| if i % 7 == round % 7 { 1 + i % 4 } else { 1 };
            for i in 0..count {
                // Some have to wait for another one.
                let preceding = if i % 11 == 10 {
                    first.add(i - 10)
                } else {
                    nothing.cast()
                };
                let data = item.add(i).cast();
                TaskQueue_Setup(
                    first.add(i),
                    preceding,
                    Some(calculate),
                    0,
                    calls(i) - 1,
                    data,
                    nothing,
                );
            }
            let check: Function = TaskQueue_Task_CheckTasksDone;
            let (checked, adding, last) =
                (first.add(count), first.add(count + 1), first.add(count + 2));
            TaskQueue_Setup(
                checked,
                nothing.cast(),
                Some(check),
                count,
                0,
                first.cast(),
                nothing,
            );
            TaskQueue_Setup(
                adding,
                nothing.cast(),
                Some(add_others),
                count,
                0,
                first.cast(),
                checked.cast(),
            );
            // Waits for the check, which waits for all others.
            let mut end = Item::default();
            let data = ptr::from_mut(&mut end).cast();
            TaskQueue_Setup(last, checked, Some(calculate), 0, 0, data, nothing);
            TaskQueue_Enqueue(2, adding);
            if round % 3 == 0 {
                // Threads can stop while there is something to do.
                TaskQueue_Frame(false);
                set(0, 4);
                TaskQueue_Frame(false);
                set(2, 4);
                TaskQueue_Frame(false);
            }
            TaskQueue_WaitForTaskDone(last);
            assert!(TaskQueue_IsDone(checked) && TaskQueue_IsDone(adding));
            assert_eq!(end.calls.load(Relaxed), 1);
            for (i, item) in items.iter().enumerate() {
                let task = &*first.add(i);
                assert!(TaskQueue_IsDone(first.add(i)));
                assert_eq!(
                    item.calls.load(Relaxed) as usize,
                    calls(i),
                    "{i} in {round}"
                );
                assert!(task.yieldcount as usize >= calls(i) - 1);
                let output = (0..calls(i)).fold(0, |output, _| {
                    (0..200).fold(output ^ item.input, |sum: u64, i| {
                        sum.wrapping_mul(6_364_136_223_846_793_005).rotate_left(9) + i
                    })
                });
                assert_eq!(item.output, output);
                elsewhere += usize::from(item.thread != Some(std::thread::current().id()));
            }
        }
    }
    TaskQueue_Shutdown();
    // SAFETY: only a number.
    assert_eq!(unsafe { oracle_locks() }, 0);
    let started = STARTED.load(Relaxed);
    println!("{started} threads did {elsewhere} tasks");
    assert!(started > 200 && elsewhere > 10_000, "{started} {elsewhere}");
}
