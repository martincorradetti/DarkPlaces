//! Replaces `snd_mix.c`; declared in `snd_main.h`. Only the client has it.
//!
//! Either the main thread mixes, or a thread of the audio library, but never both at
//! once: whoever does it has the lock of the audio device.

use core::cell::UnsafeCell;
use core::ffi::{c_int, c_uint, c_void};
use core::sync::atomic::{AtomicU32, Ordering};

use dp_audio::mix::{self, BLOCK, Fetched, Frame, Limiter, Muffler, Output, Voice, Water};

use crate::raw;
use crate::sound::{
    Bridge_CaptureSound, Bridge_CapturingVideo, Bridge_FrameTime, Bridge_ViewUnderwater, Channel,
    S_LoadSound, S_StopChannel, channels, snd_renderbuffer, snd_softclip, snd_speakerlayout,
    snd_usethreadedmixing, snd_waterfx, total_channels,
};

/// What is needed for mixing.
struct Mixer {
    /// What is being mixed.
    frames: [Frame; BLOCK],
    /// The same, with the speakers in their usual order.
    captured: [Frame; BLOCK],
    fetched: Fetched,
    limiter: Limiter,
    muffler: Muffler,
}

struct Shared(UnsafeCell<Mixer>);

// SAFETY: only `S_MixToBuffer` uses it, and its callers have the audio device's lock.
unsafe impl Sync for Shared {}

static MIXER: Shared = Shared(UnsafeCell::new(Mixer {
    frames: [[0.0; 8]; BLOCK],
    captured: [[0.0; 8]; BLOCK],
    fetched: [0.0; size_of::<Fetched>() / size_of::<f32>()],
    limiter: Limiter::new(),
    muffler: Muffler::new(),
}));

/// How much sounds are muffled now. The main thread changes this without a lock, so
/// the mixer can see a new intensity with the old factor for a moment, as in C.
static INTENSITY: AtomicU32 = AtomicU32::new(Water::NONE.intensity.to_bits());
static ALPHA: AtomicU32 = AtomicU32::new(Water::NONE.alpha.to_bits());

fn water() -> Water {
    Water {
        intensity: f32::from_bits(INTENSITY.load(Ordering::Relaxed)),
        alpha: f32::from_bits(ALPHA.load(Ordering::Relaxed)),
    }
}

/// Muffles sounds a bit more or less, depending on whether the player is under water.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn S_SetUnderwaterIntensity() {
    // SAFETY: the caller guarantees this.
    let (target, seconds) = unsafe {
        let target = if Bridge_ViewUnderwater() {
            match snd_waterfx.value {
                value if value >= 0.0 => value.min(2.0),
                _ => 0.0,
            }
        } else {
            0.0
        };
        (target, Bridge_FrameTime())
    };
    let Water { intensity, alpha } = water().approach(target, seconds);
    INTENSITY.store(intensity.to_bits(), Ordering::Relaxed);
    ALPHA.store(alpha.to_bits(), Ordering::Relaxed);
}

/// Mixes the next part of all sounds that are being played.
///
/// # Safety
///
/// The caller must have the audio device's lock, unless there is none. The render buffer
/// must exist, and `stream` must have space for `bufferframes` frames in its format.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn S_MixToBuffer(stream: *mut c_void, bufferframes: c_uint) {
    let mut out = stream.cast::<u8>();
    let mut remaining = bufferframes as usize;
    // SAFETY: the caller guarantees this. No reference to the mixer is alive while a
    // sound is loaded or a video is written.
    unsafe {
        let mixer = MIXER.0.get();
        while remaining > 0 {
            let count = remaining.min(BLOCK);
            (&mut (*mixer).frames)[..count].as_flattened_mut().fill(0.0);
            let mut index = 0;
            // Loading a sound can take so long that there are more channels afterwards.
            while index < total_channels {
                play_channel(mixer, index, count);
                index += 1;
            }

            let format = (*snd_renderbuffer).format;
            {
                let Mixer {
                    frames,
                    limiter,
                    muffler,
                    ..
                } = &mut *mixer;
                let frames = &mut frames[..count];
                let softclip = snd_softclip.integer;
                if (softclip == 1 && format.width <= 2) || softclip > 1 {
                    limiter.apply(frames, format.speed, format.channels);
                }
                muffler.apply(frames, water());
            }
            if !snd_usethreadedmixing && Bridge_CapturingVideo() {
                capture(mixer, count);
            }

            // The buffers of the engine and the audio library are aligned for all formats.
            let samples = count * usize::from(format.channels);
            let output = match format.width {
                4 => Output::Float(raw::slice_mut(out.cast(), samples)),
                2 => Output::Short(raw::slice_mut(out.cast(), samples)),
                _ => Output::Byte(raw::slice_mut(out, samples)),
            };
            mix::convert(&(&(*mixer).frames)[..count], format.channels, output);
            out = out.wrapping_add(samples * usize::from(format.width));
            remaining -= count;
        }
    }
}

/// Adds the next part of a channel's sound to the first `count` frames.
///
/// # Safety
///
/// As for [`S_MixToBuffer`]. `index` must be less than `total_channels`, and `count` at
/// most [`BLOCK`].
unsafe fn play_channel(mixer: *mut Mixer, index: c_uint, count: usize) {
    // SAFETY: the caller guarantees this. A loaded sound has a fetcher, and `play` only
    // asks for samples that are in the sound.
    unsafe {
        let channel = (&raw mut channels).cast::<Channel>().add(index as usize);
        // Another thread sets this when the rest is ready.
        let sfx = (&raw const (*channel).sfx).read_volatile();
        if sfx.is_null()
            || !S_LoadSound(sfx, true)
            || (*channel).flags & Channel::PAUSED != 0
            || (*sfx).total_length == 0
        {
            return;
        }

        // The other thread can change these, so take them once.
        let position = (*channel).position;
        let mut volume = (*channel).volume;
        let format = (*sfx).format;
        let output = (*snd_renderbuffer).format;
        let audible = mix::audible(&volume, output.width);
        if (*channel).prologic_invert == -1 {
            volume[1] *= -1.0;
        }
        let length = (*sfx).total_length as c_int;
        let loop_start = (*sfx).loopstart as c_int;
        let voice = Voice {
            speed: f64::from((*channel).mixspeed * format.speed as f32 / output.speed as f32),
            volume,
            audible,
            channels: format.channels,
            length,
            loop_start: if (0..length).contains(&loop_start) {
                Some(loop_start)
            } else if (*channel).flags & Channel::FORCELOOP != 0 && length > 0 {
                Some(0)
            } else {
                None
            },
        };

        let get_samples = (*(*sfx).fetcher).getsamplesfloat;
        let Mixer {
            frames, fetched, ..
        } = &mut *mixer;
        let (position, over) = voice.play(
            &mut frames[..count],
            snd_speakerlayout.channels,
            position,
            fetched,
            |first, out| {
                if let Some(get_samples) = get_samples {
                    let count = out.len() / usize::from(format.channels);
                    get_samples(channel, sfx, first, count as c_int, out.as_mut_ptr());
                }
            },
        );
        (*channel).position = position;
        if over {
            S_StopChannel(index, false, false);
        }
    }
}

/// Adds the first `count` frames to the video that is being recorded.
///
/// # Safety
///
/// As for [`S_MixToBuffer`], and there must be a video.
unsafe fn capture(mixer: *mut Mixer, count: usize) {
    // SAFETY: the caller guarantees this.
    unsafe {
        {
            let Mixer {
                frames, captured, ..
            } = &mut *mixer;
            let layout = &raw const snd_speakerlayout;
            let speakers = (*layout).listeners;
            let speakers = speakers.iter().take((*layout).channels as usize);
            for (from, speaker) in speakers.enumerate() {
                let to = speaker.channel_unswapped as usize;
                for (captured, frame) in captured[..count].iter_mut().zip(&*frames) {
                    if let Some(captured) = captured.get_mut(to) {
                        *captured = frame[from];
                    }
                }
            }
        }
        Bridge_CaptureSound((&raw const (*mixer).captured).cast(), count);
    }
}
