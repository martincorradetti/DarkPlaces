use core::ffi::{CStr, c_int, c_void};

use dp_ffi::sv_save::*;
use dp_oracle::console;
use dp_oracle::files::with_files;
use dp_oracle::sv_save::*;

use crate::Bench;

/// A game with 500 entities and 1,000 texts. Files only cost what the made-up engine takes for
/// them.
pub fn run(bench: &Bench) {
    // SAFETY: nothing else uses the server. The lists have enough space.
    unsafe {
        oracle_new_game(true, false, 1, 1, 500, 0.0);
        oracle_set_map(c"start".as_ptr(), 100.0);
        for entity in 0..500 {
            for i in 0..12 {
                *oracle_saved_numbers(0, entity).add(i) = (entity * 7 % 90 + i as c_int) as f32;
            }
            *oracle_saved_numbers(0, entity).add(9) = 0.0;
        }
        let program = oracle_saved_program(0);
        let list = BufStr_FindCreateReplace(program, 0, SAVED, c"string".as_ptr());
        for i in 0..1_000 {
            let text = c"a text of the game with a \"quoted\" part\n";
            BufStr_Set(program, list, i, text.as_ptr());
        }
        let server = Bridge_SavedServer();
        for i in 1..200 {
            for names in [server.model_names, server.sound_names] {
                let name = c"progs/player.mdl".to_bytes_with_nul();
                let to = names.add(i).cast::<u8>();
                to.copy_from_nonoverlapping(name.as_ptr(), name.len());
            }
        }
    }
    let command = |command: unsafe extern "C" fn(*mut c_void), name: &CStr| {
        let words = [name.as_ptr(), c"game".as_ptr()];
        // SAFETY: C strings.
        let failed = unsafe { oracle_try_command(command, 2, words.as_ptr()) };
        assert!(!failed);
        console();
    };
    let written = || {
        let mut length = 0;
        // SAFETY: that many bytes, until something else is written.
        unsafe {
            let data = oracle_written(&mut length);
            core::slice::from_raw_parts(data, length)
        }
    };
    bench.compare(
        "SV_Savegame_f",
        &mut || {
            command(c_SV_Savegame_f, c"save");
            written();
        },
        &mut || {
            command(SV_Savegame_f, c"save");
            written();
        },
    );
    command(SV_Savegame_f, c"save");
    let file = written().to_vec();
    with_files(&[(c"game.sav", Some(&file))], || {
        bench.compare(
            "SV_Loadgame_f",
            &mut || command(c_SV_Loadgame_f, c"load"),
            &mut || command(SV_Loadgame_f, c"load"),
        );
    });
}
