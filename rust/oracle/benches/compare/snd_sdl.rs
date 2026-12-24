use dp_ffi::snd_sdl::*;
use dp_ffi::sound::Format;
use dp_oracle::mixer::oracle_set_effects;
use dp_oracle::snd_sdl::*;

use crate::Bench;

/// A device that asks for blocks of 1024 frames, in stereo with 16 bits.
pub fn run(bench: &Bench) {
    const BLOCK: usize = 1024;
    let mut format = Format {
        speed: 48000,
        width: 2,
        channels: 2,
    };
    let format = &raw mut format;
    let mut c_stream = vec![0; BLOCK * 4];
    let mut rust_stream = c_stream.clone();
    // SAFETY: nothing else uses the device, and the streams have this size.
    unsafe {
        oracle_audio_device().write(Device {
            fails: 0,
            number: 2,
            speed: 48000,
            channels: 2,
            block: BLOCK as i32,
            callback: std::ptr::null(),
        });
        oracle_set_audio(20.0, 1, false, false, false);
        oracle_set_effects(0, 0.0, false, false);
        let buffer = oracle_render_buffer();
        let before = *buffer;
        let ask = |first: u32, stream: &mut [u8]| {
            ((**buffer).startframe, (**buffer).endframe) = (first, first + 2048);
            oracle_ask_for_sound(stream.as_mut_ptr(), stream.len() as i32);
        };
        assert!(c_SndSys_Init(format));
        let (c, c_ring) = ((*oracle_audio_device()).callback, *buffer);
        assert!(SndSys_Init(format));
        let (rust, rust_ring) = ((*oracle_audio_device()).callback, *buffer);
        for (name, first) in [
            ("1024 frames for the device", 100),
            ("1024 frames, around the end", 23500),
        ] {
            bench.compare(
                name,
                &mut || {
                    (*oracle_audio_device()).callback = c;
                    *buffer = c_ring;
                    ask(first, &mut c_stream);
                },
                &mut || {
                    (*oracle_audio_device()).callback = rust;
                    *buffer = rust_ring;
                    ask(first, &mut rust_stream);
                },
            );
        }
        SndSys_Shutdown();
        *buffer = c_ring;
        c_SndSys_Shutdown();
        *buffer = before;
        dp_oracle::console();
    }
}
