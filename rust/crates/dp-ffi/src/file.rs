//! Files that the engine finds in the game's directories and archives.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};
use core::slice;

use crate::{engine, raw};

unsafe extern "C" {
    /// The memory pool for what is only needed for a short time.
    pub static mut tempmempool: *mut c_void;
    /// Loads a file, followed by a zero byte. Prints a message if there is none and
    /// `quiet` isn't set. The size isn't always set if this returns null.
    fn FS_LoadFile(path: *const c_char, pool: *mut c_void, quiet: bool, size: *mut i64) -> *mut u8;
    /// Opens a file for reading. Prints a message if there is none and `quiet` isn't
    /// set.
    fn FS_OpenVirtualFile(path: *const c_char, quiet: bool) -> *mut c_void;
    fn FS_Close(file: *mut c_void) -> c_int;
    /// Returns how much was read.
    fn FS_Read(file: *mut c_void, buffer: *mut c_void, size: usize) -> i64;
    /// Goes to a position, as `fseek` does. Returns -1 if it is not in the file.
    fn FS_Seek(file: *mut c_void, offset: i64, whence: c_int) -> c_int;
    /// Reads a byte, or returns -1.
    fn FS_Getc(file: *mut c_void) -> c_int;
    /// Puts a byte back, which is the next one to read then.
    fn FS_UnGetc(file: *mut c_void, byte: u8) -> c_int;
    fn FS_FileSize(file: *mut c_void) -> i64;
    /// Finds files, or returns null if there are none.
    fn FS_Search(
        pattern: *const c_char,
        ignore_case: c_int,
        quiet: c_int,
        archive: *const c_char,
    ) -> *mut Found;
    #[allow(dead_code, reason = "which ones are used depends on the features")]
    fn FS_FreeSearch(search: *mut Found);
}

/// For positions that count from the start of a file.
const SEEK_SET: c_int = 0;

/// The contents of a file.
pub struct Contents {
    data: *mut u8,
    size: usize,
}

#[allow(dead_code, reason = "which ones are used depends on the features")]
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

/// `fssearch_t`
#[repr(C)]
struct Found {
    count: c_int,
    names: *mut *mut c_char,
    buffer: *mut c_char,
}

/// The files that match a pattern.
#[allow(dead_code, reason = "which ones are used depends on the features")]
pub struct Search(NonNull<Found>);

#[allow(dead_code, reason = "which ones are used depends on the features")]
impl Search {
    /// Finds the files. Upper and lower case letters are the same.
    ///
    /// # Safety
    ///
    /// `pattern` must be a C string.
    pub unsafe fn new(pattern: *const c_char, quiet: bool) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        NonNull::new(unsafe { FS_Search(pattern, 1, quiet.into(), ptr::null()) }).map(Self)
    }

    /// Their names, sorted.
    pub fn names(&self) -> impl Iterator<Item = &CStr> {
        // SAFETY: there are this many C strings, which nothing changes.
        unsafe {
            let found = self.0.as_ref();
            let names = raw::slice(found.names, raw::length(found.count));
            names.iter().map(|&name| CStr::from_ptr(name))
        }
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        // SAFETY: it isn't used again.
        unsafe { FS_FreeSearch(self.0.as_ptr()) };
    }
}

/// An open file.
#[derive(Debug)]
pub struct OpenFile(NonNull<c_void>);

#[allow(dead_code, reason = "which ones are used depends on the features")]
impl OpenFile {
    /// Opens a file for reading, or prints a message if there is none.
    ///
    /// # Safety
    ///
    /// `path` must be a C string.
    pub unsafe fn open(path: *const c_char) -> Option<Self> {
        // SAFETY: the caller guarantees this.
        NonNull::new(unsafe { FS_OpenVirtualFile(path, false) }).map(Self)
    }

    /// Reads the next byte.
    pub fn byte(&mut self) -> Option<u8> {
        // SAFETY: the file is open.
        u8::try_from(unsafe { FS_Getc(self.0.as_ptr()) }).ok()
    }

    /// Puts a byte back after reading one, which is the next one to read then.
    pub fn put_back(&mut self, byte: u8) {
        // SAFETY: the file is open.
        unsafe { FS_UnGetc(self.0.as_ptr(), byte) };
    }

    /// Goes to a position. Returns whether that is possible.
    pub fn seek(&mut self, position: i64) -> bool {
        // SAFETY: the file is open.
        unsafe { FS_Seek(self.0.as_ptr(), position, SEEK_SET) == 0 }
    }

    /// Fills a buffer from the file, or the start of it. Returns how much there was.
    pub fn read(&mut self, buffer: &mut [u8]) -> usize {
        // SAFETY: the file is open, and the buffer has this size.
        let read = unsafe { FS_Read(self.0.as_ptr(), buffer.as_mut_ptr().cast(), buffer.len()) };
        usize::try_from(read).map_or(0, |read| read.min(buffer.len()))
    }

    /// Fills a buffer from the file. Returns whether there was enough.
    pub fn read_exact(&mut self, buffer: &mut [u8]) -> bool {
        self.read(buffer) == buffer.len()
    }

    /// The size of the whole file.
    pub fn size(&self) -> i64 {
        // SAFETY: the file is open.
        unsafe { FS_FileSize(self.0.as_ptr()) }
    }
}

impl Drop for OpenFile {
    fn drop(&mut self) {
        // SAFETY: the file is open, and not used again.
        unsafe { FS_Close(self.0.as_ptr()) };
    }
}
