use dp_ffi::r_lightning::*;
use dp_ffi::r_modules::R_Modules_Start;
use dp_oracle::r_lightning::*;
use dp_oracle::r_modules::*;

use crate::Bench;

/// Most of the time goes into the made-up engine, which prints what it gets.
pub fn run(bench: &Bench) {
    let beam = [1; 16];
    let [viewer, start, end] = [
        [10.0, -20.0, 30.0],
        [100.0, 50.0, 0.0],
        [600.0, -300.0, 40.0],
    ];
    let add = |function: unsafe extern "C" fn(*const std::ffi::c_void)| {
        // SAFETY: the beam starts with the number of an entity, which is all that is read.
        unsafe {
            // Also forgets the polygons, as the engine does for each frame. With more and more of
            // them, each beam would take longer than the one before.
            oracle_set_lightning(12.5, &viewer, &start, &end, true);
            function(beam.as_ptr().cast());
        }
        dp_oracle::console();
    };
    // SAFETY: nothing else uses these.
    unsafe {
        clear_modules();
        c_R_LightningBeams_Init();
        R_LightningBeams_Init();
        c_R_Modules_Start();
        R_Modules_Start();
    }
    bench.compare(
        "CL_Beam_AddPolygons",
        &mut || add(c_CL_Beam_AddPolygons),
        &mut || add(CL_Beam_AddPolygons),
    );
    // Each start of the renderer needs a new texture.
    bench.compare(
        "CL_Beam_AddPolygons (texture)",
        &mut || {
            // SAFETY: as above.
            unsafe {
                c_R_Modules_Shutdown();
                c_R_Modules_Start();
            }
            add(c_CL_Beam_AddPolygons);
        },
        &mut || {
            // SAFETY: as above.
            unsafe {
                dp_ffi::r_modules::R_Modules_Shutdown();
                R_Modules_Start();
            }
            add(CL_Beam_AddPolygons);
        },
    );
}
