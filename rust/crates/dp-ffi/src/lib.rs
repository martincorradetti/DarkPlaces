//! C entry points for the engine modules that have been migrated to Rust.
//!
//! This is the only crate in the workspace that contains `unsafe` engine code.
//! Each module exports the symbols of one C file with their original names and
//! signatures, turns raw pointers into slices, and calls a safe crate.

#[cfg(feature = "bih")]
pub mod bih;
#[cfg(feature = "com_crc16")]
pub mod com_crc16;
#[cfg(feature = "curves")]
pub mod curves;
#[cfg(feature = "mdfour")]
pub mod mdfour;
#[cfg(feature = "polygon")]
pub mod polygon;
#[cfg(feature = "svbsp")]
pub mod svbsp;

#[allow(dead_code, reason = "which ones are used depends on the features")]
mod raw {
    use core::ffi::c_int;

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

    /// A C `int` length, with negative values read as zero.
    pub fn length(len: c_int) -> usize {
        usize::try_from(len).unwrap_or(0)
    }
}
