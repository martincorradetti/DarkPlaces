//! `sizebuf_t`, a network message, for all modules that write or read one.

use core::ffi::c_int;

use crate::engine;

/// `sizebuf_t`
#[repr(C)]
#[derive(Debug)]
pub struct Message {
    /// Whether it starts again when it is full. Otherwise that is a serious error.
    pub may_overflow: bool,
    /// Whether that has happened.
    pub overflowed: bool,
    /// Where its bytes are.
    pub data: *mut u8,
    /// How many there is space for.
    pub capacity: c_int,
    /// How many are used.
    pub size: c_int,
    /// Where the next one is read.
    pub position: c_int,
    /// Whether more was read than there is.
    pub bad_read: bool,
}

impl Message {
    /// Appends bytes.
    ///
    /// # Safety
    ///
    /// `message` must be complete and not in use elsewhere. This may leave with
    /// `longjmp`.
    #[allow(dead_code, reason = "depends on the features")]
    pub(crate) unsafe fn append(message: *mut Self, bytes: &[u8]) {
        // SAFETY: the caller guarantees this, and the length is right.
        unsafe { engine::SZ_Write(message.cast(), bytes.as_ptr(), bytes.len() as c_int) };
    }
}
