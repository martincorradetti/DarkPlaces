//! Replaces `com_infostring.c`; declared in `com_infostring.h`.

use core::ffi::{c_char, c_int};
use core::ptr;

use dp_text::infostring::{Error, get, pairs, replace};

use crate::engine::{Con_Printf, MAX_INPUTLINE};
use crate::raw;

/// Copies the value of a key to `value`, shortened if necessary, and returns its
/// length. Without such a key the value is empty.
///
/// # Safety
///
/// `buffer` must be a C string, `key` a C string or null, and `value` null or
/// writable for `valuesize` bytes. `value` must not overlap the others.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn InfoString_GetValue(
    buffer: *const c_char,
    key: *const c_char,
    value: *mut c_char,
    valuesize: usize,
) -> usize {
    if valuesize < 1 || value.is_null() {
        // SAFETY: a plain message.
        unsafe { Con_Printf(c"InfoString_GetValue: no room in value\n".as_ptr()) };
        return 0;
    }
    // SAFETY: the caller guarantees both strings.
    let result = unsafe { get(raw::text(buffer), raw::text(key)) };
    let message = match result {
        Ok(found) => {
            let found = found.unwrap_or_default();
            let len = found.len().min(valuesize - 1);
            // SAFETY: there is room for `len` bytes and the terminator, and the
            // caller guarantees that this doesn't overlap.
            unsafe {
                ptr::copy_nonoverlapping(found.as_ptr().cast(), value, len);
                value.add(len).write(0);
            }
            return len;
        }
        Err(Error::Backslash) => {
            c"InfoString_GetValue: key name \"%s\" contains \\ which is not possible in an infostring\n"
        }
        Err(Error::Quote) => {
            c"InfoString_SetValue: key name \"%s\" contains \" which is not allowed in an infostring\n"
        }
        Err(Error::NoKey | Error::NoRoom) => {
            c"InfoString_GetValue: can not look up a key with no name\n"
        }
    };
    // SAFETY: there is room for at least one byte. A null key counts as empty, so
    // it is never printed, and otherwise it is a string.
    unsafe {
        value.write(0);
        Con_Printf(message.as_ptr(), key);
    }
    0
}

/// Sets a key, or removes it if the value is empty or null.
///
/// # Safety
///
/// `buffer` must be a C string with space for `bufferlength` bytes. `key` and
/// `value` must be C strings or null, and not overlap `buffer`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn InfoString_SetValue(
    buffer: *mut c_char,
    bufferlength: usize,
    key: *const c_char,
    value: *const c_char,
) {
    let or_empty = |text: *const c_char| if text.is_null() { c"".as_ptr() } else { text };
    let (key, value) = (or_empty(key), or_empty(value));
    // SAFETY: the caller guarantees all three strings.
    let (info, key_text, value_text) =
        unsafe { (raw::text(buffer), raw::text(key), raw::text(value)) };
    let len = info.len();
    let message = match replace(info, bufferlength, key_text, value_text) {
        Ok(range) => {
            let new: [&[u8]; 4] = match value_text {
                [] => [&[]; 4],
                _ => [b"\\", key_text, b"\\", value_text],
            };
            let new_len: usize = new.iter().map(|part| part.len()).sum();
            // SAFETY: `replace` checked that the new parts, the text after them
            // and the terminator fit. `info` isn't used any more.
            unsafe {
                let mut to = buffer.add(range.start);
                ptr::copy(buffer.add(range.end), to.add(new_len), len + 1 - range.end);
                for part in new {
                    ptr::copy_nonoverlapping(part.as_ptr().cast(), to, part.len());
                    to = to.add(part.len());
                }
            }
            return;
        }
        Err(Error::Backslash) => {
            c"InfoString_SetValue: \"%s\" \"%s\" contains \\ which is not possible to store in an infostring\n"
        }
        Err(Error::Quote) => {
            c"InfoString_SetValue: \"%s\" \"%s\" contains \" which is not allowed in an infostring\n"
        }
        Err(Error::NoKey) => c"InfoString_SetValue: can not set a key with no name\n",
        Err(Error::NoRoom) => {
            c"InfoString_SetValue: no room for \"%s\" \"%s\" in infostring\n"
        }
    };
    // SAFETY: both are strings, and the messages print at most two.
    unsafe { Con_Printf(message.as_ptr(), key, value) };
}

/// Prints all keys and values.
///
/// # Safety
///
/// `buffer` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn InfoString_Print(buffer: *mut c_char) {
    // SAFETY: the caller guarantees a string.
    for pair in pairs(unsafe { raw::text(buffer) }) {
        let Ok((key, value)) = pair else {
            // SAFETY: a plain message.
            unsafe { Con_Printf(c"InfoString_Print: corrupt string\n".as_ptr()) };
            return;
        };
        let value = if value.is_empty() { b"NO VALUE" } else { value };
        let len = |text: &[u8]| text.len().min(MAX_INPUTLINE as usize - 1) as c_int;
        // SAFETY: the precisions keep it from reading past the end of the parts,
        // which have no terminator.
        unsafe {
            Con_Printf(
                c"%20.*s %.*s\n".as_ptr(),
                len(key),
                key.as_ptr(),
                len(value),
                value.as_ptr(),
            );
        }
    }
}
