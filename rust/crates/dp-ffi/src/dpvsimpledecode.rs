//! Replaces `dpvsimpledecode.c`; declared in `dpvsimpledecode.h`.
//!
//! Opens DPV files, the videos that the engine itself can play. Everything else is done
//! through the functions that this puts into `clvideo_t`. The sound of a video is a WAV file
//! with the same name.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_image::video::{self, End, FormatProblem, Info, PixelFormat, Refusal};

use crate::engine::{self, zonemempool};
use crate::file::OpenFile;
use crate::raw;

const FILE: &CStr = c"dpvsimpledecode.rs";

/// `MAX_QPATH`: the longest name of a file, with its terminator.
pub const MAX_NAME: usize = 128;

/// `CLVIDEO_MAX_SUBTITLES`
pub const MAX_SUBTITLES: usize = 512;

/// `clvideo_t`
#[repr(C)]
#[derive(Debug)]
pub struct Video {
    /// The program that opened it.
    pub owner: c_int,
    /// `clvideostate_t`
    pub state: c_int,
    /// What [`dpvsimpledecode_open`] returned.
    pub stream: *mut c_void,
    /// When it started.
    pub start_time: f64,
    /// The number of the last frame.
    pub frame_number: c_int,
    /// How many frames there are in a second.
    pub frame_rate: f64,
    /// The pixels, or null.
    pub image: *mut c_void,
    /// `cachepic_t`
    pub picture: *const c_void,
    /// The name of the picture.
    pub name: [c_char; MAX_NAME],
    /// How many pixels the image is wide.
    pub width: c_int,
    /// How many pixels it is high.
    pub height: c_int,
    subtitle_count: c_int,
    subtitles: [*mut c_char; MAX_SUBTITLES],
    subtitle_times: [[f32; MAX_SUBTITLES]; 2],
    /// Closes the stream. All functions here belong to the kind of video, and get the stream.
    pub close: Option<unsafe extern "C" fn(*mut c_void)>,
    /// Returns the width of the video.
    pub get_width: Option<unsafe extern "C" fn(*mut c_void) -> c_uint>,
    /// Returns its height.
    pub get_height: Option<unsafe extern "C" fn(*mut c_void) -> c_uint>,
    /// Returns how many frames there are in a second.
    pub get_frame_rate: Option<unsafe extern "C" fn(*mut c_void) -> f64>,
    /// Returns the width divided by the height.
    pub get_aspect_ratio: Option<unsafe extern "C" fn(*mut c_void) -> f64>,
    /// Goes to the next frame.
    pub decode_frame: Option<DecodeFrame>,
    /// When it was last used.
    pub last_time: f64,
    /// Whether that is so long ago that the image was freed.
    pub is_suspended: bool,
    /// The name of the file.
    pub file_name: [c_char; MAX_NAME],
}

/// Writes the next frame into an image. Gets the stream, the image, the bits of red, green
/// and blue in a pixel, and the number of bytes for a pixel and for a row. Returns 0 or a
/// number of [`problem`].
pub type DecodeFrame =
    unsafe extern "C" fn(*mut c_void, *mut c_void, c_uint, c_uint, c_uint, c_uint, c_int) -> c_int;

/// `DPVSIMPLEDECODEERROR_`: why there is no frame.
mod problem {
    use core::ffi::c_int;

    pub const EOF: c_int = 1;
    pub const READERROR: c_int = 2;
    pub const INVALIDRMASK: c_int = 4;
    pub const INVALIDGMASK: c_int = 5;
    pub const INVALIDBMASK: c_int = 6;
    pub const COLORMASKSOVERLAP: c_int = 7;
    pub const COLORMASKSEXCEEDBPP: c_int = 8;
    pub const UNSUPPORTEDBPP: c_int = 9;
}

unsafe extern "C" {
    /// Copies a name without what comes after the last dot, and cuts it off if it is too long.
    fn FS_StripExtension(name: *const c_char, out: *mut c_char, size: usize);
    /// Loads a sound (`sfx_t`), or returns null.
    fn S_PrecacheSound(name: *const c_char, complain: bool, levelsound: bool) -> *mut c_void;
    /// Plays a sound. Returns the number of its channel, or -1.
    fn S_StartSound(
        entnum: c_int,
        entchannel: c_int,
        sfx: *mut c_void,
        origin: *mut f32,
        fvol: f32,
        attenuation: f32,
    ) -> c_int;
    fn S_StopChannel(channel_ind: c_uint, lockmutex: bool, freesfx: bool);
}

/// How much is read from a file at once.
const PART: usize = 1 << 20;

/// An open video. It is in the engine's memory.
struct Stream {
    file: OpenFile,
    info: Info,
    /// The last frame. The next one only tells what changes.
    pixels: *mut u32,
    /// Memory for a frame as it is in the file, or null.
    data: *mut u8,
    /// The size of that memory.
    capacity: usize,
    /// The channel that plays the sound, or -1.
    channel: c_int,
    /// What the engine knows about the video.
    video: *const Video,
}

impl Stream {
    /// Reads a frame. If the file ends too early, this only returns whole parts of it.
    fn read(&mut self, size: usize) -> &[u8] {
        let mut done = 0;
        while done < size {
            let part = PART.min(size - done);
            if self.capacity < done + part {
                self.grow(done);
            }
            // SAFETY: the memory belongs to the stream, and is large enough now.
            let part = unsafe { raw::slice_mut(self.data.wrapping_add(done), part) };
            if !self.file.read_exact(part) {
                break;
            }
            done += part.len();
        }
        // SAFETY: as above.
        unsafe { raw::slice(self.data, done) }
    }

    /// Makes room for at least one more part after the first bytes, which stay as they are.
    fn grow(&mut self, used: usize) {
        let capacity = (used + PART).max(self.capacity * 2);
        // SAFETY: the memory belongs to the stream, with at least that many bytes unless it
        // is null. Nothing borrows it.
        unsafe {
            let data = engine::allocate(zonemempool, capacity, FILE, line!()).cast::<u8>();
            if !self.data.is_null() {
                data.copy_from_nonoverlapping(self.data, used);
                engine::free(self.data.cast(), FILE, line!());
            }
            self.data = data;
        }
        self.capacity = capacity;
    }
}

/// Opens a video, plays its sound, and sets the functions of `video`. Returns the stream for
/// them, or null.
///
/// # Safety
///
/// `video` has to stay where it is until the stream is closed. `filename` must be a C string.
/// `errorstring` may be null, otherwise it gets a text that says what is wrong, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn dpvsimpledecode_open(
    video: *mut Video,
    filename: *mut c_char,
    errorstring: *mut *const c_char,
) -> *mut c_void {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (stream, problem) = match open(video, filename) {
            Ok(stream) => (stream.cast(), ptr::null()),
            Err(problem) => (ptr::null_mut(), problem.as_ptr()),
        };
        if !errorstring.is_null() {
            *errorstring = problem;
        }
        stream
    }
}

/// # Safety
///
/// As for [`dpvsimpledecode_open`].
unsafe fn open(video: *mut Video, name: *const c_char) -> Result<*mut Stream, &'static CStr> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut file = OpenFile::open(name).ok_or(c"unable to open file")?;
        let mut start = [0; Info::SIZE];
        let size = file.read(&mut start);
        let info = Info::read(&start[..size]).map_err(|refusal| match refusal {
            Refusal::Unknown => c"not a dpvideo file",
            Refusal::Version => c"read error",
            Refusal::Info => c"error in video info chunk",
            Refusal::Size => c"unable to allocate video image buffer",
        })?;
        let size = info.pixels() * size_of::<u32>();
        let pixels = engine::allocate(zonemempool, size, FILE, line!()).cast();
        let stream = engine::allocate(zonemempool, size_of::<Stream>(), FILE, line!());
        let stream = stream.cast::<Stream>();
        // From here on, nothing has a destructor.
        stream.write(Stream {
            file,
            info,
            pixels,
            data: ptr::null_mut(),
            capacity: 0,
            channel: -1,
            video,
        });
        (*stream).channel = play_sound(name);

        (*video).close = Some(close);
        (*video).get_width = Some(width);
        (*video).get_height = Some(height);
        (*video).get_frame_rate = Some(frame_rate);
        (*video).decode_frame = Some(decode_frame);
        (*video).get_aspect_ratio = Some(aspect_ratio);
        Ok(stream)
    }
}

/// Plays the sound for a video, if there is one. Returns its channel, or -1.
///
/// # Safety
///
/// `video` must be a C string.
unsafe fn play_sound(video: *const c_char) -> c_int {
    // Names of videos aren't longer than this, see `Video`.
    let mut name = [0; MAX_NAME + 10];
    let mut nowhere = [0.0; 3];
    let size = name.len();
    // SAFETY: the caller guarantees this, and the size is right.
    unsafe {
        FS_StripExtension(video, name.as_mut_ptr(), size);
        let function = c"dpvsimpledecode_open".as_ptr();
        engine::dp__strlcat(name.as_mut_ptr(), c".wav".as_ptr(), size, function, line!());
        let sound = S_PrecacheSound(name.as_ptr(), false, false);
        if sound.is_null() {
            return -1;
        }
        S_StartSound(-1, 0, sound, nowhere.as_mut_ptr(), 1.0, 0.0)
    }
}

/// # Safety
///
/// `stream` must come from [`dpvsimpledecode_open`] and not be closed, or null.
unsafe extern "C" fn close(stream: *mut c_void) {
    if stream.is_null() {
        return;
    }
    // SAFETY: the caller guarantees this, so all memory is there, and it isn't used again.
    unsafe {
        let Stream {
            file,
            pixels,
            data,
            channel,
            ..
        } = stream.cast::<Stream>().read();
        engine::free(pixels.cast(), FILE, line!());
        if let Ok(channel) = c_uint::try_from(channel) {
            S_StopChannel(channel, true, true);
        }
        if !data.is_null() {
            engine::free(data.cast(), FILE, line!());
        }
        drop(file);
        engine::free(stream, FILE, line!());
    }
}

/// # Safety
///
/// `stream` must come from [`dpvsimpledecode_open`] and not be closed.
unsafe fn info(stream: *mut c_void) -> Info {
    // SAFETY: the caller guarantees this.
    unsafe { (*stream.cast::<Stream>()).info }
}

/// # Safety
///
/// As for [`info`].
unsafe extern "C" fn width(stream: *mut c_void) -> c_uint {
    // SAFETY: the caller guarantees this.
    unsafe { info(stream) }.width.into()
}

/// # Safety
///
/// As for [`info`].
unsafe extern "C" fn height(stream: *mut c_void) -> c_uint {
    // SAFETY: the caller guarantees this.
    unsafe { info(stream) }.height.into()
}

/// # Safety
///
/// As for [`info`].
unsafe extern "C" fn frame_rate(stream: *mut c_void) -> f64 {
    // SAFETY: the caller guarantees this.
    unsafe { info(stream) }.frame_rate
}

/// # Safety
///
/// As for [`info`].
unsafe extern "C" fn aspect_ratio(stream: *mut c_void) -> f64 {
    // SAFETY: the caller guarantees this.
    unsafe { info(stream) }.aspect_ratio()
}

/// See [`DecodeFrame`].
///
/// # Safety
///
/// As for [`info`]. The image must be null, or as large as the [`Video`] says, and nothing
/// else may use it meanwhile.
unsafe extern "C" fn decode_frame(
    stream: *mut c_void,
    image: *mut c_void,
    red: c_uint,
    green: c_uint,
    blue: c_uint,
    bytes: c_uint,
    row: c_int,
) -> c_int {
    let format = match PixelFormat::new([red, green, blue], bytes) {
        Ok(format) => format,
        Err(problem) => {
            return match problem {
                FormatProblem::Red => problem::INVALIDRMASK,
                FormatProblem::Green => problem::INVALIDGMASK,
                FormatProblem::Blue => problem::INVALIDBMASK,
                FormatProblem::Overlap => problem::COLORMASKSOVERLAP,
                FormatProblem::TooLarge => problem::COLORMASKSEXCEEDBPP,
                FormatProblem::Bytes => problem::UNSUPPORTEDBPP,
            };
        }
    };
    // SAFETY: the caller guarantees this. The functions for files don't know the stream, and
    // its pixels are only used here.
    unsafe {
        let stream = &mut *stream.cast::<Stream>();
        let mut header = [0; video::FRAME_HEADER_SIZE];
        let header = stream.file.read_exact(&mut header).then_some(header);
        let size = match video::frame_size(header) {
            Ok(size) => size,
            Err(End::Regular) => return problem::EOF,
            Err(End::Damaged) => return problem::READERROR,
        };
        let pixels = raw::slice_mut(stream.pixels, stream.info.pixels());
        let video = stream.video;
        let width = stream.info.width.into();
        video::decode(stream.read(size), width, pixels);

        let image_size = raw::length((*video).width)
            .saturating_mul(raw::length((*video).height))
            .saturating_mul(format.bytes());
        let image = raw::slice_mut(image.cast(), image_size);
        format.store(pixels, width, image, raw::length(row));
    }
    0
}
