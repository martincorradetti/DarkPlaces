//! Replaces `snd_wav.c`; declared in `snd_wav.h`. Only the client has it.
//!
//! Loads WAV files, and reads samples of sounds that are in memory as they are played.
//! Ogg files that aren't streamed use the second part too.

use core::ffi::{c_char, c_int};

use dp_audio::wav::{self, Problem, Refusal};

use crate::sound::{Channel, FS_LoadFile, Fetcher, Format, Sfx, developer_loading, snd_mempool};
use crate::{engine, raw};

/// Reads samples that [`S_LoadWavFile`] or the Ogg loader stored.
///
/// # Safety
///
/// `sfx` must be loaded, its data has to contain these samples, and `outsamplesfloat`
/// must have space for them.
unsafe extern "C" fn get_samples(
    _ch: *mut Channel,
    sfx: *mut Sfx,
    firstsampleframe: c_int,
    numsampleframes: c_int,
    outsamplesfloat: *mut f32,
) {
    // SAFETY: the caller guarantees this. Each sample of 2 bytes is at an even address,
    // because the memory is aligned.
    unsafe {
        let channels = c_int::from((*sfx).format.channels);
        let first = firstsampleframe as isize * channels as isize;
        let count = raw::length(numsampleframes.wrapping_mul(channels));
        let data = (*sfx).fetcher_data;
        let out = raw::slice_mut(outsamplesfloat, count);
        if (*sfx).format.width == 2 {
            let samples = raw::slice(data.cast::<i16>().wrapping_offset(first), count);
            for (out, sample) in out.iter_mut().zip(samples) {
                *out = f32::from(*sample) * (1.0 / 32768.0);
            }
        } else {
            let samples = raw::slice(data.cast::<i8>().wrapping_offset(first), count);
            for (out, sample) in out.iter_mut().zip(samples) {
                *out = f32::from(*sample) * (1.0 / 128.0);
            }
        }
    }
}

/// Frees the samples of a sound.
///
/// # Safety
///
/// `sfx` must be loaded, and not be played any more.
unsafe extern "C" fn free_sfx(sfx: *mut Sfx) {
    // SAFETY: the caller guarantees this.
    unsafe { engine::free((*sfx).fetcher_data, c"snd_wav.rs", line!()) };
}

/// The functions for sounds that are in memory as they are played.
#[unsafe(no_mangle)]
pub static wav_fetcher: Fetcher = Fetcher {
    getsamplesfloat: Some(get_samples),
    stopchannel: None,
    freesfx: Some(free_sfx),
};

/// Loads a WAV file, unless the sound is already loaded. Returns whether it is.
///
/// # Safety
///
/// `filename` must be a string and `sfx` a known sound, which nothing plays yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn S_LoadWavFile(filename: *const c_char, sfx: *mut Sfx) -> bool {
    // SAFETY: the caller guarantees both. The file belongs to this function until it is
    // freed, and nothing refers to it after that.
    unsafe {
        if !(*sfx).fetcher.is_null() {
            return true;
        }
        let mut size = 0;
        let data = FS_LoadFile(filename, snd_mempool, false, &mut size);
        if data.is_null() {
            return false;
        }
        // Files of 2 GiB or more are refused.
        let file = raw::slice(data, c_int::try_from(size).map_or(0, raw::length));
        let loaded = wav::is_wave(file) && {
            if developer_loading.integer >= 2 {
                engine::Con_Printf(c"Loading WAV file \"%s\"\n".as_ptr(), filename);
            }
            load(file, sfx)
        };
        engine::free(data.cast(), c"snd_wav.rs", line!());
        loaded
    }
}

/// Fills a sound with the contents of a file. Returns whether that is possible.
///
/// # Safety
///
/// `sfx` must be a known sound that isn't loaded.
unsafe fn load(file: &[u8], sfx: *mut Sfx) -> bool {
    let (wave, problem) = wav::read(file);
    // SAFETY: the caller guarantees this, and the formats fit the arguments. The mixer
    // doesn't touch the sound before `fetcher` is set.
    unsafe {
        let name = (&raw const (*sfx).name).cast::<c_char>();
        match problem {
            None => {}
            Some(Problem::NoRiff) => engine::Con_Print(c"Missing RIFF/WAVE chunks\n".as_ptr()),
            Some(Problem::NoFormat) => engine::Con_Print(c"Missing fmt chunk\n".as_ptr()),
            Some(Problem::NotPcm) => engine::Con_Print(c"Microsoft PCM format only\n".as_ptr()),
            Some(Problem::NoData) => engine::Con_Print(c"Missing data chunk\n".as_ptr()),
            Some(Problem::LoopTooLong) => {
                engine::Con_Printf(c"Sound %s has a bad loop length\n".as_ptr(), name);
            }
        }
        let wave = match wave {
            Ok(wave) => wave,
            Err(Refusal::Channels(channels)) => {
                engine::Con_Printf(
                    c"%s has an unsupported number of channels (%i)\n".as_ptr(),
                    name,
                    channels,
                );
                return false;
            }
            Err(Refusal::Damaged) => {
                engine::Con_Printf(c"%s is damaged\n".as_ptr(), name);
                return false;
            }
        };

        // Null if there is nothing to store.
        let samples = engine::allocate(snd_mempool, wave.size(), c"snd_wav.rs", line!());
        wave.convert(raw::slice_mut(samples.cast(), wave.size()));
        (*sfx).format = Format {
            speed: wave.rate,
            width: wave.width,
            channels: wave.channels,
        };
        (*sfx).fetcher_data = samples;
        (*sfx).total_length = wave.length;
        (*sfx).loopstart = wave.loop_start;
        (*sfx).memsize = (*sfx).memsize.wrapping_add(file.len());
        (*sfx).flags &= !Sfx::STREAMED;
        (*sfx).fetcher = &raw const wav_fetcher;
        true
    }
}
