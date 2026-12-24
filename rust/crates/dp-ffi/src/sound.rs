//! The structures of `snd_main.h`, and what the sound code of the engine offers.
//!
//! Sounds are mixed by the main thread or by a thread of the audio library. Channels
//! are written by both, without a lock in some cases, as in C.

use core::ffi::{c_char, c_int, c_uint, c_void};

use crate::engine::Setting;

/// `snd_format_t`: how samples are stored.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    /// Samples per second, for each channel.
    pub speed: c_uint,
    /// Bytes per sample.
    pub width: u16,
    /// How many samples there are at the same time.
    pub channels: u16,
}

/// `sfx_t`: a sound.
#[repr(C)]
#[derive(Debug)]
pub struct Sfx {
    /// The name, as programs use it.
    pub name: [c_char; 128],
    /// The next known sound.
    pub next: *mut Sfx,
    /// How much memory it takes.
    pub memsize: usize,
    /// How its samples are stored.
    pub format: Format,
    /// See [`Sfx::STREAMED`].
    pub flags: c_uint,
    /// Where to go on after the end. The same as `total_length` if it isn't repeated.
    pub loopstart: c_uint,
    /// The length, in samples per channel.
    pub total_length: c_uint,
    /// What reads the samples. Null if the sound isn't loaded.
    pub fetcher: *const Fetcher,
    /// What the fetcher needs.
    pub fetcher_data: *mut c_void,
    /// A factor for the volume.
    pub volume_mult: f32,
    /// The highest sample, or 0 if that isn't known.
    pub volume_peak: f32,
}

impl Sfx {
    /// In `flags`: there was no file for it.
    pub const FILEMISSING: c_uint = 1 << 0;
    /// In `flags`: decompressed while it is played.
    pub const STREAMED: c_uint = 1 << 2;
}

/// `channel_t`: a sound that is being played.
#[repr(C)]
#[derive(Debug)]
pub struct Channel {
    /// The sound, or null.
    pub sfx: *mut Sfx,
    /// The volume before anything else is considered.
    pub basevolume: f32,
    /// See [`Channel::FORCELOOP`] and [`Channel::PAUSED`].
    pub flags: c_uint,
    /// The entity that makes the sound.
    pub entnum: c_int,
    /// Which of the entity's sounds this is.
    pub entchannel: c_int,
    /// Where it is.
    pub origin: [f32; 3],
    /// How quickly it gets quieter with the distance.
    pub distfade: f32,
    /// What the fetcher needs for this channel.
    pub fetcher_data: *mut c_void,
    /// -1 if the right side is turned upside down.
    pub prologic_invert: c_int,
    /// The speed before anything else is considered.
    pub basespeed: f32,
    /// The speed.
    pub mixspeed: f32,
    /// The volume for each speaker.
    pub volume: [f32; 8],
    /// Where it is in the sound, in samples per channel. Negative before it starts.
    pub position: f64,
}

impl Channel {
    /// In `flags`: repeat the sound, also if it isn't made for that.
    pub const FORCELOOP: c_uint = 1 << 1;
    /// In `flags`: don't play it now.
    pub const PAUSED: c_uint = 1 << 3;
}

/// `snd_fetcher_t`: the functions for a kind of sound.
#[repr(C)]
#[derive(Debug)]
pub struct Fetcher {
    /// Writes some samples as numbers from -1 to 1.
    pub getsamplesfloat: Option<GetSamples>,
    /// Called when a channel stops playing the sound.
    pub stopchannel: Option<unsafe extern "C" fn(ch: *mut Channel)>,
    /// Frees the samples.
    pub freesfx: Option<unsafe extern "C" fn(sfx: *mut Sfx)>,
}

/// Reads samples of a sound for a channel: the first one, how many, and where to.
pub type GetSamples = unsafe extern "C" fn(
    ch: *mut Channel,
    sfx: *mut Sfx,
    firstsampleframe: c_int,
    numsampleframes: c_int,
    outsamplesfloat: *mut f32,
);

/// `snd_ringbuffer_t`: what has been mixed and not played yet. It goes on at the start
/// after the end.
#[repr(C)]
#[derive(Debug)]
pub struct RenderBuffer {
    /// What the sound card wants.
    pub format: Format,
    /// The samples.
    pub ring: *mut u8,
    /// How many frames fit into it, which are samples for all channels.
    pub maxframes: c_uint,
    /// The first frame that hasn't been played.
    pub startframe: c_uint,
    /// Where the next frame goes.
    pub endframe: c_uint,
}

/// `listener_t`: a speaker.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Speaker {
    /// Which one it is if none are swapped.
    pub channel_unswapped: c_int,
    /// Where it is.
    pub yawangle: f32,
    /// How much the direction of a sound matters.
    pub dotscale: f32,
    /// How much of each sound it gets.
    pub dotbias: f32,
    /// The volume of sounds without a place.
    pub ambientvolume: f32,
}

/// `speakerlayout_t`: the speakers.
#[repr(C)]
#[derive(Debug)]
pub struct SpeakerLayout {
    /// A name for this layout.
    pub name: *const c_char,
    /// How many speakers there are.
    pub channels: c_uint,
    /// The speakers.
    pub listeners: [Speaker; 8],
}

#[allow(dead_code, reason = "which ones are used depends on the features")]
unsafe extern "C" {
    /// The sounds that are being played, [`total_channels`] of them.
    pub(crate) static mut channels: [Channel; 0];
    /// How many channels are in use. Some of them may have no sound.
    pub(crate) static mut total_channels: c_uint;
    /// What is given to the sound card.
    pub(crate) static mut snd_renderbuffer: *mut RenderBuffer;
    /// Where the speakers are.
    pub(crate) static mut snd_speakerlayout: SpeakerLayout;
    /// Whether the audio library's thread mixes.
    pub(crate) static mut snd_usethreadedmixing: bool;
    /// Whether to make sounds quieter that are too loud.
    pub(crate) static snd_softclip: Setting;
    /// How much sounds are muffled under water.
    pub(crate) static snd_waterfx: Setting;
    /// Loads a sound if that hasn't been tried yet. Returns whether it is loaded.
    pub(crate) fn S_LoadSound(sfx: *mut Sfx, complain: bool) -> bool;
    /// Stops a channel. Without `lockmutex`, the caller must have the lock.
    pub(crate) fn S_StopChannel(channel_ind: c_uint, lockmutex: bool, freesfx: bool);
    /// Loads an Ogg file, unless the sound is already loaded. Returns whether it is.
    pub(crate) fn OGG_LoadVorbisFile(filename: *const c_char, sfx: *mut Sfx) -> bool;
    /// Starts showing what is being loaded, and how much of the whole that is.
    pub(crate) fn SCR_PushLoadingScreen(msg: *const c_char, len_in_parent: f32);
    /// Ends the last one that was started.
    pub(crate) fn SCR_PopLoadingScreen(redraw: bool);
    // These five are in `rust/bridge.c`.
    /// Loads a music module, if the engine was built with support for them.
    pub(crate) fn Bridge_LoadModule(filename: *const c_char, sfx: *mut Sfx) -> bool;
    pub(crate) fn Bridge_ViewUnderwater() -> bool;
    pub(crate) fn Bridge_FrameTime() -> f64;
    pub(crate) fn Bridge_CapturingVideo() -> bool;
    pub(crate) fn Bridge_CaptureSound(frames: *const [f32; 8], length: usize);
    /// The memory pool for sounds.
    pub(crate) static snd_mempool: *mut c_void;
    /// How much to print about files that are loaded.
    pub(crate) static developer_loading: Setting;
    /// Reads a whole file into memory that the caller frees, or returns null.
    pub(crate) fn FS_LoadFile(
        path: *const c_char,
        pool: *mut c_void,
        quiet: bool,
        filesizepointer: *mut i64,
    ) -> *mut u8;
}
