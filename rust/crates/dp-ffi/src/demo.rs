//! Demo files, for the modules that record them.

use core::ffi::{CStr, c_char, c_int, c_void};

use dp_net::demo;

use crate::engine;
use crate::message::Message;
use crate::raw;

unsafe extern "C" {
    /// Creates a file in the directory of the player. Returns null if that doesn't work.
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;
    fn FS_Printf(file: *mut c_void, format: *const c_char, ...) -> c_int;
    /// Returns how much was written.
    pub(crate) fn FS_Write(file: *mut c_void, data: *const c_void, size: usize) -> i64;
    /// Adds an extension to a name that has none.
    fn FS_DefaultExtension(path: *mut c_char, extension: *const c_char, size: usize);
    /// Deletes the file when it is closed.
    pub(crate) fn FS_RemoveOnClose(file: *mut c_void);
    pub(crate) fn FS_Close(file: *mut c_void) -> c_int;
}

/// Copies the name of a demo, and adds the extension if it has none. `caller` is for the
/// warning if the name is too long.
///
/// # Safety
///
/// `name` must be a C string.
pub(crate) unsafe fn file_name<const SIZE: usize>(
    name: *const c_char,
    caller: &'static CStr,
) -> [c_char; SIZE] {
    let mut path = [0; SIZE];
    // SAFETY: the caller guarantees this, and the path has this size.
    unsafe {
        engine::dp__strlcpy(path.as_mut_ptr(), name, SIZE, caller.as_ptr(), line!());
        FS_DefaultExtension(path.as_mut_ptr(), c".dem".as_ptr(), SIZE);
    }
    path
}

/// Creates a file. Returns null if that doesn't work.
///
/// # Safety
///
/// `path` must be a C string.
pub(crate) unsafe fn open(path: *const c_char) -> *mut c_void {
    // SAFETY: the caller guarantees this.
    unsafe { FS_OpenRealFile(path, c"wb".as_ptr(), false) }
}

/// Creates a demo. Returns null and prints a message if that doesn't work.
///
/// # Safety
///
/// `path` must be a C string.
pub(crate) unsafe fn create(path: *const c_char) -> *mut c_void {
    // SAFETY: the caller guarantees this.
    let file = unsafe { open(path) };
    if file.is_null() {
        // SAFETY: a C string.
        unsafe { engine::Con_Print(c"^1ERROR: couldn't open.\n".as_ptr()) };
    }
    file
}

/// Writes the first line, with the number of the music, or -1.
///
/// # Safety
///
/// The file must be open.
pub(crate) unsafe fn write_track(file: *mut c_void, track: c_int) {
    // SAFETY: the caller guarantees this, and the format fits the argument.
    unsafe { FS_Printf(file, c"%i\n".as_ptr(), track) };
}

/// Writes a message.
///
/// # Safety
///
/// The file must be open.
pub(crate) unsafe fn write(file: *mut c_void, data: &[u8], from_client: bool, angles: [f32; 3]) {
    let header = demo::header(data.len() as i32, from_client, angles);
    // SAFETY: the caller guarantees this, and both have these sizes.
    unsafe {
        FS_Write(file, header.as_ptr().cast(), header.len());
        FS_Write(file, data.as_ptr().cast(), data.len());
    }
}

/// The bytes of a message.
///
/// # Safety
///
/// It must be complete, and nothing may change it while this is in use.
pub(crate) unsafe fn bytes<'a>(message: *const Message) -> &'a [u8] {
    // SAFETY: the caller guarantees this.
    unsafe { raw::slice((*message).data, raw::length((*message).size)) }
}
