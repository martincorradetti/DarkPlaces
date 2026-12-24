use std::ffi::{c_char, c_int};
use std::hint::black_box;

use dp_ffi::snd_ogg::OGG_LoadVorbisFile;
use dp_ffi::snd_wav::wav_fetcher;
use dp_ffi::sound::{Channel, Sfx};
use dp_oracle::{console, snd_ogg::*, sound::*};

use crate::Bench;

type Load = unsafe extern "C" fn(*const c_char, *mut Sfx) -> bool;

/// A sound that is being played.
struct Playing {
    sfx: Sfx,
    channel: Channel,
}

impl Playing {
    /// Plays 1000 frames from each of these on.
    fn play(&mut self, places: impl Iterator<Item = c_int>, samples: &mut [f32]) {
        // SAFETY: a loaded sound that is only used here, and there is space for the samples.
        unsafe {
            let get = (*self.sfx.fetcher).getsamplesfloat.unwrap();
            for first in places {
                get(
                    &mut self.channel,
                    &mut self.sfx,
                    first,
                    1000,
                    samples.as_mut_ptr(),
                );
                black_box(&mut *samples);
            }
        }
    }
}

pub fn run(bench: &Bench) {
    open_made_up();
    let name = c"bench.ogg".as_ptr();
    let made_up = MadeUp {
        channels: 2,
        rate: 44100,
        frames: 88200,
        total: 88200,
        ..MadeUp::SHORT
    };
    let tags = ["LOOP_START=100.5", "REPLAYGAIN_TRACK_GAIN=-3.5 dB"].map(str::to_owned);
    // The library is the same for both, and most of the time is spent there.
    for (frames, title) in [(100, "100 samples"), (88200, "2 s, stereo")] {
        let made_up = MadeUp {
            frames,
            total: frames.into(),
            ..made_up
        };
        let file = made_up.file(Some(&tags));
        let load = |function: Load| {
            let mut sfx = new_sound("bench.ogg");
            // SAFETY: a complete sound that is only used here, and freed in the end.
            unsafe {
                assert!(function(name, &mut sfx));
                wav_fetcher.freesfx.unwrap()(&mut sfx);
            }
            console();
        };
        // SAFETY: the file is replaced below, and there is only one thread.
        unsafe {
            oracle_set_library_quiet(true);
            oracle_set_streaming(0, 1.0);
            oracle_set_sound_file(file.as_ptr(), file.len());
        }
        bench.compare(
            &format!("OGG_LoadVorbisFile, {title}"),
            &mut || load(c_OGG_LoadVorbisFile),
            &mut || load(OGG_LoadVorbisFile),
        );
    }

    let file = made_up.file(None);
    // SAFETY: as above. Zeros are a valid channel.
    let [mut c, mut rust] = unsafe {
        oracle_set_streaming(2, 1.0);
        oracle_set_sound_file(file.as_ptr(), file.len());
        [c_OGG_LoadVorbisFile as Load, OGG_LoadVorbisFile as Load].map(|function| {
            let mut playing = Playing {
                sfx: new_sound("bench.ogg"),
                channel: std::mem::zeroed(),
            };
            assert!(function(name, &mut playing.sfx));
            playing
        })
    };
    let mut samples = [vec![0.0; 2000], vec![0.0; 2000]];
    let [c_samples, rust_samples] = &mut samples;
    // What is there already, and the whole sound.
    bench.compare(
        "getsamplesfloat, Ogg, 1000",
        &mut || c.play([500].into_iter(), c_samples),
        &mut || rust.play([500].into_iter(), rust_samples),
    );
    bench.compare(
        "getsamplesfloat, Ogg, 2 s",
        &mut || c.play((0..87000).step_by(1000), c_samples),
        &mut || rust.play((0..87000).step_by(1000), rust_samples),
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
        oracle_set_library_quiet(false);
        oracle_set_sound_file(std::ptr::null(), 0);
    }
    console();
}
