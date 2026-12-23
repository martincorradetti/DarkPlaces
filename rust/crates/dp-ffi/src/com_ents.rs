//! Replaces `com_ents.c`; declared in `protocol.h`.

use core::ffi::{c_int, c_void};
use core::ptr;

use dp_net::history::{Frame, History};

use crate::engine;

/// `entityframe_database_t`: the history, and space to work on two frames.
///
/// Callers fetch frames into the same allocation, so no function here borrows
/// more than the part it uses.
#[repr(C)]
pub struct Database {
    history: History,
    delta_frame: Frame,
    frame_data: Frame,
}

/// Makes an empty history.
///
/// # Safety
///
/// `mempool` must be a memory pool of the engine.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_AllocDatabase(mempool: *mut c_void) -> *mut Database {
    // SAFETY: the caller guarantees the pool. The engine clears the memory, or
    // doesn't return if there is none.
    unsafe {
        engine::_Mem_Alloc(
            mempool,
            ptr::null_mut(),
            size_of::<Database>(),
            16,
            c"com_ents.rs".as_ptr(),
            line!() as c_int,
        )
        .cast()
    }
}

/// Frees a history.
///
/// # Safety
///
/// `d` must come from [`EntityFrame_AllocDatabase`], and not be used afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_FreeDatabase(d: *mut Database) {
    // SAFETY: the caller guarantees this.
    unsafe { engine::_Mem_Free(d.cast(), c"com_ents.rs".as_ptr(), line!() as c_int) };
}

/// Forgets everything, so that the next frame is sent completely.
///
/// # Safety
///
/// `d` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_ClearDatabase(d: *mut Database) {
    // SAFETY: the caller guarantees this, and all zeros is an empty history.
    unsafe { ptr::write_bytes(d, 0, 1) };
}

/// Starts a new frame without entities. `eye` may be null.
///
/// # Safety
///
/// `f` must be readable and writable, and `eye` null or readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_Clear(f: *mut Frame, eye: *const [f32; 3], framenum: c_int) {
    // SAFETY: the caller guarantees both. `eye` is copied first, so it may be the
    // one in the frame.
    unsafe {
        let eye = eye.as_ref().copied().unwrap_or_default();
        (*f).clear(eye, framenum);
    }
}

/// Removes the frames before `frame`, which the other side has received.
///
/// # Safety
///
/// `d` must be a history, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_AckFrame(d: *mut Database, frame: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe { (*d).history.acknowledge(frame) };
}

/// Copies a frame out of the history.
///
/// # Safety
///
/// `d` must be a history and `f` readable and writable. `f` may be one of the two
/// frames in `d`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn EntityFrame_FetchFrame(
    d: *const Database,
    framenum: c_int,
    f: *mut Frame,
) {
    // SAFETY: the caller guarantees both. Only the history is borrowed, which
    // doesn't overlap with the frames behind it.
    unsafe {
        let history = &raw const (*d).history;
        (*history).fetch(framenum, &mut *f);
    }
}
