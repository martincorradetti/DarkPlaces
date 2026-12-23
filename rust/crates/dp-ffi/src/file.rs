//! Files that the engine finds in the game's directories and archives.

use core::ffi::{c_char, c_void};
use core::slice;

use crate::engine;

unsafe extern "C" {
    /// The memory pool for what is only needed for a short time.
    static tempmempool: *mut c_void;
    /// Loads a file, followed by a zero byte. Prints a message if there is none and
    /// `quiet` isn't set. The size isn't always set if this returns null.
    fn FS_LoadFile(path: *const c_char, pool: *mut c_void, quiet: bool, size: *mut i64) -> *mut u8;
}

/// The contents of a file.
pub struct Contents {
    data: *mut u8,
    size: usize,
}

impl Contents {
    /// Loads a file, or prints a message if there is none.
    ///
    /// # Safety
    ///
    /// `path` must be a C string.
    pub unsafe fn load(path: *const c_char) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        unsafe { Self::load_with(path, false) }
    }

    /// Loads a file that doesn't have to exist.
    ///
    /// # Safety
    ///
    /// `path` must be a C string.
    pub unsafe fn load_quietly(path: *const c_char) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        unsafe { Self::load_with(path, true) }
    }

    unsafe fn load_with(path: *const c_char, quiet: bool) -> Option<Self> {
        let mut size = 0;
        // SAFETY: the caller guarantees the path, and the rest is right.
        let data = unsafe { FS_LoadFile(path, tempmempool, quiet, &mut size) };
        (!data.is_null()).then(|| Self {
            data,
            size: usize::try_from(size).unwrap_or(0),
        })
    }

    /// The bytes of the file.
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the engine returned this many, and nothing else knows of them.
        unsafe { slice::from_raw_parts(self.data, self.size) }
    }
}

impl Drop for Contents {
    fn drop(&mut self) {
        // SAFETY: allocated by the engine, and not used again.
        unsafe { engine::free(self.data.cast(), c"file.rs", line!()) };
    }
}
