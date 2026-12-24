use std::hint::black_box;

use dp_ffi::thread_sdl::*;
use dp_oracle::thread_sdl::*;

use crate::Bench;

/// Without other threads. SDL's part is made up, and the same for both.
pub fn run(bench: &Bench) {
    let file = c"bench".as_ptr();
    let [mut c_lock, mut rust_lock, mut c_number, mut rust_number] = [0; 4];
    // SAFETY: the numbers and the barriers are only used here, and one thread is enough for
    // the barriers.
    unsafe {
        bench.compare(
            "AtomicLock and AtomicUnlock, 100",
            &mut || {
                for _ in 0..100 {
                    c__Thread_AtomicLock(&mut c_lock, file, 0);
                    c__Thread_AtomicUnlock(&mut c_lock, file, 0);
                }
            },
            &mut || {
                for _ in 0..100 {
                    _Thread_AtomicLock(&mut rust_lock, file, 0);
                    _Thread_AtomicUnlock(&mut rust_lock, file, 0);
                }
            },
        );
        bench.compare(
            "AtomicAdd, 100",
            &mut || {
                for i in 0..100 {
                    black_box(c__Thread_AtomicAdd(&mut c_number, i, file, 0));
                }
            },
            &mut || {
                for i in 0..100 {
                    black_box(_Thread_AtomicAdd(&mut rust_number, i, file, 0));
                }
            },
        );
        let c = c__Thread_CreateBarrier(1, file, 0);
        let rust = _Thread_CreateBarrier(1, file, 0);
        assert!(!c.is_null() && !rust.is_null());
        bench.compare(
            "WaitBarrier, one thread",
            &mut || {
                c__Thread_WaitBarrier(c, file, 0);
                take_calls();
            },
            &mut || {
                _Thread_WaitBarrier(rust, file, 0);
                take_calls();
            },
        );
        c__Thread_DestroyBarrier(c, file, 0);
        _Thread_DestroyBarrier(rust, file, 0);
    }
    take_calls();
}
