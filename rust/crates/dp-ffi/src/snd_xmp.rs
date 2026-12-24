//! Replaces `snd_xmp.c`; declared in `snd_xmp.h`. Only the client has it.
//!
//! Plays music modules with `libxmp`, which is loaded when the engine starts. The file is
//! kept, and each channel renders it while it is played.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use core::mem::MaybeUninit;
use core::ptr;

use dp_audio::module::{Player, Window, rate};

use crate::library::{Sys_FreeLibrary, load, symbols};
use crate::sound::{Channel, FS_LoadFile, Fetcher, Format, Sfx, developer_loading, snd_mempool};
use crate::{engine, raw};

const FILE: &CStr = c"snd_xmp.rs";

/// The oldest version of the library that has all of the functions: 4.2.0.
const OLDEST: c_uint = 0x04_02_00;

// Formats: `XMP_FORMAT_8BIT`, `XMP_FORMAT_UNSIGNED` and `XMP_FORMAT_MONO`.
const BYTES: c_int = 1 << 0;
const UNSIGNED: c_int = 1 << 1;
const MONO: c_int = 1 << 2;

/// `XMP_PLAYER_MIX`: how far left and right are from each other, in percent.
const SEPARATION: c_int = 1;
/// `XMP_PLAYER_INTERP`
const INTERPOLATION: c_int = 2;
/// `XMP_INTERP_SPLINE`
const SPLINE: c_int = 2;

/// `xmp_context`: a player, which belongs to the library.
type Context = *mut c_void;

/// The start of `xmp_module`, which belongs to the library.
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct Module {
    pub name: [c_char; 64],
    pub kind: [c_char; 64],
    pub patterns: c_int,
    pub tracks: c_int,
    /// Tracks per pattern.
    pub channels: c_int,
    pub instruments: c_int,
    pub samples: c_int,
    pub speed: c_int,
    pub beats_per_minute: c_int,
    /// In patterns.
    pub length: c_int,
    /// Where to go on after the end.
    pub restart: c_int,
    pub volume: c_int,
}

/// `xmp_module_info`
#[repr(C)]
#[derive(Debug)]
#[allow(missing_docs)]
pub struct ModuleInfo {
    pub md5: [u8; 16],
    pub volume_scale: c_int,
    pub module: *mut Module,
    pub comment: *mut c_char,
    pub sequence_count: c_int,
    pub sequences: *mut c_void,
}

symbols! {
    xmp {
        version: c"xmp_version", (data *const c_char);
        version_number: c"xmp_vercode", (data c_uint);
        create: c"xmp_create_context", (fn() -> Context);
        free: c"xmp_free_context", (fn(Context));
        load: c"xmp_load_module_from_memory", (fn(Context, *mut c_void, c_long) -> c_int);
        release: c"xmp_release_module", (fn(Context));
        info: c"xmp_get_module_info", (fn(Context, *mut ModuleInfo));
        start: c"xmp_start_player", (fn(Context, c_int, c_int) -> c_int);
        // The engine never needed those with a line, but the library must have them.
        _play_frame: c"xmp_play_frame", (fn(Context) -> c_int);
        play: c"xmp_play_buffer", (fn(Context, *mut c_void, c_int, c_int) -> c_int);
        _frame_info: c"xmp_get_frame_info", (fn(Context, *mut c_void));
        end: c"xmp_end_player", (fn(Context));
        _get: c"xmp_get_player", (fn(Context, c_int) -> c_int);
        set: c"xmp_set_player", (fn(Context, c_int, c_int) -> c_int);
    }
}

struct Libraries {
    xmp: *mut c_void,
    symbols: Loaded,
}

struct Global(UnsafeCell<Libraries>);

// SAFETY: the main thread changes this when the engine starts and ends, while no sounds are
// played. Otherwise it is only read.
unsafe impl Sync for Global {}

static LIBRARY: Global = Global(UnsafeCell::new(Libraries {
    xmp: ptr::null_mut(),
    symbols: Loaded::NONE,
}));

/// `None` if the library isn't loaded.
fn library() -> Option<Library> {
    // SAFETY: nothing changes this at the same time, see `Global`.
    let library = unsafe { &*LIBRARY.0.get() };
    if library.xmp.is_null() {
        return None;
    }
    Library::new(&library.symbols)
}

/// The names of the library, and a null pointer.
const NAMES: &[*const c_char] = if cfg!(windows) {
    &[
        c"libxmp-4.dll".as_ptr(),
        c"libxmp.dll".as_ptr(),
        ptr::null(),
    ]
} else if cfg!(target_os = "macos") {
    &[
        c"libxmp.4.dylib".as_ptr(),
        c"libxmp.dylib".as_ptr(),
        ptr::null(),
    ]
} else {
    &[c"libxmp.so.4".as_ptr(), c"libxmp.so".as_ptr(), ptr::null()]
};

unsafe extern "C" {
    // What the engine mixes, or 0 if there is no sound.
    fn S_GetSoundRate() -> c_int;
    fn S_GetSoundChannels() -> c_int;
    fn S_GetSoundWidth() -> c_int;
}

/// Whether the user doesn't want the library.
fn is_unwanted() -> bool {
    // SAFETY: a string.
    unsafe { engine::Sys_CheckParm(c"-noxmp".as_ptr()) != 0 }
}

/// Loads the library, unless it is loaded or the user doesn't want it (`-noxmp`). Returns
/// whether it is loaded.
///
/// # Safety
///
/// Only the main thread may call this, while nothing mixes sounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XMP_OpenLibrary() -> bool {
    // SAFETY: the caller guarantees that nothing else uses the library. The names end with
    // null, and the formats fit the arguments.
    unsafe {
        let place = LIBRARY.0.get();
        let handle = &raw mut (*place).xmp;
        if !(*handle).is_null() {
            return true;
        }
        if is_unwanted() || !load(NAMES, handle, Loaded::xmp(&raw mut (*place).symbols)) {
            return false;
        }
        let Some(library) = library() else {
            return false;
        };
        let (name, number) = (library.version.read(), library.version_number.read());
        if number < OLDEST {
            let format = c"Found incompatible XMP library version %s, not loading. (4.2.0 or higher required)\n";
            engine::Con_Printf(format.as_ptr(), name);
            Sys_FreeLibrary(handle);
            return false;
        }
        if developer_loading.integer >= 1 {
            let format = c"XMP library loaded, version %s (0x0%x)\n";
            engine::Con_Printf(format.as_ptr(), name, number);
        }
        true
    }
}

/// Closes the library.
///
/// # Safety
///
/// Only the main thread may call this, while nothing mixes sounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XMP_CloseLibrary() {
    // SAFETY: the caller guarantees this.
    unsafe { Sys_FreeLibrary(&raw mut (*LIBRARY.0.get()).xmp) };
}

/// `xmp_stream_persfx_t`: what a sound has.
#[repr(C)]
#[derive(Debug)]
pub struct ModuleSound {
    file: *mut u8,
    size: usize,
}

/// `xmp_stream_perchannel_t`: what a channel has that plays such a sound.
#[repr(C)]
#[derive(Debug)]
pub struct ModuleChannel {
    context: Context,
    unused: c_int,
    window: Window,
}

/// A module that is played.
struct Xmp {
    library: Library,
    context: Context,
}

impl Player for Xmp {
    fn render(&mut self, out: &mut [u8]) -> bool {
        // SAFETY: whoever makes this guarantees that the module is played. There is so much
        // space.
        unsafe {
            (self.library.play)(self.context, out.as_mut_ptr().cast(), out.len() as c_int, 0) == 0
        }
    }
}

/// Starts to play a file. Returns null if that doesn't work.
///
/// # Safety
///
/// The file must exist.
unsafe fn start(library: &Library, sound: &ModuleSound, format: Format) -> Context {
    // SAFETY: the caller guarantees this. The library doesn't change the file.
    unsafe {
        let context = (library.create)();
        if context.is_null() {
            return context;
        }
        if (library.load)(context, sound.file.cast(), sound.size as c_long) < 0 {
            (library.free)(context);
            return ptr::null_mut();
        }
        let mut flags = 0;
        if format.width == 1 {
            flags |= BYTES | UNSIGNED;
        }
        if format.channels == 1 {
            flags |= MONO;
        }
        let set = |what, value| (library.set)(context, what, value) == 0;
        let started = (library.start)(context, format.speed as c_int, flags) >= 0;
        if !started || (format.channels == 2 && !set(SEPARATION, 50)) || !set(INTERPOLATION, SPLINE)
        {
            if started {
                (library.end)(context);
            }
            (library.release)(context);
            (library.free)(context);
            return ptr::null_mut();
        }
        // Begins with a whole frame.
        (library.play)(context, ptr::null_mut(), 0, 0);
        context
    }
}

/// Renders the samples that a channel needs next.
///
/// # Safety
///
/// `sfx` must be a loaded module that `ch` plays, and there must be space for the samples.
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
    // the window is empty.
    unsafe {
        let format = (*sfx).format;
        let mut stream = (*ch).fetcher_data.cast::<ModuleChannel>();
        if stream.is_null() {
            let sound = &*(*sfx).fetcher_data.cast::<ModuleSound>();
            let context = start(&library, sound, format);
            if context.is_null() {
                return;
            }
            let size = size_of::<ModuleChannel>();
            stream = engine::allocate(snd_mempool, size, FILE, line!()).cast();
            (*stream).context = context;
            (*ch).fetcher_data = stream.cast();
        }

        let count = raw::length(numsampleframes) * usize::from(format.channels);
        let out = raw::slice_mut(outsamplesfloat, count);
        let mut player = Xmp {
            library,
            context: (*stream).context,
        };
        let (width, channels) = (format.width, format.channels);
        (*stream)
            .window
            .fetch(&mut player, width, channels, firstsampleframe, out);
    }
}

/// Frees what a channel has rendered.
///
/// # Safety
///
/// `ch` must have played a sound of this kind. Nothing else may use it at the same time.
unsafe extern "C" fn stop_channel(ch: *mut Channel) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let stream = (*ch).fetcher_data.cast::<ModuleChannel>();
        if !stream.is_null() {
            if let Some(library) = library() {
                let context = (*stream).context;
                (library.end)(context);
                (library.release)(context);
                (library.free)(context);
            }
            engine::free(stream.cast(), FILE, line!());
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
        let sound = (*sfx).fetcher_data.cast::<ModuleSound>();
        engine::free((*sound).file.cast(), FILE, line!());
        engine::free(sound.cast(), FILE, line!());
    }
}

static XMP_FETCHER: Fetcher = Fetcher {
    getsamplesfloat: Some(get_samples),
    stopchannel: Some(stop_channel),
    freesfx: Some(free_sfx),
};

/// Loads a module, unless the sound is already loaded. Returns whether it is. That is always
/// false without the library.
///
/// # Safety
///
/// `filename` must be a string and `sfx` a known sound, which nothing plays yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn XMP_LoadModFile(filename: *const c_char, sfx: *mut Sfx) -> bool {
    let Some(library) = library() else {
        return false;
    };
    if is_unwanted() {
        return false;
    }
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        if !(*sfx).fetcher.is_null() {
            return true;
        }
        let mut size = 0;
        let data = FS_LoadFile(filename, snd_mempool, false, &mut size);
        if data.is_null() {
            return false;
        }
        let context = (library.create)();
        if context.is_null() {
            let format =
                c"error creating a libxmp file context; while trying to load file \"%s\"\n";
            engine::Con_Printf(format.as_ptr(), filename);
            engine::free(data.cast(), FILE, line!());
            return false;
        }
        let messages = developer_loading.integer;
        if messages >= 2 {
            engine::Con_Printf(c"Loading Module file (libxmp) \"%s\"\n".as_ptr(), filename);
        }
        if (library.load)(context, data.cast(), size as c_long) < 0 {
            let format = c"error while trying to load xmp module \"%s\"\n";
            engine::Con_Printf(format.as_ptr(), filename);
            (library.free)(context);
            engine::free(data.cast(), FILE, line!());
            return false;
        }
        if messages >= 2 {
            engine::Con_Printf(c"\"%s\" will be streamed\n".as_ptr(), filename);
        }

        let bytes = size_of::<ModuleSound>();
        let size = size as usize;
        let sound: *mut ModuleSound = engine::allocate(snd_mempool, bytes, FILE, line!()).cast();
        sound.write(ModuleSound { file: data, size });
        (*sfx).memsize = (*sfx).memsize.wrapping_add(bytes).wrapping_add(size);
        (*sfx).format = Format {
            speed: rate(S_GetSoundRate() as u32),
            width: S_GetSoundWidth() as u16,
            channels: S_GetSoundChannels() as u16,
        };
        (*sfx).flags |= Sfx::STREAMED;
        // Modules repeat themselves. This is long enough for 6 hours.
        (*sfx).total_length = 1 << 30;
        (*sfx).loopstart = 1 << 30;
        (*sfx).fetcher_data = sound.cast();
        (*sfx).fetcher = &raw const XMP_FETCHER;
        (*sfx).volume_peak = 0.0;

        let mut info = MaybeUninit::uninit();
        (library.info)(context, info.as_mut_ptr());
        let info: ModuleInfo = info.assume_init();
        if messages >= 1 {
            describe(&*info.module, messages);
        }
        (library.free)(context);
        true
    }
}

/// Prints what the library knows about a module.
fn describe(module: &Module, messages: c_int) {
    let (name, kind) = (module.name.as_ptr(), module.kind.as_ptr());
    if messages == 1 {
        let format = c"Decoding module (libxmp) \"%s\" (%s)\n";
        // SAFETY: both are strings.
        unsafe { engine::Con_Printf(format.as_ptr(), name, kind) };
        return;
    }
    let format = c"Decoding module (libxmp):
    Module name  : %s
    Module type  : %s
    Module length: %i patterns
    Patterns     : %i
    Instruments  : %i
    Samples      : %i
    Channels     : %i
    Initial Speed: %i
    Initial BPM  : %i
    Restart Pos. : %i
    Global Volume: %i
";
    // SAFETY: the format fits the arguments.
    unsafe {
        engine::Con_Printf(
            format.as_ptr(),
            name,
            kind,
            module.length,
            module.patterns,
            module.instruments,
            module.samples,
            module.channels,
            module.speed,
            module.beats_per_minute,
            module.restart,
            module.volume,
        );
    }
}
