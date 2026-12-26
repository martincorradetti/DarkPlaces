//! What the functions that load models share.
//!
//! What is wrong with a file is reported with `Host_Error`, which leaves them with `longjmp`. So
//! this happens after everything that owns memory is gone.

#![allow(dead_code, reason = "which ones are used depends on the features")]

use core::ffi::{CStr, c_char};
use std::ffi::CString;

use dp_model::alias::{Problem, Subject};

use crate::engine::{Con_Printf, Host_Error, dp__strlcpy, dpsnprintf};
use crate::model::Model;

unsafe extern "C" {
    /// The model that is loaded now.
    pub static loadmodel: *mut Model;
}

/// A text for C, up to the first zero.
pub fn to_c(text: &[u8]) -> CString {
    let end = text
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(text.len());
    // It has no zero, so nothing is left out.
    CString::new(&text[..end]).unwrap_or_default()
}

/// Reports why a model can't be loaded. Doesn't return if that ends the game.
///
/// # Safety
///
/// A model must be loaded now. Nothing that has a destructor may be in use, because this leaves with
/// `longjmp`.
pub unsafe fn report(result: Result<(), Problem>, animations: Option<&[c_char; 128]>) {
    let mut text = [0; 1024];
    // SAFETY: the caller guarantees this. The format fits the texts.
    let harmless = unsafe {
        let Err(problem) = result else {
            return;
        };
        let name: *const c_char = match problem.subject {
            Subject::Nothing => c"".as_ptr(),
            Subject::Model => (&raw const (*loadmodel).name).cast(),
            Subject::Animations => animations.map_or(c"".as_ptr(), |name| name.as_ptr()),
        };
        let (before, after) = (
            to_c(problem.before.as_bytes()),
            to_c(problem.after.as_bytes()),
        );
        dpsnprintf(
            text.as_mut_ptr(),
            size_of_val(&text),
            c"%s%s%s".as_ptr(),
            before.as_ptr(),
            name,
            after.as_ptr(),
        );
        problem.harmless
    };
    // SAFETY: as above.
    unsafe {
        if !harmless {
            Host_Error(c"%s".as_ptr(), text.as_ptr());
        }
        Con_Printf(c"%s".as_ptr(), text.as_ptr());
    }
}

/// Copies a name, with a warning from a function if it is too long.
///
/// # Safety
///
/// `out` must be writable.
pub unsafe fn copy_name<const N: usize>(out: *mut [c_char; N], name: &[u8], function: &CStr) {
    let name = to_c(name);
    // SAFETY: the caller guarantees this.
    unsafe { dp__strlcpy(out.cast(), name.as_ptr(), N, function.as_ptr(), line!()) };
}
