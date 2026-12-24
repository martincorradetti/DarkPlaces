//! Replaces `cap_ogg.c`; declared in `cap_ogg.h`. Only the client has it.
//!
//! Compresses the video that `cl_capturevideo` records with `libtheora` and `libvorbis`, and
//! writes it to an Ogg file. The libraries are loaded when the engine starts. `cl_screen.c`
//! starts this, and then calls it through function pointers for each picture and each part of
//! the sound.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_double, c_float, c_int, c_long, c_uchar, c_uint, c_void};
use core::mem::{self, MaybeUninit};
use core::ptr;
use std::io::Write;

use dp_image::avi::{Conversion, Plane, convert_planes};
use dp_image::ogv::{Encoding, Page, Wishes, first_page, sound_quality, speaker_places};

use crate::engine::{OwnSetting, Setting};
use crate::recording::{Bridge_Recording, Recording, SoundFrame};
use crate::recording::{FS_Close, FS_Write, fraction, start, tempmempool, vid_pixelheight};
use crate::vorbis::{Block, Comment, DspState, Info, StreamState};
use crate::vorbis::{LibraryFunction, Sys_FreeLibrary, Sys_LoadDependency, VORBIS};
use crate::{engine, raw};

const FILE: &CStr = c"cap_ogg.rs";

/// `CAPTUREVIDEOFORMAT_OGG_VORBIS_THEORA`
pub const FORMAT: c_uint = 1;
const FLAGS: c_uint = Setting::CLIENT | Setting::ARCHIVE;

static VP3: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_vp3compat",
    c"1",
    c"make VP3 compatible theora streams",
);
static QUALITY: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_quality",
    c"48",
    c"video quality factor (0 to 63), or -1 to use bitrate only; higher is better; setting both to -1 achieves unlimited quality",
);
static BITRATE: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_bitrate",
    c"-1",
    c"video bitrate (45 to 2000 kbps), or -1 to use quality only; higher is better; setting both to -1 achieves unlimited quality",
);
static KEY_FRAME_FACTOR: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_keyframe_bitrate_multiplier",
    c"1.5",
    c"how much more bit rate to use for keyframes, specified as a factor of at least 1",
);
static KEY_FRAME_MOST: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_keyframe_maxinterval",
    c"64",
    c"maximum keyframe interval (1 to 1000)",
);
static KEY_FRAME_LEAST: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_keyframe_mininterval",
    c"8",
    c"minimum keyframe interval (1 to 1000)",
);
static KEY_FRAME_THRESHOLD: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_keyframe_auto_threshold",
    c"80",
    c"threshold for key frame decision (0 to 100)",
);
static NOISE_SENSITIVITY: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_noise_sensitivity",
    c"1",
    c"video noise sensitivity (0 to 6); lower is better",
);
static SHARPNESS: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_theora_sharpness",
    c"0",
    c"sharpness (0 to 2); lower is sharper",
);
static SOUND_QUALITY: OwnSetting = OwnSetting::new(
    FLAGS,
    c"cl_capturevideo_ogg_vorbis_quality",
    c"3",
    c"audio quality (-1 to 10); higher is better",
);

// The structures of the libraries, as `cap_ogg.c` declares them.

/// `ogg_page`: a page, which the library owns.
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct OggPage {
    pub header: *mut c_uchar,
    pub header_len: c_long,
    pub body: *mut c_uchar,
    pub body_len: c_long,
}

/// `ogg_packet`: what a page has several of, or a part of.
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct Packet {
    pub packet: *mut c_uchar,
    pub bytes: c_long,
    pub b_o_s: c_long,
    pub e_o_s: c_long,
    pub granulepos: i64,
    pub packetno: i64,
}

/// `yuv_buffer`: a picture for the encoder.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct Image {
    pub y_width: c_int,
    pub y_height: c_int,
    pub y_stride: c_int,
    pub uv_width: c_int,
    pub uv_height: c_int,
    pub uv_stride: c_int,
    pub y: *mut c_uchar,
    pub u: *mut c_uchar,
    pub v: *mut c_uchar,
}

/// `theora_info`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct TheoraInfo {
    pub width: u32,
    pub height: u32,
    pub frame_width: u32,
    pub frame_height: u32,
    pub offset_x: u32,
    pub offset_y: u32,
    pub fps_numerator: u32,
    pub fps_denominator: u32,
    pub aspect_numerator: u32,
    pub aspect_denominator: u32,
    pub colorspace: c_uint,
    pub target_bitrate: c_int,
    pub quality: c_int,
    pub quick_p: c_int,
    pub version_major: c_uchar,
    pub version_minor: c_uchar,
    pub version_subminor: c_uchar,
    pub codec_setup: *mut c_void,
    pub dropframes_p: c_int,
    pub keyframe_auto_p: c_int,
    pub keyframe_frequency: u32,
    pub keyframe_frequency_force: u32,
    pub keyframe_data_target_bitrate: u32,
    pub keyframe_auto_threshold: i32,
    pub keyframe_mindistance: u32,
    pub noise_sensitivity: i32,
    pub sharpness: i32,
    pub pixelformat: c_uint,
}

/// `theora_state`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct TheoraState {
    pub i: *mut TheoraInfo,
    pub granulepos: i64,
    pub internal_encode: *mut c_void,
    pub internal_decode: *mut c_void,
}

/// `OC_CS_UNSPECIFIED`
const ANY_COLORS: c_uint = 0;
/// `OC_PF_420`: the colors have half the width and height.
const HALF_COLORS: c_uint = 0;
/// `TH_ENCCTL_SET_VP3_COMPATIBLE`
const SET_VP3: c_int = 10;

/// Declares the functions of the libraries, with their names there. `Loaded` is what the
/// engine finds, and `Library` has all of them.
macro_rules! functions {
    ($($list:ident { $($place:ident: $name:literal, fn($($argument:ty),*) $(-> $result:ty)?;)* })*) => {
        #[derive(Clone, Copy)]
        struct Loaded {
            $($($place: Option<unsafe extern "C" fn($($argument),*) $(-> $result)?>,)*)*
        }

        impl Loaded {
            const NONE: Self = Self { $($($place: None,)*)* };

            $(
                /// The functions of one library, for [`Sys_LoadDependency`].
                fn $list(loaded: *mut Self) -> impl AsRef<[LibraryFunction]> {
                    [$(LibraryFunction {
                        name: $name.as_ptr(),
                        // SAFETY: only a place in it, which the callers have.
                        place: unsafe { (&raw mut (*loaded).$place).cast() },
                    },)* LibraryFunction::END]
                }
            )*
        }

        #[derive(Clone, Copy)]
        struct Library {
            $($($place: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*)*
        }

        impl Library {
            fn new(loaded: &Loaded) -> Option<Self> {
                Some(Self { $($($place: loaded.$place?,)*)* })
            }
        }
    };
}

functions! {
    ogg {
        stream_add: c"ogg_stream_packetin", fn(*mut StreamState, *mut Packet) -> c_int;
        stream_page: c"ogg_stream_pageout", fn(*mut StreamState, *mut OggPage) -> c_int;
        stream_flush: c"ogg_stream_flush", fn(*mut StreamState, *mut OggPage) -> c_int;
        stream_start: c"ogg_stream_init", fn(*mut StreamState, c_int) -> c_int;
        stream_clear: c"ogg_stream_clear", fn(*mut StreamState) -> c_int;
        page_position: c"ogg_page_granulepos", fn(*mut OggPage) -> i64;
    }
    vorbisenc {
        sound_quality: c"vorbis_encode_init_vbr", fn(*mut Info, c_long, c_long, c_float) -> c_int;
    }
    vorbis {
        sound_info: c"vorbis_info_init", fn(*mut Info);
        sound_info_clear: c"vorbis_info_clear", fn(*mut Info);
        sound_comment: c"vorbis_comment_init", fn(*mut Comment);
        sound_comment_clear: c"vorbis_comment_clear", fn(*mut Comment);
        block_start: c"vorbis_block_init", fn(*mut DspState, *mut Block) -> c_int;
        block_clear: c"vorbis_block_clear", fn(*mut Block) -> c_int;
        sound_clear: c"vorbis_dsp_clear", fn(*mut DspState);
        sound_start: c"vorbis_analysis_init", fn(*mut DspState, *mut Info) -> c_int;
        // The engine never needed this one, but the library must have it.
        _sound_comment_only: c"vorbis_commentheader_out", fn(*mut Comment, *mut Packet) -> c_int;
        sound_headers: c"vorbis_analysis_headerout",
            fn(*mut DspState, *mut Comment, *mut Packet, *mut Packet, *mut Packet) -> c_int;
        sound_buffer: c"vorbis_analysis_buffer", fn(*mut DspState, c_int) -> *mut *mut c_float;
        sound_wrote: c"vorbis_analysis_wrote", fn(*mut DspState, c_int) -> c_int;
        sound_block: c"vorbis_analysis_blockout", fn(*mut DspState, *mut Block) -> c_int;
        block_analyze: c"vorbis_analysis", fn(*mut Block, *mut Packet) -> c_int;
        block_add: c"vorbis_bitrate_addblock", fn(*mut Block) -> c_int;
        sound_packet: c"vorbis_bitrate_flushpacket", fn(*mut DspState, *mut Packet) -> c_int;
        sound_time: c"vorbis_granule_time", fn(*mut DspState, i64) -> c_double;
    }
    theora {
        picture_info: c"theora_info_init", fn(*mut TheoraInfo);
        picture_info_clear: c"theora_info_clear", fn(*mut TheoraInfo);
        picture_comment: c"theora_comment_init", fn(*mut Comment);
        picture_comment_clear: c"theora_comment_clear", fn(*mut Comment);
        picture_start: c"theora_encode_init", fn(*mut TheoraState, *mut TheoraInfo) -> c_int;
        picture_add: c"theora_encode_YUVin", fn(*mut TheoraState, *mut Image) -> c_int;
        picture_packet: c"theora_encode_packetout", fn(*mut TheoraState, c_int, *mut Packet) -> c_int;
        picture_header: c"theora_encode_header", fn(*mut TheoraState, *mut Packet) -> c_int;
        picture_comment_header: c"theora_encode_comment", fn(*mut Comment, *mut Packet) -> c_int;
        picture_tables: c"theora_encode_tables", fn(*mut TheoraState, *mut Packet) -> c_int;
        picture_clear: c"theora_clear", fn(*mut TheoraState);
        picture_time: c"theora_granule_time", fn(*mut TheoraState, i64) -> c_double;
        picture_control: c"theora_control", fn(*mut TheoraState, c_int, *mut c_void, usize) -> c_int;
    }
}

/// The libraries. They are null if they aren't loaded.
struct Libraries {
    ogg: *mut c_void,
    theora: *mut c_void,
    vorbis: *mut c_void,
    vorbisenc: *mut c_void,
    functions: Loaded,
}

struct Global(UnsafeCell<Libraries>);

// SAFETY: only the main thread uses this.
unsafe impl Sync for Global {}

static LIBRARIES: Global = Global(UnsafeCell::new(Libraries {
    ogg: ptr::null_mut(),
    theora: ptr::null_mut(),
    vorbis: ptr::null_mut(),
    vorbisenc: ptr::null_mut(),
    functions: Loaded::NONE,
}));

/// `None` if one of the libraries isn't loaded.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn library() -> Option<Library> {
    // SAFETY: the caller guarantees that nothing changes this at the same time.
    let libraries = unsafe { &*LIBRARIES.0.get() };
    let handles = [
        libraries.ogg,
        libraries.theora,
        libraries.vorbis,
        libraries.vorbisenc,
    ];
    if handles.iter().any(|handle| handle.is_null()) {
        return None;
    }
    Library::new(&libraries.functions)
}

/// The names of a library, and a null pointer. On Windows it has three, of which the first
/// has a version, on macOS one, and elsewhere two.
macro_rules! names {
    ($name:literal, $version:literal, $windows_version:literal) => {
        if cfg!(windows) {
            &[
                concat!("lib", $name, "-", $windows_version, ".dll\0")
                    .as_ptr()
                    .cast(),
                concat!("lib", $name, ".dll\0").as_ptr().cast(),
                concat!($name, ".dll\0").as_ptr().cast(),
                ptr::null(),
            ]
        } else if cfg!(target_os = "macos") {
            &[
                concat!("lib", $name, ".dylib\0").as_ptr().cast(),
                ptr::null(),
            ]
        } else {
            &[
                concat!("lib", $name, ".so.", $version, "\0")
                    .as_ptr()
                    .cast(),
                concat!("lib", $name, ".so\0").as_ptr().cast(),
                ptr::null(),
            ]
        }
    };
}

const OGG: &[*const c_char] = names!("ogg", "0", "0");
const THEORA: &[*const c_char] = names!("theora", "0", "0");
const VORBISENC: &[*const c_char] = names!("vorbisenc", "2", "2");

/// Loads the libraries and adds the settings.
///
/// # Safety
///
/// Only the main thread may call this, once when the engine starts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SCR_CaptureVideo_Ogg_Init() {
    /// # Safety
    ///
    /// As for [`Sys_LoadDependency`].
    unsafe fn load(
        names: &[*const c_char],
        handle: *mut *mut c_void,
        functions: impl AsRef<[LibraryFunction]>,
    ) -> bool {
        // SAFETY: the caller guarantees this. The engine only reads the names.
        unsafe {
            Sys_LoadDependency(
                names.as_ptr().cast_mut(),
                handle,
                functions.as_ref().as_ptr(),
            )
        }
    }

    // SAFETY: the caller guarantees that nothing else uses the libraries. A function has the
    // size of a pointer, and all lists end with null.
    unsafe {
        let libraries = LIBRARIES.0.get();
        let functions = &raw mut (*libraries).functions;
        // Without one of them, the others aren't of use.
        let _ = load(OGG, &raw mut (*libraries).ogg, Loaded::ogg(functions))
            && load(
                THEORA,
                &raw mut (*libraries).theora,
                Loaded::theora(functions),
            )
            && load(
                VORBIS,
                &raw mut (*libraries).vorbis,
                Loaded::vorbis(functions),
            )
            && load(
                VORBISENC,
                &raw mut (*libraries).vorbisenc,
                Loaded::vorbisenc(functions),
            );
    }

    for setting in [
        &VP3,
        &QUALITY,
        &BITRATE,
        &KEY_FRAME_FACTOR,
        &KEY_FRAME_MOST,
        &KEY_FRAME_LEAST,
        &KEY_FRAME_THRESHOLD,
        &NOISE_SENSITIVITY,
        &SHARPNESS,
        &SOUND_QUALITY,
    ] {
        setting.register();
    }
}

/// Whether the libraries are loaded.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SCR_CaptureVideo_Ogg_Available() -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { library().is_some() }
}

/// Closes the libraries.
///
/// # Safety
///
/// Only the main thread may call this, while no video is recorded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SCR_CaptureVideo_Ogg_CloseDLL() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let libraries = LIBRARIES.0.get();
        Sys_FreeLibrary(&raw mut (*libraries).vorbisenc);
        Sys_FreeLibrary(&raw mut (*libraries).vorbis);
        Sys_FreeLibrary(&raw mut (*libraries).theora);
        Sys_FreeLibrary(&raw mut (*libraries).ogg);
    }
}

/// What this file remembers of a video, in memory of the engine. The libraries keep pointers
/// into it, so it stays where it is, and is only used through a pointer. All zeros is valid.
struct Video {
    pictures: StreamState,
    sound: StreamState,
    theora: TheoraState,
    vorbis: DspState,
    block: Block,
    info: Info,
    /// The last picture. It is only compressed when the next one comes, because the last one of
    /// the video has to be marked.
    image: Image,
    /// How many times it is shown. 0 if there is no picture yet.
    times: c_int,
    picture_page: Page,
    sound_page: Page,
}

/// A video that is recorded, with what is needed for it.
#[derive(Clone, Copy)]
struct Recorder {
    library: Library,
    file: *mut c_void,
    video: *mut Video,
    has_sound: bool,
}

/// Tells the developers that a library failed. They only see it on a terminal.
fn report_error() {
    // It doesn't matter if there is none.
    let _ = writeln!(std::io::stderr(), "Internal Ogg library error.");
}

/// The methods need a video that is recorded, and only the main thread may call them. This is
/// what "as for all" means below.
impl Recorder {
    /// `None` if no video is recorded with this file.
    ///
    /// # Safety
    ///
    /// As for all.
    unsafe fn current(recording: &Recording) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        unsafe {
            Some(Self {
                library: library()?,
                file: *recording.file,
                video: (*recording.state).cast(),
                has_sound: recording.sound_rate != 0,
            })
        }
    }

    /// # Safety
    ///
    /// As for all.
    unsafe fn write(&self, data: &[u8]) {
        // SAFETY: the file is open.
        unsafe { FS_Write(self.file, data.as_ptr().cast(), data.len()) };
    }

    /// Writes a page without waiting for the other stream.
    ///
    /// # Safety
    ///
    /// As for all. The page must be from the library.
    unsafe fn write_page(&self, page: &OggPage) {
        // SAFETY: the caller guarantees this.
        unsafe {
            let (header, body) = page.parts();
            self.write(header);
            self.write(body);
        }
    }

    /// The next page of a stream, if there is enough for one.
    ///
    /// # Safety
    ///
    /// As for all. The page can only be used until something is added to the stream.
    unsafe fn next_page(&self, stream: *mut StreamState) -> Option<OggPage> {
        let mut page = MaybeUninit::uninit();
        // SAFETY: the library sets the page if it returns more than 0.
        unsafe {
            ((self.library.stream_page)(stream, page.as_mut_ptr()) > 0).then(|| page.assume_init())
        }
    }

    /// Writes all pages of a stream that are complete.
    ///
    /// # Safety
    ///
    /// As for all.
    unsafe fn write_complete(&self, stream: *mut StreamState) {
        // SAFETY: the caller guarantees this.
        unsafe {
            while let Some(page) = self.next_page(stream) {
                self.write_page(&page);
            }
        }
    }

    /// Writes everything that a stream still has, even if that is less than a page.
    ///
    /// # Safety
    ///
    /// As for all.
    unsafe fn write_rest(&self, stream: *mut StreamState) {
        loop {
            let mut page = MaybeUninit::uninit();
            // SAFETY: the library sets the page if it returns more than 0.
            unsafe {
                let result = (self.library.stream_flush)(stream, page.as_mut_ptr());
                if result < 0 {
                    report_error();
                }
                if result <= 0 {
                    return;
                }
                self.write_page(page.assume_init_ref());
            }
        }
    }

    /// Writes the first header of a stream, which has a page of its own.
    ///
    /// # Safety
    ///
    /// As for all. The packet must be from the library.
    unsafe fn write_first(&self, stream: *mut StreamState, packet: &mut Packet) {
        // SAFETY: the caller guarantees this.
        unsafe {
            (self.library.stream_add)(stream, packet);
            match self.next_page(stream) {
                Some(page) => self.write_page(&page),
                None => report_error(),
            }
        }
    }

    /// Writes the pages that are complete, in the order in which they end. The last page of
    /// each stream waits for the other stream.
    ///
    /// # Safety
    ///
    /// As for all.
    unsafe fn write_ordered(&self) {
        let (library, video) = (&self.library, self.video);
        // SAFETY: the caller guarantees this. The libraries don't know about the two pages.
        unsafe {
            let (pictures, sound) = (&raw mut (*video).pictures, &raw mut (*video).sound);
            if !self.has_sound {
                self.write_complete(pictures);
                return;
            }
            loop {
                let waiting = &mut (*video).picture_page;
                if waiting.is_empty()
                    && let Some(mut page) = self.next_page(pictures)
                {
                    let position = (library.page_position)(&mut page);
                    let time = (library.picture_time)(&raw mut (*video).theora, position);
                    let (header, body) = page.parts();
                    if !waiting.store(header, body, time) {
                        engine::Sys_Error(c"video page too long".as_ptr());
                    }
                }
                let waiting = &mut (*video).sound_page;
                if waiting.is_empty()
                    && let Some(mut page) = self.next_page(sound)
                {
                    let position = (library.page_position)(&mut page);
                    let time = (library.sound_time)(&raw mut (*video).vorbis, position);
                    let (header, body) = page.parts();
                    if !waiting.store(header, body, time) {
                        engine::Sys_Error(c"audio page too long".as_ptr());
                    }
                }
                let pages = (&mut (*video).picture_page, &mut (*video).sound_page);
                match first_page(pages.0, pages.1) {
                    Some(page) => self.write(page.take()),
                    None => return,
                }
            }
        }
    }

    /// Writes a page that waited for the other stream, if there is one.
    ///
    /// # Safety
    ///
    /// As for all. The page must be from the video.
    unsafe fn write_waiting(&self, page: *mut Page) {
        // SAFETY: the caller guarantees this.
        unsafe {
            let page = &mut *page;
            if !page.is_empty() {
                self.write(page.take());
            }
        }
    }

    /// Compresses the last picture as often as it is shown. `end` is whether the video ends
    /// after it.
    ///
    /// # Safety
    ///
    /// As for all.
    unsafe fn compress_picture(&self, end: bool) {
        let (library, video) = (&self.library, self.video);
        // SAFETY: the caller guarantees this.
        unsafe {
            let (theora, stream) = (&raw mut (*video).theora, &raw mut (*video).pictures);
            let times = (*video).times;
            for left in (0..times).rev() {
                (library.picture_add)(theora, &raw mut (*video).image);
                let last = c_int::from(end && left == 0);
                let mut packet = MaybeUninit::uninit();
                while (library.picture_packet)(theora, last, packet.as_mut_ptr()) != 0 {
                    (library.stream_add)(stream, packet.as_mut_ptr());
                }
                self.write_ordered();
            }
        }
    }

    /// Compresses the sound that was added, as far as that is enough for a block.
    ///
    /// # Safety
    ///
    /// As for all. The video must have sound.
    unsafe fn compress_sound(&self, write: bool) {
        let (library, video) = (&self.library, self.video);
        // SAFETY: the caller guarantees this.
        unsafe {
            let (vorbis, block) = (&raw mut (*video).vorbis, &raw mut (*video).block);
            while (library.sound_block)(vorbis, block) == 1 {
                (library.block_analyze)(block, ptr::null_mut());
                (library.block_add)(block);
                let mut packet = MaybeUninit::uninit();
                while (library.sound_packet)(vorbis, packet.as_mut_ptr()) != 0 {
                    (library.stream_add)(&raw mut (*video).sound, packet.as_mut_ptr());
                }
                if write {
                    self.write_ordered();
                }
            }
        }
    }

    /// Frees what the libraries have for the sound.
    ///
    /// # Safety
    ///
    /// As for all. The sound can't be used afterwards.
    unsafe fn clear_sound(&self) {
        let (library, video) = (&self.library, self.video);
        // SAFETY: the caller guarantees this.
        unsafe {
            (library.stream_clear)(&raw mut (*video).sound);
            (library.block_clear)(&raw mut (*video).block);
            (library.sound_clear)(&raw mut (*video).vorbis);
        }
    }

    /// Frees the video and closes the file.
    ///
    /// # Safety
    ///
    /// As for all. The video can't be used afterwards.
    unsafe fn close(self, recording: &Recording) {
        let (library, video) = (&self.library, self.video);
        // SAFETY: the caller guarantees this.
        unsafe {
            (library.stream_clear)(&raw mut (*video).pictures);
            (library.picture_clear)(&raw mut (*video).theora);
            (library.sound_info_clear)(&raw mut (*video).info);
            // The other parts of the picture are in the same memory.
            engine::free((*video).image.y.cast(), FILE, line!());
            engine::free(video.cast(), FILE, line!());
            FS_Close(self.file);
            *recording.file = ptr::null_mut();
        }
    }
}

impl OggPage {
    /// # Safety
    ///
    /// The page must be from the library, and nothing may be added to its stream meanwhile.
    unsafe fn parts(&self) -> (&[u8], &[u8]) {
        // SAFETY: the caller guarantees this.
        unsafe {
            (
                raw::slice(self.header, self.header_len as usize),
                raw::slice(self.body, self.body_len as usize),
            )
        }
    }
}

/// Completes and closes the file.
///
/// # Safety
///
/// A video must be recorded with this file, and only the main thread may call this. The video
/// can't be used afterwards.
unsafe extern "C" fn end() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let recording = Bridge_Recording();
        let Some(recorder) = Recorder::current(&recording) else {
            return;
        };
        let video = recorder.video;
        recorder.compress_picture(true);
        if recorder.has_sound {
            // This is the end of the sound.
            (recorder.library.sound_wrote)(&raw mut (*video).vorbis, 0);
            recorder.compress_sound(true);
            recorder.write_waiting(&raw mut (*video).sound_page);
        }
        recorder.write_waiting(&raw mut (*video).picture_page);

        let (pictures, sound) = (&raw mut (*video).pictures, &raw mut (*video).sound);
        recorder.write_complete(pictures);
        if recorder.has_sound {
            recorder.write_complete(sound);
        }
        recorder.write_rest(pictures);
        if recorder.has_sound {
            recorder.write_rest(sound);
            recorder.clear_sound();
        }
        recorder.close(&recording);
    }
}

/// Adds a picture that is shown `count` times.
///
/// # Safety
///
/// A video must be recorded with this file, and only the main thread may call this. The
/// picture must have the size of the video, with 4 bytes for each pixel.
unsafe extern "C" fn add_picture(count: c_int, picture: *mut u8) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let recording = Bridge_Recording();
        let Some(recorder) = Recorder::current(&recording) else {
            return;
        };
        let video = recorder.video;
        recorder.compress_picture(false);

        let image = (*video).image;
        let plane = |data, row, rows| Plane {
            data: raw::slice_mut(data, raw::length(row) * raw::length(rows)),
            row: raw::length(row),
        };
        let conversion = Conversion {
            scale: &*recording.scale,
            range: &*recording.range,
        };
        let (width, height) = (raw::length(recording.width), raw::length(recording.height));
        convert_planes(
            conversion,
            width,
            raw::slice(picture, width * height * 4),
            [
                plane(image.y, image.y_stride, image.y_height),
                plane(image.u, image.uv_stride, image.uv_height),
                plane(image.v, image.uv_stride, image.uv_height),
            ],
        );
        (*video).times = count;
    }
}

/// Adds sound.
///
/// # Safety
///
/// A video with sound must be recorded with this file, and only the main thread may call this.
/// There must be so many frames.
unsafe extern "C" fn add_sound(frames: *const SoundFrame, count: usize) {
    // SAFETY: the caller guarantees this. The library gives space for that many samples in
    // each of its channels, of which there are as many as speakers.
    unsafe {
        let recording = Bridge_Recording();
        let Some(recorder) = Recorder::current(&recording) else {
            return;
        };
        let (library, vorbis) = (&recorder.library, &raw mut (*recorder.video).vorbis);
        let frames = raw::slice(frames, count);
        let buffers = (library.sound_buffer)(vorbis, count as c_int);
        let speakers = raw::length(recording.channels);
        for (speaker, &place) in speaker_places(speakers).iter().enumerate().take(speakers) {
            let buffer = *buffers.add(place);
            for (i, frame) in frames.iter().enumerate() {
                buffer.add(i).write(frame[speaker]);
            }
        }
        (library.sound_wrote)(vorbis, count as c_int);
        recorder.compress_sound(false);
        recorder.write_ordered();
    }
}

/// Space for a picture in which the brightness has a size that is a multiple of 16.
///
/// # Safety
///
/// Only the main thread may call this.
unsafe fn image(width: c_int, height: c_int) -> Image {
    let brightness = raw::length(width) * raw::length(height);
    let colors = raw::length(width / 2) * raw::length(height / 2);
    // SAFETY: the caller guarantees this, and the three parts are in the memory.
    unsafe {
        let size = brightness + 2 * colors;
        let y = engine::allocate(tempmempool, size, FILE, line!()).cast::<u8>();
        Image {
            y_width: width,
            y_height: height,
            y_stride: width,
            uv_width: width / 2,
            uv_height: height / 2,
            uv_stride: width / 2,
            y,
            u: y.add(brightness),
            v: y.add(brightness + colors),
        }
    }
}

/// Starts to write the video that `cls.capturevideo` describes.
///
/// # Safety
///
/// Only the main thread may call this, while the libraries are loaded and no video is
/// written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SCR_CaptureVideo_Ogg_BeginVideo() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let recording = Bridge_Recording();
        let Some(file) = start(&recording, FORMAT, c"ogv") else {
            return;
        };
        *recording.end = Some(end);
        *recording.add_picture = Some(add_picture);
        *recording.add_sound = Some(add_sound);
        let state = engine::allocate(tempmempool, size_of::<Video>(), FILE, line!());
        *recording.state = state;
        let video = state.cast::<Video>();
        let has_sound = recording.sound_rate != 0;

        let Some(library) = library() else {
            // The engine asks for this before.
            engine::Sys_Error(c"no libraries for the video".as_ptr());
        };
        let recorder = Recorder {
            library,
            file,
            video,
            has_sound,
        };

        // The streams need different numbers.
        let number = engine::rand();
        (library.stream_start)(&raw mut (*video).pictures, number);
        if has_sound {
            let mut other = engine::rand();
            while other == number {
                other = engine::rand();
            }
            (library.stream_start)(&raw mut (*video).sound, other);
        }

        let mut info = MaybeUninit::uninit();
        (library.picture_info)(info.as_mut_ptr());
        let encoding = encoding();
        let mut info: TheoraInfo = info.assume_init();
        let round = |size: c_int| size.wrapping_add(15) & !15;
        let (width, height) = (round(recording.width), round(recording.height));
        (*video).image = image(width, height);
        (info.frame_width, info.frame_height) = (recording.width as u32, recording.height as u32);
        (info.width, info.height) = (width as u32, height as u32);
        let rate = recording.frame_rate / f64::from(recording.frame_step);
        [info.fps_numerator, info.fps_denominator] = fraction(rate, 1001).map(|part| part as u32);
        let aspect = (1.0 / vid_pixelheight.value).into();
        [info.aspect_numerator, info.aspect_denominator] =
            fraction(aspect, 1000).map(|part| part as u32);
        info.colorspace = ANY_COLORS;
        info.pixelformat = HALF_COLORS;
        info.quick_p = 1;
        info.dropframes_p = 0;
        info.target_bitrate = encoding.bitrate;
        info.quality = encoding.quality;
        info.keyframe_data_target_bitrate = encoding.key_frame_bitrate;
        info.keyframe_frequency = encoding.key_frame_most;
        info.keyframe_frequency_force = encoding.key_frame_most;
        info.keyframe_mindistance = encoding.key_frame_least;
        info.keyframe_auto_p = encoding.key_frame_auto.into();
        info.keyframe_auto_threshold = encoding.key_frame_threshold;
        info.noise_sensitivity = encoding.noise_sensitivity;
        info.sharpness = encoding.sharpness;

        let theora = &raw mut (*video).theora;
        let mut started = (library.picture_start)(theora, &mut info) == 0;
        (library.picture_info_clear)(&mut info);
        if started && VP3.integer() != 0 {
            let mut compatible: c_int = 1;
            let place = (&raw mut compatible).cast();
            (library.picture_control)(theora, SET_VP3, place, size_of::<c_int>());
            if compatible == 0 {
                let text = c"Warning: theora stream is not fully VP3 compatible\n".as_ptr();
                engine::Con_DPrintf(text);
            }
        }

        let mut comment = MaybeUninit::uninit();
        let comment = comment.as_mut_ptr();
        if has_sound {
            let (info, vorbis) = (&raw mut (*video).info, &raw mut (*video).vorbis);
            (library.sound_info)(info);
            let rate = recording.sound_rate as c_long;
            let quality = sound_quality(SOUND_QUALITY.value());
            started &= (library.sound_quality)(info, recording.channels.into(), rate, quality) == 0;
            (library.sound_comment)(comment);
            started &= (library.sound_start)(vorbis, info) == 0;
            (library.block_start)(vorbis, &raw mut (*video).block);
        }
        if !started {
            engine::Con_Printf(
                c"^1Failed to compress the video, cancelling video capture.\n".as_ptr(),
            );
            if has_sound {
                (library.sound_comment_clear)(comment);
                recorder.clear_sound();
            }
            recorder.close(&recording);
            *recording.state = ptr::null_mut();
            *recording.error = true;
            return;
        }

        write_headers(&recorder, comment);
    }
}

/// What the settings say about the pictures.
fn encoding() -> Encoding {
    let encoding = Encoding::new(&Wishes {
        bitrate: BITRATE.integer(),
        quality: QUALITY.integer(),
        key_frame_factor: KEY_FRAME_FACTOR.value(),
        key_frame_most: KEY_FRAME_MOST.integer(),
        key_frame_least: KEY_FRAME_LEAST.integer(),
        key_frame_threshold: KEY_FRAME_THRESHOLD.integer(),
        noise_sensitivity: NOISE_SENSITIVITY.integer(),
        sharpness: SHARPNESS.integer(),
    });
    if encoding.odd_bitrate {
        let text = c"WARNING: requesting an odd bitrate for theora (sensible values range from 45 to 2000 kbps)\n";
        // SAFETY: without arguments.
        unsafe { engine::Con_DPrintf(text.as_ptr()) };
    }
    encoding
}

/// Writes the headers of both streams. `sound_comment` is only used if there is sound, and
/// then freed.
///
/// # Safety
///
/// Only [`SCR_CaptureVideo_Ogg_BeginVideo`] may call this.
unsafe fn write_headers(recorder: &Recorder, sound_comment: *mut Comment) {
    let (library, video) = (&recorder.library, recorder.video);
    // SAFETY: the caller guarantees this. The libraries set the packets, or leave them empty.
    unsafe {
        let theora = &raw mut (*video).theora;
        let (pictures, sound) = (&raw mut (*video).pictures, &raw mut (*video).sound);
        let mut packet: Packet = mem::zeroed();
        let mut comment = MaybeUninit::uninit();
        (library.picture_comment)(comment.as_mut_ptr());
        (library.picture_header)(theora, &mut packet);
        recorder.write_first(pictures, &mut packet);
        (library.picture_comment_header)(comment.as_mut_ptr(), &mut packet);
        (library.stream_add)(pictures, &mut packet);
        (library.picture_tables)(theora, &mut packet);
        (library.stream_add)(pictures, &mut packet);
        (library.picture_comment_clear)(comment.as_mut_ptr());

        if recorder.has_sound {
            let mut packets: [Packet; 3] = mem::zeroed();
            let [first, second, third] = &mut packets;
            let vorbis = &raw mut (*video).vorbis;
            (library.sound_headers)(vorbis, sound_comment, first, second, third);
            recorder.write_first(sound, first);
            (library.stream_add)(sound, second);
            (library.stream_add)(sound, third);
            (library.sound_comment_clear)(sound_comment);
        }

        recorder.write_rest(pictures);
        if recorder.has_sound {
            recorder.write_rest(sound);
        }
    }
}
