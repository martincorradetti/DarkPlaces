//! Replaces `snd_ogg.c`; declared in `snd_ogg.h`. Only the client has it.
//!
//! Loads Ogg Vorbis files with `libvorbisfile`, which is loaded when the engine starts.
//! Short sounds are decompressed at once and then the same as WAV files. Of long ones, the
//! file is kept, and each channel decompresses it while it is played.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_double, c_float, c_int, c_long, c_uchar, c_void};
use core::mem::MaybeUninit;
use core::ptr;

use dp_audio::ogg::{self, Decoder, Origin, Place, Tags, Window};

use crate::engine::Setting;
use crate::sound::{Channel, FS_LoadFile, Fetcher, Format, Sfx, developer_loading, snd_mempool};
use crate::{engine, raw};

// The structures of the libraries, as `snd_ogg.c` declares them. Most is only here because the
// engine has to know how large `VorbisFile` is.

/// `ov_callbacks`: how the library reads a file.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
#[allow(missing_docs)]
pub struct Callbacks {
    pub read: unsafe extern "C" fn(*mut c_void, usize, usize, *mut c_void) -> usize,
    pub seek: unsafe extern "C" fn(*mut c_void, i64, c_int) -> c_int,
    pub close: unsafe extern "C" fn(*mut c_void) -> c_int,
    pub tell: unsafe extern "C" fn(*mut c_void) -> c_long,
}

/// `ogg_sync_state`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct SyncState {
    pub data: *mut c_uchar,
    pub storage: c_int,
    pub fill: c_int,
    pub returned: c_int,
    pub unsynced: c_int,
    pub headerbytes: c_int,
    pub bodybytes: c_int,
}

/// `vorbis_info`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct Info {
    pub version: c_int,
    pub channels: c_int,
    /// Samples per second, for each channel.
    pub rate: c_long,
    pub bitrate_upper: c_long,
    pub bitrate_nominal: c_long,
    pub bitrate_lower: c_long,
    pub bitrate_window: c_long,
    pub codec_setup: *mut c_void,
}

/// `ogg_stream_state`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct StreamState {
    pub body_data: *mut c_uchar,
    pub body_storage: c_long,
    pub body_fill: c_long,
    pub body_returned: c_long,
    pub lacing_vals: *mut c_int,
    pub granule_vals: *mut i64,
    pub lacing_storage: c_long,
    pub lacing_fill: c_long,
    pub lacing_packet: c_long,
    pub lacing_returned: c_long,
    pub header: [c_uchar; 282],
    pub header_fill: c_int,
    pub e_o_s: c_int,
    pub b_o_s: c_int,
    pub serialno: c_long,
    pub pageno: c_long,
    pub packetno: i64,
    pub granulepos: i64,
}

/// `vorbis_dsp_state`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs, non_snake_case)]
pub struct DspState {
    pub analysisp: c_int,
    pub vi: *mut Info,
    pub pcm: *mut *mut c_float,
    pub pcmret: *mut *mut c_float,
    pub pcm_storage: c_int,
    pub pcm_current: c_int,
    pub pcm_returned: c_int,
    pub preextrapolate: c_int,
    pub eofflag: c_int,
    pub lW: c_long,
    pub W: c_long,
    pub nW: c_long,
    pub centerW: c_long,
    pub granulepos: i64,
    pub sequence: i64,
    pub glue_bits: i64,
    pub time_bits: i64,
    pub floor_bits: i64,
    pub res_bits: i64,
    pub backend_state: *mut c_void,
}

/// `oggpack_buffer`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct PackBuffer {
    pub endbyte: c_long,
    pub endbit: c_int,
    pub buffer: *mut c_uchar,
    pub ptr: *mut c_uchar,
    pub storage: c_long,
}

/// `vorbis_block`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs, non_snake_case)]
pub struct Block {
    pub pcm: *mut *mut c_float,
    pub opb: PackBuffer,
    pub lW: c_long,
    pub W: c_long,
    pub nW: c_long,
    pub pcmend: c_int,
    pub mode: c_int,
    pub eofflag: c_int,
    pub granulepos: i64,
    pub sequence: i64,
    pub vd: *mut DspState,
    pub localstore: *mut c_void,
    pub localtop: c_long,
    pub localalloc: c_long,
    pub totaluse: c_long,
    pub reap: *mut c_void,
    pub glue_bits: c_long,
    pub time_bits: c_long,
    pub floor_bits: c_long,
    pub res_bits: c_long,
    pub internal: *mut c_void,
}

/// `vorbis_comment`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct Comment {
    pub user_comments: *mut *mut c_char,
    pub comment_lengths: *mut c_int,
    pub comments: c_int,
    pub vendor: *mut c_char,
}

/// `OggVorbis_File`: a file that is being decompressed.
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct VorbisFile {
    pub datasource: *mut c_void,
    pub seekable: c_int,
    pub offset: i64,
    pub end: i64,
    pub oy: SyncState,
    pub links: c_int,
    pub offsets: *mut i64,
    pub dataoffsets: *mut i64,
    pub serialnos: *mut c_long,
    pub pcmlengths: *mut i64,
    pub vi: *mut Info,
    pub vc: *mut Comment,
    pub pcm_offset: i64,
    pub ready_state: c_int,
    pub current_serialno: c_long,
    pub current_link: c_int,
    pub bittrack: c_double,
    pub samptrack: c_double,
    pub os: StreamState,
    pub vd: DspState,
    pub vb: Block,
    pub callbacks: Callbacks,
}

/// `dllfunction_t`: a function to look for in a library, and where to store it.
#[repr(C)]
struct LibraryFunction {
    name: *const c_char,
    place: *mut *mut c_void,
}

unsafe extern "C" {
    /// Whether to decompress long sounds while they are played, or with 2 all of them.
    static snd_streaming: Setting;
    /// How many seconds are long.
    static snd_streaming_length: Setting;
    /// Reads samples of sounds that are in memory.
    static wav_fetcher: Fetcher;

    /// Loads a library, which can have several names. Both lists end with null. Returns
    /// whether it was found and has all of the functions. If not, they are set to null.
    fn Sys_LoadDependency(
        names: *mut *const c_char,
        handle: *mut *mut c_void,
        functions: *const LibraryFunction,
    ) -> bool;
    /// Closes a library, unless that is null, and sets it to null.
    fn Sys_FreeLibrary(handle: *mut *mut c_void);
}

type Clear = unsafe extern "C" fn(*mut VorbisFile) -> c_int;
type GetInfo = unsafe extern "C" fn(*mut VorbisFile, link: c_int) -> *mut Info;
type GetComment = unsafe extern "C" fn(*mut VorbisFile, link: c_int) -> *mut Comment;
type Open = unsafe extern "C" fn(
    source: *mut c_void,
    *mut VorbisFile,
    initial: *const c_char,
    initial_bytes: c_long,
    Callbacks,
) -> c_int;
type Seek = unsafe extern "C" fn(*mut VorbisFile, frame: i64) -> c_int;
type Total = unsafe extern "C" fn(*mut VorbisFile, link: c_int) -> i64;
type Read = unsafe extern "C" fn(
    *mut VorbisFile,
    buffer: *mut c_char,
    length: c_int,
    big_endian: c_int,
    width: c_int,
    signed: c_int,
    bitstream: *mut c_int,
) -> c_long;
type Query = unsafe extern "C" fn(*mut Comment, tag: *const c_char, count: c_int) -> *mut c_char;

/// The functions of `libvorbisfile`, and the only one of `libvorbis`. All zeros is valid.
#[derive(Clone, Copy)]
struct Functions {
    clear: Option<Clear>,
    info: Option<GetInfo>,
    comment: Option<GetComment>,
    open: Option<Open>,
    seek: Option<Seek>,
    total: Option<Total>,
    read: Option<Read>,
    query: Option<Query>,
}

/// The libraries.
struct Libraries {
    vorbis: *mut c_void,
    vorbisfile: *mut c_void,
    functions: Functions,
}

struct Global(UnsafeCell<Libraries>);

// SAFETY: the main thread changes this when the engine starts and ends, while no sounds are
// played. Otherwise it is only read.
unsafe impl Sync for Global {}

static LIBRARIES: Global = Global(UnsafeCell::new(Libraries {
    vorbis: ptr::null_mut(),
    vorbisfile: ptr::null_mut(),
    functions: Functions {
        clear: None,
        info: None,
        comment: None,
        open: None,
        seek: None,
        total: None,
        read: None,
        query: None,
    },
}));

/// The functions of the libraries, all of them there.
#[derive(Clone, Copy)]
struct Library {
    clear: Clear,
    info: GetInfo,
    comment: GetComment,
    open: Open,
    seek: Seek,
    total: Total,
    read: Read,
    query: Query,
}

/// `None` if the libraries aren't loaded.
fn library() -> Option<Library> {
    // SAFETY: nothing changes this at the same time, see `Global`.
    let functions = unsafe {
        let libraries = LIBRARIES.0.get();
        if (*libraries).vorbisfile.is_null() {
            return None;
        }
        (*libraries).functions
    };
    Some(Library {
        clear: functions.clear?,
        info: functions.info?,
        comment: functions.comment?,
        open: functions.open?,
        seek: functions.seek?,
        total: functions.total?,
        read: functions.read?,
        query: functions.query?,
    })
}

/// The names of `libvorbis`, and a null pointer.
const VORBIS: &[*const c_char] = if cfg!(windows) {
    &[
        c"libvorbis-0.dll".as_ptr(),
        c"libvorbis.dll".as_ptr(),
        c"vorbis.dll".as_ptr(),
        ptr::null(),
    ]
} else if cfg!(target_os = "macos") {
    &[c"libvorbis.dylib".as_ptr(), ptr::null()]
} else {
    &[
        c"libvorbis.so.0".as_ptr(),
        c"libvorbis.so".as_ptr(),
        ptr::null(),
    ]
};

/// The names of `libvorbisfile`, and a null pointer.
const VORBISFILE: &[*const c_char] = if cfg!(windows) {
    &[
        c"libvorbisfile-3.dll".as_ptr(),
        c"libvorbisfile.dll".as_ptr(),
        c"vorbisfile.dll".as_ptr(),
        ptr::null(),
    ]
} else if cfg!(target_os = "macos") {
    &[c"libvorbisfile.dylib".as_ptr(), ptr::null()]
} else {
    &[
        c"libvorbisfile.so.3".as_ptr(),
        c"libvorbisfile.so".as_ptr(),
        ptr::null(),
    ]
};

/// Loads the libraries, unless they are loaded or the user doesn't want them (`-novorbis`).
/// Returns whether they are loaded.
///
/// # Safety
///
/// Only the main thread may call this, while nothing mixes sounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn OGG_OpenLibrary() -> bool {
    // SAFETY: the caller guarantees that nothing else uses the functions. A function has the
    // size of a pointer. The engine only reads the names.
    unsafe {
        let libraries = LIBRARIES.0.get();
        if !(*libraries).vorbisfile.is_null() {
            return true;
        }
        if engine::Sys_CheckParm(c"-novorbis".as_ptr()) != 0 {
            return false;
        }
        macro_rules! function {
            ($name:literal, $place:ident) => {
                LibraryFunction {
                    name: $name.as_ptr(),
                    place: (&raw mut (*libraries).functions.$place).cast(),
                }
            };
        }
        const END: LibraryFunction = LibraryFunction {
            name: ptr::null(),
            place: ptr::null_mut(),
        };
        let vorbis = [function!(c"vorbis_comment_query", query), END];
        let vorbisfile = [
            function!(c"ov_clear", clear),
            function!(c"ov_info", info),
            function!(c"ov_comment", comment),
            function!(c"ov_open_callbacks", open),
            function!(c"ov_pcm_seek", seek),
            function!(c"ov_pcm_total", total),
            function!(c"ov_read", read),
            END,
        ];
        // Some systems don't load the first one with the second.
        Sys_LoadDependency(
            VORBIS.as_ptr().cast_mut(),
            &raw mut (*libraries).vorbis,
            vorbis.as_ptr(),
        ) && Sys_LoadDependency(
            VORBISFILE.as_ptr().cast_mut(),
            &raw mut (*libraries).vorbisfile,
            vorbisfile.as_ptr(),
        )
    }
}

/// Closes the libraries.
///
/// # Safety
///
/// Only the main thread may call this, while nothing mixes sounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn OGG_CloseLibrary() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let libraries = LIBRARIES.0.get();
        Sys_FreeLibrary(&raw mut (*libraries).vorbisfile);
        Sys_FreeLibrary(&raw mut (*libraries).vorbis);
    }
}

/// `ov_decode_t`: a file in memory that the library reads. It must stay where it is.
#[repr(C)]
#[derive(Debug)]
pub struct Source {
    file: *const u8,
    place: Place,
}

impl Source {
    /// # Safety
    ///
    /// The file must stay there while the library reads it.
    unsafe fn new(file: *const u8, size: i64) -> Self {
        Self {
            file,
            place: Place::start(size),
        }
    }
}

// The library calls these with a `Source` while it runs. They only access it through the
// pointer, and can't panic.

unsafe extern "C" fn read(
    out: *mut c_void,
    size: usize,
    count: usize,
    source: *mut c_void,
) -> usize {
    let source = source.cast::<Source>();
    // SAFETY: the library gives space for that many items. The bytes are in the file.
    unsafe {
        let mut place = (*source).place;
        let (bytes, count) = place.read(size, count);
        (*source).place = place;
        ptr::copy_nonoverlapping((*source).file.add(bytes.start), out.cast(), bytes.len());
        count
    }
}

unsafe extern "C" fn seek(source: *mut c_void, offset: i64, whence: c_int) -> c_int {
    let source = source.cast::<Source>();
    // These are the same everywhere.
    let origin = match whence {
        0 => Origin::Start,
        1 => Origin::Current,
        2 => Origin::End,
        _ => return -1,
    };
    // SAFETY: as above.
    unsafe {
        let mut place = (*source).place;
        let found = place.seek(offset, origin);
        (*source).place = place;
        if found { 0 } else { -1 }
    }
}

unsafe extern "C" fn close(_source: *mut c_void) -> c_int {
    0
}

unsafe extern "C" fn tell(source: *mut c_void) -> c_long {
    // SAFETY: as above.
    unsafe { (*source.cast::<Source>()).place.position() as c_long }
}

const CALLBACKS: Callbacks = Callbacks {
    read,
    seek,
    close,
    tell,
};

/// `ogg_stream_persfx_t`: the file of a sound that is decompressed while it is played.
#[repr(C)]
#[derive(Debug)]
pub struct StreamedSound {
    file: *mut u8,
    size: usize,
}

/// `ogg_stream_perchannel_t`: what a channel has decompressed.
#[repr(C)]
#[derive(Debug)]
pub struct StreamedChannel {
    vorbis: VorbisFile,
    source: Source,
    bitstream: c_int,
    window: Window,
}

/// An open file.
struct Vorbis {
    library: Library,
    file: *mut VorbisFile,
    bitstream: *mut c_int,
}

impl Vorbis {
    /// Writes up to `length` bytes of samples. Returns how many there were, or 0 at the end
    /// or if something is wrong.
    ///
    /// # Safety
    ///
    /// The file must be open, with space for that many bytes at `out`.
    unsafe fn read_to(&mut self, out: *mut u8, length: c_int) -> usize {
        let big_endian = cfg!(target_endian = "big").into();
        // SAFETY: the caller guarantees this.
        let count = unsafe {
            (self.library.read)(
                self.file,
                out.cast(),
                length,
                big_endian,
                ogg::WIDTH.into(),
                1,
                self.bitstream,
            )
        };
        usize::try_from(count).unwrap_or(0)
    }
}

impl Decoder for Vorbis {
    fn seek(&mut self, frame: i32) -> bool {
        // SAFETY: whoever makes this guarantees that the file is open.
        unsafe { (self.library.seek)(self.file, frame.into()) == 0 }
    }

    fn read(&mut self, out: &mut [u8]) -> usize {
        // SAFETY: as above.
        unsafe { self.read_to(out.as_mut_ptr(), out.len() as c_int) }
    }
}

/// Decompresses the samples that a channel needs next.
///
/// # Safety
///
/// `sfx` must be a loaded sound that `ch` plays, and there must be space for the samples.
/// Nothing else may use the channel at the same time.
unsafe extern "C" fn get_samples(
    ch: *mut Channel,
    sfx: *mut Sfx,
    firstsampleframe: c_int,
    numsampleframes: c_int,
    outsamplesfloat: *mut f32,
) {
    let Some(library) = library() else { return };
    // SAFETY: the caller guarantees this. The memory for the channel starts with zeros, so
    // the window is empty. The library doesn't know the window, except for the part that it
    // writes to, so the reference to it is the only one.
    unsafe {
        let mut stream = (*ch).fetcher_data.cast::<StreamedChannel>();
        if stream.is_null() {
            let sound = (*sfx).fetcher_data.cast::<StreamedSound>();
            let size = size_of::<StreamedChannel>();
            stream = engine::allocate(snd_mempool, size, c"snd_ogg.rs", line!()).cast();
            (&raw mut (*stream).source).write(Source::new((*sound).file, (*sound).size as i64));
            let source = (&raw mut (*stream).source).cast();
            let file = &raw mut (*stream).vorbis;
            if (library.open)(source, file, ptr::null(), 0, CALLBACKS) < 0 {
                // This never happens, because it worked before.
                engine::free(stream.cast(), c"snd_ogg.rs", line!());
                return;
            }
            (*ch).fetcher_data = stream.cast();
        }

        let channels = (*sfx).format.channels;
        let count = raw::length(numsampleframes) * usize::from(channels);
        let mut decoder = Vorbis {
            library,
            file: &raw mut (*stream).vorbis,
            bitstream: &raw mut (*stream).bitstream,
        };
        let out = raw::slice_mut(outsamplesfloat, count);
        (*stream)
            .window
            .fetch(&mut decoder, channels, firstsampleframe, out);
    }
}

/// Frees what a channel has decompressed.
///
/// # Safety
///
/// `ch` must have played a sound of this kind. Nothing else may use it at the same time.
unsafe extern "C" fn stop_channel(ch: *mut Channel) {
    // SAFETY: the caller guarantees this. The library doesn't use the file any more.
    unsafe {
        let stream = (*ch).fetcher_data.cast::<StreamedChannel>();
        if !stream.is_null() {
            if let Some(library) = library() {
                (library.clear)(&raw mut (*stream).vorbis);
            }
            engine::free(stream.cast(), c"snd_ogg.rs", line!());
        }
    }
}

/// Frees the file of a sound.
///
/// # Safety
///
/// `sfx` must be a sound of this kind that isn't played any more.
unsafe extern "C" fn free_sfx(sfx: *mut Sfx) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let sound = (*sfx).fetcher_data.cast::<StreamedSound>();
        engine::free((*sound).file.cast(), c"snd_ogg.rs", line!());
        engine::free(sound.cast(), c"snd_ogg.rs", line!());
    }
}

/// The functions for sounds that are decompressed while they are played.
static OGG_FETCHER: Fetcher = Fetcher {
    getsamplesfloat: Some(get_samples),
    stopchannel: Some(stop_channel),
    freesfx: Some(free_sfx),
};

/// Loads an Ogg file, unless the sound is already loaded. Returns whether it is. That is
/// always false without the libraries.
///
/// # Safety
///
/// `filename` must be a string and `sfx` a known sound, which nothing plays yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn OGG_LoadVorbisFile(filename: *const c_char, sfx: *mut Sfx) -> bool {
    let Some(library) = library() else {
        return false;
    };
    // SAFETY: the caller guarantees this. The file of the library and the source are only
    // used through pointers and stay where they are until it is cleared.
    unsafe {
        if !(*sfx).fetcher.is_null() {
            return true;
        }
        let mut size = 0;
        let data = FS_LoadFile(filename, snd_mempool, false, &mut size);
        if data.is_null() {
            return false;
        }
        if developer_loading.integer >= 2 {
            engine::Con_Printf(c"Loading Ogg Vorbis file \"%s\"\n".as_ptr(), filename);
        }

        let mut source = Source::new(data, size);
        let mut file = MaybeUninit::uninit();
        let file = file.as_mut_ptr();
        if (library.open)((&raw mut source).cast(), file, ptr::null(), 0, CALLBACKS) < 0 {
            engine::Con_Printf(
                c"error while opening Ogg Vorbis file \"%s\"\n".as_ptr(),
                filename,
            );
            engine::free(data.cast(), c"snd_ogg.rs", line!());
            return false;
        }
        let tags = load(library, file, filename, sfx, data, size);
        (library.clear)(file);
        // Otherwise the sound keeps the file.
        if (*sfx).fetcher != &raw const OGG_FETCHER {
            engine::free(data.cast(), c"snd_ogg.rs", line!());
        }
        let Some(tags) = tags else { return false };
        (*sfx).loopstart = tags.loop_start;
        (*sfx).total_length = tags.length;
        set_volume(&tags, filename, sfx);
    }
    true
}

/// Fills a sound with the contents of an open file, except for what the tags say, which this
/// returns. `None` if the sound can't be played.
///
/// # Safety
///
/// As for [`OGG_LoadVorbisFile`]. `data` is the whole file, which belongs to the sound
/// afterwards if that has [`OGG_FETCHER`].
unsafe fn load(
    library: Library,
    file: *mut VorbisFile,
    filename: *const c_char,
    sfx: *mut Sfx,
    data: *mut u8,
    size: i64,
) -> Option<Tags> {
    // SAFETY: the caller guarantees this, and the formats fit the arguments. The library has
    // information about each file that it could open.
    unsafe {
        let name = (&raw const (*sfx).name).cast::<c_char>();
        let info = (library.info)(file, -1);
        let (channels, rate) = ((*info).channels, (*info).rate);
        if !(1..=2).contains(&channels) {
            engine::Con_Printf(
                c"%s has an unsupported number of channels (%i)\n".as_ptr(),
                name,
                channels,
            );
            return None;
        }
        let format = Format {
            speed: rate as u32,
            width: ogg::WIDTH,
            channels: channels as u16,
        };
        (*sfx).format = format;
        // The library returns negative numbers for errors.
        let length = (library.total)(file, -1) as u32;
        (*sfx).total_length = length;

        let overhead = size_of::<StreamedChannel>();
        let is_long = || ogg::is_long(length, format.speed, snd_streaming_length.value, overhead);
        let streaming = snd_streaming.integer;
        if streaming != 0 && (streaming >= 2 || is_long()) {
            if developer_loading.integer >= 2 {
                engine::Con_Printf(
                    c"Ogg sound file \"%s\" will be streamed\n".as_ptr(),
                    filename,
                );
            }
            let bytes = size_of::<StreamedSound>();
            let sound: *mut StreamedSound =
                engine::allocate(snd_mempool, bytes, c"snd_ogg.rs", line!()).cast();
            let size = size as usize;
            sound.write(StreamedSound { file: data, size });
            (*sfx).memsize = (*sfx).memsize.wrapping_add(bytes).wrapping_add(size);
            (*sfx).fetcher_data = sound.cast();
            (*sfx).flags |= Sfx::STREAMED;
            (*sfx).fetcher = &raw const OGG_FETCHER;
        } else {
            let Some(bytes) = ogg::size(length, format.channels) else {
                engine::Con_Printf(c"%s is too long\n".as_ptr(), name);
                return None;
            };
            if developer_loading.integer >= 2 {
                engine::Con_Printf(c"Ogg sound file \"%s\" will be cached\n".as_ptr(), filename);
            }
            let bytes = bytes as usize;
            // Cleared. Null if there is nothing to store.
            let samples = engine::allocate(snd_mempool, bytes, c"snd_ogg.rs", line!());
            (*sfx).flags &= !Sfx::STREAMED;
            (*sfx).memsize = (*sfx).memsize.wrapping_add(bytes);
            (*sfx).fetcher_data = samples;
            (*sfx).fetcher = &raw const wav_fetcher;
            let mut bitstream = 0;
            let mut vorbis = Vorbis {
                library,
                file,
                bitstream: &raw mut bitstream,
            };
            let mut done = 0;
            loop {
                let out = samples.cast::<u8>().wrapping_add(done);
                // This is negative for more than 2 GB, which the library refuses.
                match vorbis.read_to(out, (bytes - done) as c_int) {
                    0 => break,
                    count => done = bytes.min(done + count),
                }
            }
        }

        let comment = (library.comment)(file, -1);
        if comment.is_null() {
            return Some(Tags::none(length));
        }
        Some(Tags::read(length, |tag: &CStr| {
            let text = (library.query)(comment, tag.as_ptr(), 0);
            (!text.is_null()).then(|| engine::atof(text))
        }))
    }
}

/// Sets how loud the sound is played, if its tags say something about that.
///
/// # Safety
///
/// `filename` must be a string and `sfx` a known sound.
unsafe fn set_volume(tags: &Tags, filename: *const c_char, sfx: *mut Sfx) {
    let Some(volume) = tags.volume() else { return };
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        (*sfx).volume_mult = volume.factor;
        (*sfx).volume_peak = volume.peak;
        if developer_loading.integer >= 2 {
            let message = if volume.has_peak {
                c"Ogg sound file \"%s\" uses ReplayGain (gain %f, peak %f)\n"
            } else {
                c"Ogg sound file \"%s\" uses ReplayGain (gain %f, peak not defined and assumed to be %f)\n"
            };
            let (factor, peak) = (f64::from(volume.factor), f64::from(volume.peak));
            engine::Con_Printf(message.as_ptr(), filename, factor, peak);
        }
    }
}
