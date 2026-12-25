use std::hint::black_box;

use dp_ffi::gl_rmain_framedata::*;
use dp_oracle::gl_rmain_framedata::*;

use crate::Bench;

pub fn run(bench: &Bench) {
    let data = [1.0_f32; 300];
    let size = size_of_val(&data);
    let data = data.as_ptr().cast();
    // SAFETY: nothing else uses the memory for frames, and the data has this size.
    unsafe {
        oracle_quiet_buffers(true);
        for kind in -1..4 {
            oracle_set_frame_size(kind, 1.0);
        }
        bench.compare(
            "R_FrameData_Store, 500 times",
            &mut || {
                c_R_FrameData_NewFrame();
                for _ in 0..500 {
                    black_box(c_R_FrameData_Store(size, data));
                }
            },
            &mut || {
                R_FrameData_NewFrame();
                for _ in 0..500 {
                    black_box(R_FrameData_Store(size, data));
                }
            },
        );
        let mut offset = 0;
        bench.compare(
            "R_BufferData_Store, 500 times",
            &mut || {
                c_R_BufferData_NewFrame();
                for _ in 0..500 {
                    black_box(c_R_BufferData_Store(size, data, 0, &mut offset));
                }
            },
            &mut || {
                let mut offset = 0;
                R_BufferData_NewFrame();
                for _ in 0..500 {
                    black_box(R_BufferData_Store(size, data, 0, &mut offset));
                }
            },
        );
    }
    dp_oracle::console();
}
