use std::ffi::{c_int, c_void};

use dp_ffi::r_explosion::*;
use dp_ffi::r_modules::{R_Modules_NewMap, R_Modules_Shutdown, R_Modules_Start};
use dp_oracle::r_explosion::*;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::r_modules::*;

use crate::Bench;

/// Traces and drawing only cost what the made-up engine takes for them.
pub fn run(bench: &Bench) {
    let place = [10.0, -20.0, 30.0];
    let walls = [[0.0, 0.0, 1.0, 10.0], [0.6, 0.0, 0.8, -40.0]];
    let time = |time| {
        // SAFETY: nothing else uses it.
        unsafe { oracle_set_renderer(time, 0.0, 0.0, 1.0, 0) };
    };
    // SAFETY: nothing else uses these.
    unsafe {
        clear_modules();
        c_R_Explosion_Init();
        R_Explosion_Init();
        c_R_Modules_Start();
        R_Modules_Start();
        dp_oracle::console();
        oracle_set_explosions(&[0.5, 1.5, 0.0, 16.0, 128.0]);
        oracle_set_walls(walls.as_ptr(), walls.len() as c_int, 0, 16.0);
    }
    for clip in [true, false] {
        // SAFETY: as above.
        unsafe {
            oracle_change_value((&raw mut c_r_explosionclip).cast(), clip.into());
            let setting = (&raw const r_explosionclip).cast_mut().cast::<c_void>();
            oracle_change_value(setting, clip.into());
        }
        bench.compare(
            if clip {
                "explosion in 20 frames, clipped"
            } else {
                "explosion in 20 frames"
            },
            // SAFETY: as above. The place is readable.
            &mut || unsafe {
                time(10.0);
                c_R_NewExplosion(&place);
                for frame in 0..20 {
                    time(10.0 + 0.02 * f64::from(frame));
                    dp_oracle::meshqueue::c_R_MeshQueue_BeginScene();
                    c_R_DrawExplosions();
                }
                c_R_Modules_NewMap();
                dp_oracle::console();
            },
            // SAFETY: as above.
            &mut || unsafe {
                time(10.0);
                R_NewExplosion(&place);
                for frame in 0..20 {
                    time(10.0 + 0.02 * f64::from(frame));
                    dp_ffi::meshqueue::R_MeshQueue_BeginScene();
                    R_DrawExplosions();
                }
                R_Modules_NewMap();
                dp_oracle::console();
            },
        );
    }
    bench.compare(
        "R_Modules_Start (explosions)",
        // SAFETY: as above.
        &mut || unsafe {
            c_R_Modules_Shutdown();
            c_R_Modules_Start();
            dp_oracle::console();
        },
        // SAFETY: as above.
        &mut || unsafe {
            R_Modules_Shutdown();
            R_Modules_Start();
            dp_oracle::console();
        },
    );
}
