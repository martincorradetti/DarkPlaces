//! Replaces `snd_mem.c`; declared in `snd_main.h`. Only the client has it.
//!
//! Loads sounds by their names, and makes the buffer for what has been mixed.

use core::ffi::{c_char, c_uint, c_void};
use core::ptr;

use dp_audio::file::{self, Kind};

use crate::sound::{
    Bridge_LoadModule, Format, OGG_LoadVorbisFile, RenderBuffer, SCR_PopLoadingScreen,
    SCR_PushLoadingScreen, Sfx, developer_loading, snd_mempool, snd_renderbuffer,
};
use crate::{engine, raw};

unsafe extern "C" {
    /// Loads a WAV file, unless the sound is already loaded. Returns whether it is.
    fn S_LoadWavFile(filename: *const c_char, sfx: *mut Sfx) -> bool;
}

/// Makes a buffer for `sampleframes` frames, or for half a second if that is 0. Uses the
/// memory at `buffer`, unless that is null. Returns null if there is such memory, but not
/// how large it is.
///
/// # Safety
///
/// `format` must be readable. `buffer` must have space for that many frames, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Snd_CreateRingBuffer(
    format: *const Format,
    sampleframes: c_uint,
    buffer: *mut c_void,
) -> *mut RenderBuffer {
    if sampleframes == 0 && !buffer.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: the caller guarantees this. The engine gives cleared memory, or ends.
    unsafe {
        let format = *format;
        let size = size_of::<RenderBuffer>();
        let ringbuffer: *mut RenderBuffer =
            engine::allocate(snd_mempool, size, c"snd_mem.rs", line!()).cast();
        let maxframes = match sampleframes {
            0 => format.speed.wrapping_add(1) / 2,
            _ => sampleframes,
        };
        let ring = if buffer.is_null() {
            // Real formats are far from the largest number.
            let size = (maxframes as usize)
                .saturating_mul(format.width.into())
                .saturating_mul(format.channels.into());
            engine::allocate(snd_mempool, size, c"snd_mem.rs", line!())
        } else {
            buffer
        };
        ringbuffer.write(RenderBuffer {
            format,
            ring: ring.cast(),
            maxframes,
            startframe: 0,
            endframe: 0,
        });
        ringbuffer
    }
}

/// Loads a sound, unless that was done or tried before. Returns whether it is loaded.
/// With `complain`, prints a message if there is no file for it.
///
/// # Safety
///
/// `sfx` must be a known sound.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn S_LoadSound(sfx: *mut Sfx, complain: bool) -> bool {
    // SAFETY: the caller guarantees this. While other functions run, only
    // the name of the sound is borrowed, and none changes that.
    unsafe {
        if !(*sfx).fetcher.is_null() {
            return true;
        }
        // `S_PrecacheSound` clears this flag to try again.
        if (*sfx).flags & Sfx::FILEMISSING != 0 || snd_renderbuffer.is_null() {
            return false;
        }

        // For the case that the file doesn't say what it is.
        (*sfx).volume_peak = 0.0;

        let name = (&raw const (*sfx).name).cast::<c_char>();
        if developer_loading.integer != 0 {
            engine::Con_Printf(c"loading sound %s\n".as_ptr(), name);
        }
        SCR_PushLoadingScreen(name, 1.0);
        // This has a copy of each name that it tries.
        let loaded = file::find(raw::text(name), |kind, file| {
            let file = file.as_ptr();
            match kind {
                Kind::Wave => S_LoadWavFile(file, sfx),
                Kind::Ogg => OGG_LoadVorbisFile(file, sfx),
                Kind::Module => Bridge_LoadModule(file, sfx),
            }
        });
        if !loaded {
            (*sfx).flags |= Sfx::FILEMISSING;
            if complain {
                engine::Con_Printf(c"^1Failed to load sound \"%s\"\n".as_ptr(), name);
            }
        }
        SCR_PopLoadingScreen(false);
        loaded
    }
}
