//! C entry points for the engine modules that have been migrated to Rust.
//!
//! This is the only crate in the workspace that contains `unsafe` engine code.
//! Each module exports the symbols of one C file with their original names and
//! signatures, turns raw pointers into slices, and calls a safe crate.

#[cfg(feature = "bih")]
pub mod bih;
#[cfg(feature = "com_crc16")]
pub mod com_crc16;
#[cfg(feature = "com_ents")]
pub mod com_ents;
#[cfg(feature = "com_ents4")]
pub mod com_ents4;
#[cfg(feature = "com_infostring")]
pub mod com_infostring;
#[cfg(feature = "com_msg")]
pub mod com_msg;
#[cfg(feature = "curves")]
pub mod curves;
#[cfg(feature = "filematch")]
pub mod filematch;
#[cfg(feature = "fractalnoise")]
pub mod fractalnoise;
#[cfg(feature = "hmac")]
pub mod hmac;
#[cfg(feature = "mathlib")]
pub mod mathlib;
#[cfg(feature = "matrixlib")]
pub mod matrixlib;
#[cfg(feature = "mdfour")]
pub mod mdfour;
#[cfg(feature = "polygon")]
pub mod polygon;
#[cfg(feature = "svbsp")]
pub mod svbsp;

/// Functions of the C code that the replacements call.
#[allow(dead_code, reason = "which ones are used depends on the features")]
mod engine {
    use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
    use core::ptr;

    /// The start of `cvar_t`, a setting. C code changes it when the user does.
    #[repr(C)]
    pub struct Setting {
        flags: c_uint,
        texts: [*const c_char; 3],
        /// The value as a whole number.
        pub integer: c_int,
    }

    unsafe extern "C" {
        /// Allocates cleared memory from a pool, or changes the size of `data` if
        /// that isn't null. The last two are where the call is, for messages.
        fn _Mem_Alloc(
            pool: *mut c_void,
            data: *mut c_void,
            size: usize,
            alignment: usize,
            file: *const c_char,
            line: c_int,
        ) -> *mut c_void;
        /// Frees memory from [`_Mem_Alloc`].
        fn _Mem_Free(data: *mut c_void, file: *const c_char, line: c_int);
        /// The memory pool for everything without one of its own.
        pub static zonemempool: *mut c_void;
        /// Makes room at the end of a message (`sizebuf_t`) and returns where it is.
        /// If there is none, either starts the message again, or abandons the
        /// frame with `longjmp` and doesn't return.
        pub fn SZ_GetSpace(message: *mut c_void, length: c_int) -> *mut u8;
        /// Appends bytes to a message, in the same way.
        pub fn SZ_Write(message: *mut c_void, data: *const u8, length: c_int);
        /// Prints to the console, in the manner of `printf`.
        pub fn Con_Printf(format: *const c_char, ...);
        /// Reads the number at the start of a string, in the C library's way, or
        /// gives 0.
        pub fn atof(text: *const c_char) -> f64;
        /// The next number of the C library's random sequence, from 0 to
        /// [`RAND_MAX`].
        pub fn rand() -> c_int;
        /// How much to print about the entities that are sent.
        pub static developer_networkentities: Setting;
    }

    /// Allocates cleared memory for any type. The last two are where the call is,
    /// for messages.
    ///
    /// # Safety
    ///
    /// `pool` must be a memory pool of the engine.
    pub unsafe fn allocate(
        pool: *mut c_void,
        size: usize,
        file: &'static CStr,
        line: u32,
    ) -> *mut c_void {
        // SAFETY: the caller guarantees the pool.
        unsafe {
            _Mem_Alloc(
                pool,
                ptr::null_mut(),
                size,
                16,
                file.as_ptr(),
                line as c_int,
            )
        }
    }

    /// Frees memory from [`allocate`].
    ///
    /// # Safety
    ///
    /// `data` must come from there, and not be used afterwards.
    pub unsafe fn free(data: *mut c_void, file: &'static CStr, line: u32) {
        // SAFETY: the caller guarantees this.
        unsafe { _Mem_Free(data, file.as_ptr(), line as c_int) };
    }

    /// The largest number that [`rand`] returns.
    pub const RAND_MAX: u32 = if cfg!(windows) { 0x7fff } else { 0x7fff_ffff };

    /// The most text that is handled in one piece, including a terminator.
    pub const MAX_INPUTLINE: c_int = 16384;
}

#[allow(dead_code, reason = "which ones are used depends on the features")]
mod raw {
    use core::ffi::{CStr, c_char, c_int};

    /// Borrows `len` values from C. A null pointer or zero length gives an empty
    /// slice, which C callers may pass but [`core::slice::from_raw_parts`]
    /// doesn't accept.
    ///
    /// # Safety
    ///
    /// Unless `data` is null, it must be readable for `len` values, and nothing
    /// may write to them while the slice is alive.
    pub unsafe fn slice<'a, T>(data: *const T, len: usize) -> &'a [T] {
        if data.is_null() || len == 0 {
            return &[];
        }
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { core::slice::from_raw_parts(data, len) }
    }

    /// Like [`slice`], but writable.
    ///
    /// # Safety
    ///
    /// Unless `data` is null, it must be readable and writable for `len` values,
    /// and nothing else may use them while the slice is alive.
    pub unsafe fn slice_mut<'a, T>(data: *mut T, len: usize) -> &'a mut [T] {
        if data.is_null() || len == 0 {
            return &mut [];
        }
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { core::slice::from_raw_parts_mut(data, len) }
    }

    /// Borrows a C string without its terminator. A null pointer gives an empty
    /// one.
    ///
    /// # Safety
    ///
    /// Unless `text` is null, it must be terminated, and nothing may write to it
    /// while the slice is alive.
    pub unsafe fn text<'a>(text: *const c_char) -> &'a [u8] {
        if text.is_null() {
            return &[];
        }
        // SAFETY: not null, and the caller guarantees the rest.
        unsafe { CStr::from_ptr(text) }.to_bytes()
    }

    /// A C `int` length, with negative values read as zero.
    pub fn length(len: c_int) -> usize {
        usize::try_from(len).unwrap_or(0)
    }
}
