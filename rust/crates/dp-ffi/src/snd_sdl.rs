//! Replaces `snd_sdl.c`; declared in `snd_main.h`. Only the client has it.
//!
//! Plays sounds with SDL. A thread of SDL asks for them, and has the lock of the device
//! then. The main thread takes the same lock while it writes to the ring or changes
//! channels. Some numbers are read and written without a lock, as in C.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::Relaxed};

use dp_audio::output::{self, Pending};

use crate::engine::{self, Setting};
use crate::raw;
use crate::sound::{Format, RenderBuffer, snd_renderbuffer, snd_usethreadedmixing};

/// `SND_CHANNELLAYOUT_AUTO`
const LAYOUT_AUTO: c_int = 0;
/// `SND_CHANNELLAYOUT_STANDARD`
const LAYOUT_STANDARD: f32 = 1.0;

/// Writes the sound that is played next.
type Callback = unsafe extern "C" fn(userdata: *mut c_void, stream: *mut u8, len: c_int);

/// `audiospec_t` in `rust/bridge_sdl.c`: what a device plays.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Spec {
    /// Frames per second. A frame has a sample for each channel.
    speed: c_int,
    /// SDL's number for how samples are stored.
    format: c_int,
    channels: c_int,
    /// How many frames the device asks for at once.
    block: c_int,
}

unsafe extern "C" {
    /// Whether [`snd_usethreadedmixing`] can be used.
    static mut snd_threaded: bool;
    /// Whether to play silence.
    static mut snd_blocked: bool;
    /// How many milliseconds the device should ask for at once.
    static mut snd_bufferlength: Setting;
    /// The order of the channels for more than two speakers.
    static mut snd_channellayout: Setting;
    static developer_insane: Setting;
    /// Whether the player uses this window.
    static mut vid_activewindow: bool;

    /// Mixes the sounds that are played now, that many frames.
    fn S_MixToBuffer(stream: *mut c_void, bufferframes: c_uint);
    fn Snd_CreateRingBuffer(
        format: *const Format,
        sampleframes: c_uint,
        buffer: *mut c_void,
    ) -> *mut RenderBuffer;
    /// Changes the value of a setting.
    fn Cvar_SetValueQuick(setting: *mut Setting, value: f32);

    // Devices are numbers.
    /// What the last error was.
    fn SDL_GetError() -> *const c_char;
    /// Starts or stops asking for sound.
    fn SDL_PauseAudioDevice(device: c_uint, pause: c_int);
    /// Waits until the callback has returned for the last time.
    fn SDL_CloseAudioDevice(device: c_uint);
    fn SDL_LockAudioDevice(device: c_uint);
    fn SDL_UnlockAudioDevice(device: c_uint);

    // These are in `rust/bridge_sdl.c`.
    fn Bridge_InitAudio() -> c_int;
    fn Bridge_AudioFormat(width: c_int) -> c_int;
    fn Bridge_OpenAudioDevice(
        wanted: *const Spec,
        callback: Callback,
        obtained: *mut Spec,
    ) -> c_int;
}

/// How many frames the device has asked for. Only its thread changes this while it runs.
static PLAYED: AtomicU32 = AtomicU32::new(0);
/// The device, or 0.
static DEVICE: AtomicI32 = AtomicI32::new(0);

fn device() -> c_uint {
    DEVICE.load(Relaxed) as c_uint
}

/// Writes the next `len` bytes of sound to `stream`. This runs in a thread of SDL, which
/// has the lock of the device.
unsafe extern "C" fn play(_userdata: *mut c_void, stream: *mut u8, len: c_int) {
    // SAFETY: the buffer exists as long as the device is open, and the main thread only
    // writes to its samples while it has the lock. What both change without the lock is only
    // accessed as single numbers.
    unsafe {
        let buffer = snd_renderbuffer;
        let format = (*buffer).format;
        let frame = c_uint::from(format.channels) * c_uint::from(format.width);
        if (len as c_uint).checked_rem(frame) != Some(0) {
            engine::Sys_Error(
                c"SDL sound: invalid buffer length passed to Buffer_Callback (%d bytes)\n".as_ptr(),
                len,
            );
        }
        let wanted = len as c_uint / frame;
        let silence = output::silence(format.width);
        let is_blocked = || AtomicBool::from_ptr(&raw mut snd_blocked).load(Relaxed);

        if AtomicBool::from_ptr(&raw mut snd_usethreadedmixing).load(Relaxed) {
            S_MixToBuffer(stream.cast(), wanted);
            if is_blocked() {
                stream.write_bytes(silence, len as usize);
            }
            return;
        }

        let start = AtomicU32::from_ptr(&raw mut (*buffer).startframe);
        let end = AtomicU32::from_ptr(&raw mut (*buffer).endframe);
        let pending = Pending {
            start: start.load(Relaxed),
            end: end.load(Relaxed),
        };
        let count = pending.available(wanted);
        {
            let out = raw::slice_mut(stream, len as usize);
            if is_blocked() {
                out.fill(silence);
            } else {
                let frame = frame as usize;
                let capacity = (*buffer).maxframes;
                let ring = raw::slice((*buffer).ring, capacity as usize * frame);
                pending.copy(count, ring, capacity, frame, silence, out);
            }
        }
        start.store(start.load(Relaxed).wrapping_add(count), Relaxed);

        if count < wanted
            && developer_insane.integer != 0
            && AtomicBool::from_ptr(&raw mut vid_activewindow).load(Relaxed)
        {
            engine::Con_DPrintf(
                c"SDL sound: %u sample frames missing\n".as_ptr(),
                wanted - count,
            );
        }
        PLAYED.store(PLAYED.load(Relaxed).wrapping_add(wanted), Relaxed);
    }
}

/// Opens an audio device and creates [`snd_renderbuffer`] for it. Changes the speed and
/// the number of channels in `fmt` to what the device has. Returns whether that worked.
///
/// # Safety
///
/// Only the main thread may call this, while no device is open. `fmt` must be readable and
/// writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SndSys_Init(fmt: *mut Format) -> bool {
    // SAFETY: the caller guarantees this. The callback can run from the moment in which the
    // device starts, when there is a buffer. The formats fit the arguments.
    unsafe {
        snd_threaded = false;
        engine::Con_DPrint(c"SndSys_Init: using the SDL module\n".as_ptr());
        if Bridge_InitAudio() != 0 {
            engine::Con_Print(c"Initializing the SDL Audio subsystem failed!\n".as_ptr());
            return false;
        }

        let format = *fmt;
        let wanted = Spec {
            speed: format.speed as c_int,
            format: Bridge_AudioFormat(format.width.into()),
            // This is only a byte for SDL.
            channels: (format.channels as u8).into(),
            block: output::block_size(format.speed, snd_bufferlength.value).into(),
        };
        print(c"Wanted audio Specification", &wanted);
        let mut obtained = Spec::default();
        let device = Bridge_OpenAudioDevice(&raw const wanted, play, &raw mut obtained);
        DEVICE.store(device, Relaxed);
        if device == 0 {
            engine::Con_Printf(
                c"^1Failed to open the audio device! (%s)\n".as_ptr(),
                SDL_GetError(),
            );
            return false;
        }
        print(c"Obtained audio specification", &obtained);
        (*fmt).speed = obtained.speed as c_uint;
        (*fmt).channels = obtained.channels as u16;

        snd_threaded = true;
        snd_renderbuffer = Snd_CreateRingBuffer(fmt, 0, ptr::null_mut());
        if snd_channellayout.integer == LAYOUT_AUTO {
            Cvar_SetValueQuick(&raw mut snd_channellayout, LAYOUT_STANDARD);
        }
        PLAYED.store(0, Relaxed);
        SDL_PauseAudioDevice(device as c_uint, 0);
    }
    true
}

/// Prints what a device plays.
fn print(title: &CStr, spec: &Spec) {
    let format =
        c"%s:\n    Channels  : %i\n    Format    : 0x%X\n    Frequency : %i\n    Samples   : %i\n";
    // SAFETY: the format fits the arguments.
    unsafe {
        engine::Con_Printf(
            format.as_ptr(),
            title.as_ptr(),
            spec.channels,
            spec.format,
            spec.speed,
            spec.block,
        );
    }
}

/// Closes the device and frees [`snd_renderbuffer`].
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SndSys_Shutdown() {
    // SAFETY: the caller guarantees this. The callback doesn't run anymore when the buffer
    // is freed.
    unsafe {
        if DEVICE.load(Relaxed) > 0 {
            SDL_CloseAudioDevice(device());
            DEVICE.store(0, Relaxed);
        }
        if !snd_renderbuffer.is_null() {
            engine::free((*snd_renderbuffer).ring.cast(), c"snd_sdl.rs", line!());
            engine::free(snd_renderbuffer.cast(), c"snd_sdl.rs", line!());
            snd_renderbuffer = ptr::null_mut();
        }
    }
}

/// Does nothing, because the device asks for sound.
#[unsafe(no_mangle)]
pub extern "C" fn SndSys_Submit() {}

/// How many frames were played since the start.
#[unsafe(no_mangle)]
pub extern "C" fn SndSys_GetSoundTime() -> c_uint {
    PLAYED.load(Relaxed)
}

/// Makes the thread of the device wait. Returns whether that worked, which is always.
#[unsafe(no_mangle)]
pub extern "C" fn SndSys_LockRenderBuffer() -> bool {
    // SAFETY: this can be called at any time, also without a device.
    unsafe { SDL_LockAudioDevice(device()) };
    true
}

/// Lets the thread of the device go on.
#[unsafe(no_mangle)]
pub extern "C" fn SndSys_UnlockRenderBuffer() {
    // SAFETY: as above.
    unsafe { SDL_UnlockAudioDevice(device()) };
}

/// Does nothing. Some sound systems have keys.
#[unsafe(no_mangle)]
pub extern "C" fn SndSys_SendKeyEvents() {}
