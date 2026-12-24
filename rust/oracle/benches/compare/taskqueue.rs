use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::atomic::Ordering::Relaxed;

use dp_ffi::taskqueue::*;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::taskqueue::*;

use crate::Bench;

const COUNT: usize = 2000;

unsafe extern "C" fn nothing(task: *mut Task) {
    // SAFETY: one of the tasks below.
    unsafe { (*task).done.store(1, Relaxed) };
}

/// Tasks that do nothing, and one that waits for them. All work is in this thread.
pub fn run(bench: &Bench) {
    let mut tasks: Vec<Task> = Vec::with_capacity(COUNT + 1);
    let first = tasks.as_mut_ptr();
    let null: *mut c_void = ptr::null_mut();
    // SAFETY: the tasks stay there until they are finished, and nothing else uses the queues.
    unsafe {
        let own = ptr::from_ref(&taskqueue_maxthreads).cast_mut().cast();
        for setting in [(&raw mut c_taskqueue_maxthreads).cast(), own] {
            oracle_change_value(setting, 0.0);
        }
        bench.compare(
            "2000 tasks without threads",
            &mut || {
                for i in 0..COUNT {
                    let task = first.add(i);
                    c_TaskQueue_Setup(task, null.cast(), Some(nothing), 0, 0, null, null);
                }
                c_TaskQueue_Enqueue(COUNT as c_int, first);
                let (last, check) = (first.add(COUNT), c_TaskQueue_Task_CheckTasksDone);
                c_TaskQueue_Setup(last, null.cast(), Some(check), COUNT, 0, first.cast(), null);
                c_TaskQueue_Enqueue(1, last);
                c_TaskQueue_WaitForTaskDone(last);
                c_TaskQueue_Frame(false);
            },
            &mut || {
                for i in 0..COUNT {
                    let task = first.add(i);
                    TaskQueue_Setup(task, null.cast(), Some(nothing), 0, 0, null, null);
                }
                TaskQueue_Enqueue(COUNT as c_int, first);
                let (last, check) = (first.add(COUNT), TaskQueue_Task_CheckTasksDone);
                TaskQueue_Setup(last, null.cast(), Some(check), COUNT, 0, first.cast(), null);
                TaskQueue_Enqueue(1, last);
                TaskQueue_WaitForTaskDone(last);
                TaskQueue_Frame(false);
            },
        );
    }
}
