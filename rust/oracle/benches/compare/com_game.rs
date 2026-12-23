use std::ptr::null;

use dp_ffi::com_game::*;
use dp_oracle::{com_game::*, files::oracle_set_arguments};

use crate::Bench;

pub fn run(bench: &Bench) {
    let program = [
        c"/usr/games/darkplaces-sdl".as_ptr(),
        c"-basedir".as_ptr(),
        c"/usr/share/games".as_ptr(),
        c"-game".as_ptr(),
        c"mymod".as_ptr(),
        null(),
    ];
    // SAFETY: the list has five arguments and a null pointer.
    unsafe { oracle_set_arguments(5, program.as_ptr()) };
    bench.compare(
        "COM_InitGameType",
        // SAFETY: the arguments are set.
        &mut || unsafe { c_COM_InitGameType() },
        // SAFETY: as above.
        &mut || unsafe { COM_InitGameType() },
    );
    let directories = [c"rogue".as_ptr(), c"mymod".as_ptr()];
    // SAFETY: a version that exists.
    unsafe { oracle_game_version(0, -1, true) };
    bench.compare(
        "COM_ChangeGameTypeForGameDirs",
        // SAFETY: there are two directories.
        &mut || unsafe {
            c_COM_ChangeGameTypeForGameDirs(2, directories.as_ptr(), false, false);
        },
        // SAFETY: as above.
        &mut || unsafe {
            COM_ChangeGameTypeForGameDirs(2, directories.as_ptr(), false, false);
        },
    );
    // SAFETY: an empty list.
    unsafe { oracle_set_arguments(0, const { &[null()] }.as_ptr()) };
}
