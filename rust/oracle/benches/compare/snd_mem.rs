use std::ffi::c_uint;
use std::hint::black_box;

use dp_ffi::snd_mem::{S_LoadSound, Snd_CreateRingBuffer};
use dp_ffi::sound::{Format, Sfx};
use dp_oracle::{console, files::with_files, sound::*};

use crate::Bench;

type Load = unsafe extern "C" fn(*mut Sfx, bool) -> bool;

pub fn run(bench: &Bench) {
    dp_oracle::snd_ogg::open_made_up();
    let mut loaded = new_sound("bench.wav");
    loaded.fetcher = &raw const dp_ffi::snd_wav::wav_fetcher;
    let loaded = &raw mut loaded;
    // What the mixer does for each sound.
    let again = |function: Load| {
        for _ in 0..100 {
            // SAFETY: a complete sound that is only used here.
            black_box(unsafe { function(black_box(loaded), true) });
        }
    };
    bench.compare(
        "S_LoadSound, 100 loaded",
        &mut || again(c_S_LoadSound),
        &mut || again(S_LoadSound),
    );

    // The names of the files take part of the time, looking for them the rest.
    let missing = |function: Load| {
        let mut sfx = new_sound("weapons/bench.wav");
        // SAFETY: as above.
        assert!(!unsafe { function(&mut sfx, false) });
        console();
    };
    with_files(&[], || {
        bench.compare(
            "S_LoadSound, missing",
            &mut || missing(c_S_LoadSound),
            &mut || missing(S_LoadSound),
        );
    });

    let format = Format {
        speed: 48000,
        width: 2,
        channels: 2,
    };
    let mut memory = [0_u8; 4000];
    let mut create = |function: unsafe extern "C" fn(_, c_uint, _) -> _| {
        // SAFETY: there is enough memory for the frames, and the buffer is freed.
        unsafe {
            let new: *mut dp_ffi::sound::RenderBuffer =
                function(&raw const format, 1000, memory.as_mut_ptr().cast());
            _Mem_Free(new.cast(), c"bench".as_ptr(), 0);
        }
    };
    let create = std::cell::RefCell::new(&mut create);
    bench.compare(
        "Snd_CreateRingBuffer",
        &mut || create.borrow_mut()(c_Snd_CreateRingBuffer),
        &mut || create.borrow_mut()(Snd_CreateRingBuffer),
    );
}
