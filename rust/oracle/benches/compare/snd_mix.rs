use std::ffi::c_int;

use dp_ffi::snd_mix::{S_MixToBuffer, S_SetUnderwaterIntensity};
use dp_ffi::sound::Format;
use dp_oracle::{Rng, mixer::*, sound::*};

use crate::Bench;

const FRAMES: usize = 1024;

pub fn run(bench: &Bench) {
    let mut rng = Rng(101);
    let mut samples: Vec<i16> = (0..60_000).map(|_| rng.bits() as i16 / 64).collect();
    // The kind of sounds, how many are played, the speakers, bytes per sample, and
    // whether there are effects.
    for (name, channels, count, speakers_count, width, effects) in [
        ("mono", 32, 1, 2, 2, false),
        ("stereo", 32, 2, 2, 2, false),
        ("mono, 8 speakers", 32, 1, 8, 2, false),
        ("stereo, 8 speakers", 32, 2, 8, 2, false),
        ("no sounds, 16 bits", 0, 1, 2, 2, false),
        ("no sounds, 32 bits", 0, 1, 2, 4, false),
        ("no sounds, 8 speakers", 0, 1, 8, 2, false),
        ("no sounds, effects", 0, 1, 2, 2, true),
    ] {
        let mut sfx = new_sound("bench.wav");
        sfx.format = Format {
            speed: 22050,
            width: 2,
            channels: count,
        };
        sfx.total_length = (samples.len() / usize::from(count)) as u32;
        sfx.fetcher = &raw const dp_ffi::snd_wav::wav_fetcher;
        sfx.fetcher_data = samples.as_mut_ptr().cast();
        let format = Format {
            speed: 48000,
            width,
            channels: speakers_count as u16,
        };
        let mut out = vec![0_u32; FRAMES * 8];
        // SAFETY: complete channels with a complete sound, and there is enough space.
        unsafe {
            oracle_set_output(&format, &speakers(speakers_count));
            oracle_set_effects(c_int::from(effects), 1.0, true, false);
            oracle_set_underwater(effects, 1.0);
            c_S_SetUnderwaterIntensity();
            S_SetUnderwaterIntensity();
            let list = oracle_channels(channels);
            for i in 0..channels as usize {
                *list.add(i) = std::mem::zeroed();
                (*list.add(i)).sfx = &mut sfx;
                (*list.add(i)).flags = 1 << 1; // CHANNELFLAG_FORCELOOP
                (*list.add(i)).position = 1000.0 * i as f64;
                (*list.add(i)).mixspeed = 1.0;
                (*list.add(i)).volume = [0.3; 8];
            }
            let stream = out.as_mut_ptr().cast();
            bench.compare(
                &format!("S_MixToBuffer, {name}"),
                &mut || c_S_MixToBuffer(stream, FRAMES as u32),
                &mut || S_MixToBuffer(stream, FRAMES as u32),
            );
            oracle_channels(0);
        }
    }
}
