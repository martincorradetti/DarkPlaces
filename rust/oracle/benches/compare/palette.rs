use dp_ffi::palette::*;
use dp_oracle::{console, palette::*};

use crate::Bench;

pub fn run(bench: &Bench) {
    let mut out = [[0; 256]; 2];
    let [c, rust] = &mut out;
    bench.compare(
        "BuildGammaTable16 256",
        // SAFETY: the table has this size.
        &mut || unsafe { c_BuildGammaTable16(1.0, 1.3, 1.1, 0.02, 1.2, c.as_mut_ptr(), 256) },
        // SAFETY: as above.
        &mut || unsafe { BuildGammaTable16(1.0, 1.3, 1.1, 0.02, 1.2, rust.as_mut_ptr(), 256) },
    );
    bench.compare(
        "Palette_Init",
        &mut || {
            // SAFETY: no conditions, and the console is emptied before it is full.
            unsafe { c_Palette_Init() };
            console();
        },
        &mut || {
            Palette_Init();
            console();
        },
    );
}
