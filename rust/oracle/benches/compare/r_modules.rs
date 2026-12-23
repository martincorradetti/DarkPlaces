use std::hint::black_box;

use dp_ffi::r_modules::*;
use dp_oracle::r_modules::*;

use crate::Bench;

unsafe extern "C" fn callback() {
    black_box(());
}

pub fn run(bench: &Bench) {
    let names = [
        c"GL_Backend",
        c"R_Textures",
        c"GL_Main",
        c"GL_Draw",
        c"R_Shadow",
        c"R_Sky",
        c"Models",
        c"R_Particles",
        c"R_Explosions",
        c"R_LightningBeams",
        c"CL_Video",
        c"sbar",
    ];
    for name in names {
        let name = name.as_ptr();
        // SAFETY: the names are never gone, and the function does nothing.
        unsafe {
            c_R_RegisterModule(name, callback, callback, callback, Some(callback), None);
            R_RegisterModule(name, callback, callback, callback, Some(callback), None);
            c_R_Modules_Start();
            R_Modules_Start();
        }
        dp_oracle::console();
    }
    bench.compare(
        "R_Modules_DeviceLost",
        // SAFETY: as above.
        &mut || unsafe { c_R_Modules_DeviceLost() },
        // SAFETY: as above.
        &mut || unsafe { R_Modules_DeviceLost() },
    );
    bench.compare(
        "R_Modules_Shutdown and Start",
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
