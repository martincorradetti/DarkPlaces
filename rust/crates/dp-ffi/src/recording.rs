//! The video that `cl_capturevideo` records, for both kinds of files.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};

use crate::engine::{self, Setting};

/// `portable_sampleframe_t`: a sample for each speaker.
pub type SoundFrame = [f32; 8];

/// `recording_t` in `rust/bridge.c`: the video that is recorded.
#[repr(C)]
#[derive(Debug)]
pub struct Recording {
    /// Of the pictures in the video.
    pub width: c_int,
    /// Of the pictures in the video.
    pub height: c_int,
    /// Frames of the game per second.
    pub frame_rate: f64,
    /// How many of them there are for each frame of the video.
    pub frame_step: c_int,
    /// Samples per second, or 0 if there is no sound.
    pub sound_rate: c_int,
    /// For how many speakers.
    pub channels: c_int,
    /// How many frames of the game there were.
    pub frame: c_int,
    /// How many samples there were.
    pub samples: c_int,
    /// Of the screen.
    pub screen_width: c_int,
    /// Of the screen.
    pub screen_height: c_int,
    /// The name of the file without its extension.
    pub name: *const c_char,
    /// Space for a picture of the video, at least 4 bytes for each pixel.
    pub picture: *mut u8,
    /// How to convert colors, see [`Conversion`](dp_image::avi::Conversion).
    pub scale: *const [[[i16; 256]; 3]; 3],
    /// See `scale`.
    pub range: *const [[u8; 256]; 3],
    /// Set if something couldn't be written.
    pub error: *mut bool,
    /// What kind of file it is.
    pub format: *mut c_uint,
    /// The extension of its name.
    pub extension: *mut *const c_char,
    /// The file. Null if it isn't open.
    pub file: *mut *mut c_void,
    /// Completes and closes the file.
    pub end: *mut Option<unsafe extern "C" fn()>,
    /// Adds a picture several times.
    pub add_picture: *mut Option<unsafe extern "C" fn(count: c_int, picture: *mut u8)>,
    /// Adds sound.
    pub add_sound: *mut Option<unsafe extern "C" fn(frames: *const SoundFrame, count: usize)>,
    /// For this file: what it remembers.
    pub state: *mut *mut c_void,
}

unsafe extern "C" {
    pub(crate) static mut tempmempool: *mut c_void;
    /// The height of a pixel on the screen, divided by its width.
    pub(crate) static mut vid_pixelheight: Setting;

    /// Creates a file in the directory of the player. Returns null if that doesn't work.
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;
    /// Returns how much was written.
    pub(crate) fn FS_Write(file: *mut c_void, data: *const c_void, size: usize) -> i64;
    pub(crate) fn FS_Close(file: *mut c_void) -> c_int;
    /// Finds a fraction for a number.
    fn FindFraction(value: f64, over: *mut c_int, under: *mut c_int, most: c_int);

    /// This is in `rust/bridge.c`.
    pub fn Bridge_Recording() -> Recording;
}

/// Creates the file, and stores what kind it is. If that doesn't work, it tells the user, and
/// returns `None`.
///
/// # Safety
///
/// `recording` must be from [`Bridge_Recording`], and only the main thread may call this.
pub(crate) unsafe fn start(
    recording: &Recording,
    format: c_uint,
    extension: &'static CStr,
) -> Option<*mut c_void> {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        *recording.format = format;
        *recording.extension = extension.as_ptr();
        let mut name: [c_char; 1024] = [0; 1024];
        let (path, size) = (name.as_mut_ptr(), name.len());
        let pattern = c"%s.%s".as_ptr();
        engine::dpsnprintf(path, size, pattern, recording.name, extension.as_ptr());
        let file = FS_OpenRealFile(path, c"wb".as_ptr(), false);
        *recording.file = file;
        if file.is_null() {
            let message =
                c"^1Failed to open video file \"%s\", cancelling video capture.\n".as_ptr();
            engine::Con_Printf(message, path);
            *recording.error = true;
            return None;
        }
        Some(file)
    }
}

/// A fraction for a number, whose denominator is at most `most`.
pub(crate) fn fraction(value: f64, most: c_int) -> [c_int; 2] {
    let mut parts = [0; 2];
    let [over, under] = &mut parts;
    // SAFETY: two places for the result.
    unsafe { FindFraction(value, over, under, most) };
    parts
}
