use dp_ffi::r_modules::R_Modules_Start;
use dp_ffi::r_sky::*;
use dp_oracle::r_modules::*;
use dp_oracle::r_sky::*;

use crate::Bench;

/// Images and drawing only cost what the made-up engine takes for them.
pub fn run(bench: &Bench) {
    let scene = |clouds| {
        // SAFETY: nothing else uses it.
        unsafe {
            let viewer = [100.0, -50.0, 20.0];
            oracle_set_sky(12.5, &viewer, 8192.0, &[0, 0, 640, 480], clouds, false, 0);
        }
    };
    let part = [10, 20, 300, 200];
    // SAFETY: nothing else uses these.
    unsafe {
        clear_modules();
        c_R_Sky_Init();
        R_Sky_Init();
        c_R_Modules_Start();
        R_Modules_Start();
    }
    let frames = |name: &str| {
        bench.compare(
            name,
            // SAFETY: as above.
            &mut || unsafe {
                c_R_SkyStartFrame();
                c_skyscissor = part;
                c_R_Sky();
                dp_oracle::console();
            },
            // SAFETY: as above.
            &mut || unsafe {
                R_SkyStartFrame();
                skyscissor.set(part);
                R_Sky();
                dp_oracle::console();
            },
        );
    };
    scene(0);
    frames("R_Sky (nothing)");
    scene(2);
    frames("R_Sky (clouds)");

    let files = c"\nsky_rt\nsky_lf\nsky_bk\nsky_ft\nsky_up\nsky_dn\n";
    // SAFETY: as above. All are C strings.
    unsafe { oracle_set_images(files.as_ptr(), 1) };
    bench.compare(
        "R_SetSkyBox",
        // SAFETY: as above.
        &mut || unsafe {
            c_R_ResetSkyBox();
            c_R_SetSkyBox(c"sky".as_ptr());
            dp_oracle::console();
        },
        // SAFETY: as above.
        &mut || unsafe {
            R_ResetSkyBox();
            R_SetSkyBox(c"sky".as_ptr());
            dp_oracle::console();
        },
    );
    frames("R_Sky (box)");
}
