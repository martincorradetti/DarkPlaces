use dp_ffi::r_stats::*;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::r_stats::*;
use dp_render::stats::COUNT;

use crate::Bench;

/// A frame with ten measured parts. Drawing only costs what the made-up engine takes for it.
pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses these.
    unsafe {
        let place = [100.0, -50.0, 20.0];
        oracle_set_clock(100.0, 1);
        oracle_set_scene(
            50.0,
            20.0,
            &place,
            &place,
            1.0,
            1.0,
            100,
            c"start".as_ptr(),
            3,
        );
        for (setting, value) in [
            ((&raw mut c_r_speeds_graph_length).cast(), 1024.0),
            ((&raw mut c_r_speeds_graph_seconds).cast(), 2.0),
            ((&raw mut c_r_speeds_graph_width).cast(), 256.0),
            ((&raw mut c_r_speeds_graph_height).cast(), 128.0),
            ((&raw mut c_r_speeds_graph_maxtimedelta).cast(), 16667.0),
            ((&raw mut c_r_speeds_graph_maxdefault).cast(), 100.0),
            (own(&r_speeds_graph_length), 1024.0),
            (own(&r_speeds_graph_seconds), 2.0),
            (own(&r_speeds_graph_width), 256.0),
            (own(&r_speeds_graph_height), 128.0),
            (own(&r_speeds_graph_maxtimedelta), 16667.0),
            (own(&r_speeds_graph_maxdefault), 100.0),
        ] {
            oracle_change_value(setting, value);
        }
    }
    for (name, speeds, graph) in [
        ("R_TimeReport_EndFrame (hidden)", 0, 0.0),
        ("R_TimeReport_EndFrame (text)", 3, 0.0),
        ("R_TimeReport_EndFrame (graph)", 0, 1.0),
    ] {
        // SAFETY: as above. Both versions use the same graph.
        unsafe {
            oracle_set_screen(speeds, 1024.0, 768.0, 24);
            oracle_change_value((&raw mut c_r_speeds_graph).cast(), graph);
            oracle_change_value(own(&r_speeds_graph), graph);
            c_R_TimeReport_BeginFrame();
            R_TimeReport_BeginFrame();
            let statistics = std::array::from_fn::<_, COUNT, _>(|i| i as i32 * 10);
            bench.compare(
                name,
                &mut || {
                    oracle_set_statistics(&statistics);
                    (0..10).for_each(|_| c_R_TimeReport(c"world".as_ptr()));
                    c_R_TimeReport_EndFrame();
                    dp_oracle::console();
                },
                &mut || {
                    oracle_set_statistics(&statistics);
                    (0..10).for_each(|_| R_TimeReport(c"world".as_ptr()));
                    R_TimeReport_EndFrame();
                    dp_oracle::console();
                },
            );
        }
    }
}

fn own<T>(setting: &'static T) -> *mut std::ffi::c_void {
    (&raw const *setting).cast_mut().cast()
}
