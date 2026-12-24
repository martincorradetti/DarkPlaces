use std::ffi::{c_char, c_int};
use std::hint::black_box;

use dp_ffi::snd_xmp::{XMP_CloseLibrary, XMP_LoadModFile, XMP_OpenLibrary};
use dp_ffi::sound::{Channel, Sfx};
use dp_oracle::cap_ogg::oracle_set_encoder;
use dp_oracle::snd_ogg::oracle_set_library;
use dp_oracle::{console, snd_xmp::*, sound::*};

use crate::Bench;

type Load = unsafe extern "C" fn(*const c_char, *mut Sfx) -> bool;

/// A module that is being played.
struct Playing {
    sfx: Sfx,
    channel: Channel,
    next: c_int,
}

impl Playing {
    /// Plays the next 1000 frames so many times.
    fn play(&mut self, times: usize, samples: &mut [f32]) {
        // SAFETY: a loaded sound that is only used here, and there is space for the samples.
        unsafe {
            let get = (*self.sfx.fetcher).getsamplesfloat.unwrap();
            for _ in 0..times {
                let samples = samples.as_mut_ptr();
                get(&mut self.channel, &mut self.sfx, self.next, 1000, samples);
                self.next = (self.next + 1000) % (1 << 29);
                black_box(samples);
            }
        }
        console();
    }
}

pub fn run(bench: &Bench) {
    // For the library that is made up: any numbers, and no end.
    let mut file = b"TUNE".to_vec();
    file.extend(7_u32.to_ne_bytes());
    file.extend((-1_i32).to_ne_bytes());
    file.resize(100_000, 0);
    let name = c"bench.xm".as_ptr();
    // SAFETY: the file exists until it is replaced, and there is only one thread.
    unsafe {
        oracle_set_library(4);
        oracle_set_encoder(0, -1, 0, false, false);
        oracle_set_tuner(0x04_06_00, 1 << 30);
        oracle_set_mixer(48000, 2, 2);
        oracle_set_sound_file(file.as_ptr(), file.len());
        assert!(c_XMP_OpenLibrary() && XMP_OpenLibrary());
    }
    console();

    // The library is the same for both, and much of the time is spent there.
    let load = |function: Load| {
        let mut sfx = new_sound("bench.xm");
        // SAFETY: a complete sound that is only used here, and freed in the end.
        unsafe {
            assert!(function(name, &mut sfx));
            (*sfx.fetcher).freesfx.unwrap()(&mut sfx);
        }
        console();
    };
    bench.compare(
        "XMP_LoadModFile, 100 KB",
        &mut || load(c_XMP_LoadModFile),
        &mut || load(XMP_LoadModFile),
    );

    let [mut c, mut rust] = [c_XMP_LoadModFile as Load, XMP_LoadModFile as Load].map(|function| {
        let mut playing = Playing {
            sfx: new_sound("bench.xm"),
            // SAFETY: zeros are a valid channel.
            channel: unsafe { std::mem::zeroed() },
            next: 0,
        };
        // SAFETY: a complete sound.
        assert!(unsafe { function(name, &mut playing.sfx) });
        playing
    });
    let mut samples = [vec![0.0; 2000], vec![0.0; 2000]];
    let [c_samples, rust_samples] = &mut samples;
    bench.compare(
        "getsamplesfloat, module, 2 s",
        &mut || c.play(96, c_samples),
        &mut || rust.play(96, rust_samples),
    );
    for playing in [&mut c, &mut rust] {
        // SAFETY: nothing uses the sounds any more.
        unsafe {
            let fetcher = &*playing.sfx.fetcher;
            fetcher.stopchannel.unwrap()(&mut playing.channel);
            fetcher.freesfx.unwrap()(&mut playing.sfx);
        }
    }
    // SAFETY: the benchmarks of other files have their own.
    unsafe {
        c_XMP_CloseLibrary();
        XMP_CloseLibrary();
        oracle_set_sound_file(std::ptr::null(), 0);
    }
    console();
}
