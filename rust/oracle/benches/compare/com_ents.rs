use std::ptr::null_mut;

use dp_ffi::com_ents::*;
use dp_net::history::Frame;
use dp_oracle::com_ents::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    // 64 frames with 200 entities each. The numbers start at 0.
    // SAFETY: the stand-in for the allocator ignores the pool. All writes are to
    // the counter and the frame list at the start of the history.
    let history = unsafe {
        let d = EntityFrame_AllocDatabase(null_mut());
        EntityFrame_ClearDatabase(d);
        let words = d.cast::<i32>();
        words.write(64);
        for i in 0..64 {
            let frame = words.add(6 + 6 * i);
            frame.add(2).write(i as i32);
            frame.add(3).write(200 * i as i32);
            frame.add(4).write(200 * (i as i32 + 1));
        }
        d
    };
    // SAFETY: the last frame in the same allocation.
    let frame = unsafe { history.add(1).cast::<Frame>().sub(1) };
    bench.compare(
        "EntityFrame_FetchFrame 200",
        // SAFETY: both pointers are valid.
        &mut || unsafe { c_EntityFrame_FetchFrame(history, 63, frame) },
        // SAFETY: as above.
        &mut || unsafe { EntityFrame_FetchFrame(history, 63, frame) },
    );
    // SAFETY: allocated above and not used again.
    unsafe { EntityFrame_FreeDatabase(history) };
}
