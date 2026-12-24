//! Replaces `cap_avi.c`; declared in `cap_avi.h`. Only the client has it.
//!
//! Writes the video that `cl_capturevideo` records to an AVI file. `cl_screen.c` starts this,
//! and then calls it through function pointers for each picture and each part of the sound.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;
use std::io::SeekFrom;

use dp_image::avi::{
    self, Conversion, Entry, Header, Index, Output, Recorder, Report, Stream, convert_picture,
    convert_sound, picture_size,
};

use crate::engine::{self, Setting};
use crate::raw;

const FILE: &CStr = c"cap_avi.rs";

/// `PAINTBUFFER_SIZE`: how much sound there is at most in one call.
pub const SOUND_BLOCK: usize = 2048;
/// `CAPTUREVIDEOFORMAT_AVI_I420`
pub const FORMAT: c_uint = 0;
/// The largest denominator for the speed of the video and the shape of the picture.
const DENOMINATOR: c_int = 1000;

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
    /// How to convert colors, see [`Conversion`].
    pub scale: *const [[[i16; 256]; 3]; 3],
    /// See [`Conversion`].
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
    /// For this file: the [`Video`].
    pub state: *mut *mut c_void,
}

unsafe extern "C" {
    static mut tempmempool: *mut c_void;
    /// The height of a pixel on the screen, divided by its width.
    static mut vid_pixelheight: Setting;
    /// The name and version of this program.
    static engineversion: [c_char; 128];

    /// Creates a file in the directory of the player. Returns null if that doesn't work.
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;
    /// Returns how much was written.
    fn FS_Write(file: *mut c_void, data: *const c_void, size: usize) -> i64;
    /// Goes to a position, as `fseek` does. Returns -1 if it is not in the file.
    fn FS_Seek(file: *mut c_void, offset: i64, whence: c_int) -> c_int;
    fn FS_Tell(file: *mut c_void) -> i64;
    fn FS_Close(file: *mut c_void) -> c_int;
    /// Finds a fraction for a number.
    fn FindFraction(value: f64, over: *mut c_int, under: *mut c_int, most: c_int);

    /// This is in `rust/bridge.c`.
    pub fn Bridge_Recording() -> Recording;
}

/// The file, which stays open until the end of the video.
struct File(*mut c_void);

impl Output for File {
    fn write(&mut self, data: &[u8]) -> bool {
        // SAFETY: the file is open.
        unsafe { FS_Write(self.0, data.as_ptr().cast(), data.len()) != 0 }
    }

    fn seek(&mut self, place: SeekFrom) -> bool {
        // As in `stdio.h`.
        let (offset, whence) = match place {
            SeekFrom::Start(offset) => (offset as i64, 0),
            SeekFrom::Current(offset) => (offset, 1),
            SeekFrom::End(offset) => (offset, 2),
        };
        // SAFETY: the file is open.
        unsafe { FS_Seek(self.0, offset, whence) >= 0 }
    }

    fn place(&mut self) -> i64 {
        // SAFETY: the file is open.
        unsafe { FS_Tell(self.0) }
    }

    fn report(&mut self, report: Report<'_>) {
        // SAFETY: the formats fit the arguments.
        unsafe {
            match report {
                Report::WrongSize {
                    written,
                    actual,
                    chunks,
                } => {
                    engine::Con_Printf(c"^3WARNING: invalid size hint %d when writing video data (actual size: %d)\n".as_ptr(), written, actual);
                    for (level, name) in chunks.iter().enumerate() {
                        let format = c"  RIFF level %d = %.4s\n".as_ptr();
                        engine::Con_Printf(format, level as c_int, name.as_ptr());
                    }
                }
                Report::Part { first, frames } => {
                    let format = if first {
                        c"Finishing first chunk (%d frames)\n"
                    } else {
                        c"Finishing another chunk (%d frames)\n"
                    };
                    engine::Con_DPrintf(format.as_ptr(), frames);
                }
            }
        }
    }
}

/// Memory from the engine for the index. Someone has to call [`free`](Self::free).
struct Memory {
    entries: *mut Entry,
    count: usize,
    space: usize,
}

impl Memory {
    fn free(&mut self) {
        if !self.entries.is_null() {
            // SAFETY: from the engine, and not used again.
            unsafe { engine::free(self.entries.cast(), FILE, line!()) };
            self.entries = ptr::null_mut();
        }
    }
}

impl Index for Memory {
    fn push(&mut self, entry: Entry) {
        if self.count == self.space {
            let space = (self.space * 2).max(256);
            // SAFETY: the new memory is large enough for the old entries.
            let entries = unsafe {
                let size = space * size_of::<Entry>();
                let entries = engine::allocate(tempmempool, size, FILE, line!()).cast::<Entry>();
                if !self.entries.is_null() {
                    self.entries.copy_to_nonoverlapping(entries, self.count);
                }
                entries
            };
            self.free();
            (self.entries, self.space) = (entries, space);
        }
        // SAFETY: there is space for it.
        unsafe { self.entries.add(self.count).write(entry) };
        self.count += 1;
    }

    fn entries(&self) -> &[Entry] {
        // SAFETY: so many were written.
        unsafe { raw::slice(self.entries, self.count) }
    }

    fn clear(&mut self) {
        self.count = 0;
    }
}

/// What this file remembers of a video, in memory of the engine.
type Video = Recorder<File, Memory>;

/// Adds something to the video. `frames` is how many frames there are so far.
///
/// # Safety
///
/// A video must be recorded, and only the main thread may call this.
unsafe fn add(recording: &Recording, stream: Stream, data: &[u8]) {
    // SAFETY: the caller guarantees this. The engine doesn't look at the video.
    unsafe {
        let video = &mut *(*recording.state).cast::<Video>();
        video.add(stream, data, recording.frame);
        *recording.error |= video.failed();
    }
}

/// Adds a picture `count` times.
///
/// # Safety
///
/// As for [`add`]. The picture must have the size of the video, with 4 bytes for each pixel.
unsafe extern "C" fn add_picture(count: c_int, picture: *mut u8) {
    // SAFETY: the caller guarantees this, and there is enough space for the converted one.
    unsafe {
        let recording = Bridge_Recording();
        let (width, height) = (raw::length(recording.width), raw::length(recording.height));
        let conversion = Conversion {
            scale: &*recording.scale,
            range: &*recording.range,
        };
        let picture = raw::slice(picture, width * height * 4);
        let size = picture_size(recording.width, recording.height);
        let out = raw::slice_mut(recording.picture, size);
        convert_picture(conversion, width, picture, out);
        for _ in 0..count {
            add(&recording, Stream::Pictures, out);
        }
    }
}

/// Adds sound.
///
/// # Safety
///
/// As for [`add`]. There must be so many frames, at most [`SOUND_BLOCK`].
unsafe extern "C" fn add_sound(frames: *const SoundFrame, count: usize) {
    let mut out = [[[0; 2]; 2]; SOUND_BLOCK];
    // SAFETY: the caller guarantees this.
    unsafe {
        let data = convert_sound(raw::slice(frames, count), &mut out);
        add(&Bridge_Recording(), Stream::Sound, data);
    }
}

/// Completes and closes the file.
///
/// # Safety
///
/// As for [`add`]. The video can't be used afterwards.
unsafe extern "C" fn end() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let recording = Bridge_Recording();
        let state = *recording.state;
        let video = state.cast::<Video>().read();
        let (file, mut index, failed) = video.finish(recording.frame, recording.samples);
        *recording.error |= failed;
        index.free();
        FS_Close(file.0);
        *recording.file = ptr::null_mut();
        engine::free(state, FILE, line!());
    }
}

/// Starts to write the video that `cls.capturevideo` describes.
///
/// # Safety
///
/// Only the main thread may call this, while no video is written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SCR_CaptureVideo_Avi_BeginVideo() {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let recording = Bridge_Recording();
        let extension = c"avi".as_ptr();
        *recording.format = FORMAT;
        *recording.extension = extension;
        let mut name: [c_char; 1024] = [0; 1024];
        let (path, size) = (name.as_mut_ptr(), name.len());
        engine::dpsnprintf(path, size, c"%s.%s".as_ptr(), recording.name, extension);
        let file = FS_OpenRealFile(path, c"wb".as_ptr(), false);
        *recording.file = file;
        if file.is_null() {
            let format =
                c"^1Failed to open video file \"%s\", cancelling video capture.\n".as_ptr();
            engine::Con_Printf(format, path);
            *recording.error = true;
            return;
        }
        *recording.end = Some(end);
        *recording.add_picture = Some(add_picture);
        *recording.add_sound = Some(add_sound);
        let state = engine::allocate(tempmempool, size_of::<Video>(), FILE, line!());
        *recording.state = state;

        let fraction = |value| {
            let mut parts = [0; 2];
            let [over, under] = &mut parts;
            FindFraction(value, over, under, DENOMINATOR);
            parts
        };
        let screen_height = recording.screen_height as f32 * vid_pixelheight.value;
        let rate = recording.frame_rate / f64::from(recording.frame_step);
        let header = Header {
            width: recording.width,
            height: recording.height,
            rate,
            rate_fraction: fraction(rate),
            aspect: fraction((recording.screen_width as f32 / screen_height).into()),
            sound_rate: recording.sound_rate,
            software: raw::text((&raw const engineversion).cast()),
        };
        let index = Memory {
            entries: ptr::null_mut(),
            count: 0,
            space: 0,
        };
        let video = avi::Recorder::start(File(file), index, &header);
        *recording.error |= video.failed();
        state.cast::<Video>().write(video);
    }
}
