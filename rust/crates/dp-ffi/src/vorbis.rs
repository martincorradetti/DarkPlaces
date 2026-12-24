//! What `snd_ogg.c` and `cap_ogg.c` share: loading libraries, and the structures of `libogg`
//! and `libvorbis`, as the engine declares them. Most of the fields are only here because it
//! has to know how large they are.

use core::ffi::{c_char, c_float, c_int, c_long, c_uchar, c_void};
use core::ptr;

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

/// `dllfunction_t`: a function to look for in a library, and where to store it.
#[repr(C)]
pub(crate) struct LibraryFunction {
    pub(crate) name: *const c_char,
    pub(crate) place: *mut *mut c_void,
}

impl LibraryFunction {
    /// The end of a list.
    pub(crate) const END: Self = Self {
        name: ptr::null(),
        place: ptr::null_mut(),
    };
}

unsafe extern "C" {
    /// Loads a library, which can have several names. Both lists end with null. Returns
    /// whether it was found and has all of the functions. If not, they are set to null.
    pub(crate) fn Sys_LoadDependency(
        names: *mut *const c_char,
        handle: *mut *mut c_void,
        functions: *const LibraryFunction,
    ) -> bool;
    /// Closes a library, unless that is null, and sets it to null.
    pub(crate) fn Sys_FreeLibrary(handle: *mut *mut c_void);
}

/// The names of `libvorbis`, and a null pointer.
pub(crate) const VORBIS: &[*const c_char] = if cfg!(windows) {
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
