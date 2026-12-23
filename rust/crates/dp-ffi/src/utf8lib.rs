//! Replaces `utf8lib.c`; declared in `utf8lib.h`.
//!
//! Without the setting `utf8_enable`, each byte is a character.

use core::ffi::{CStr, c_char, c_int};
use core::ptr;

use dp_text::characters::{self, Found, PATIENCE};
use dp_text::{case, color};

use crate::engine::{COM_StringLengthNoColors, OwnSetting, Setting, dpsnprintf};
use crate::raw::Bytes;

/// Whether text is UTF-8.
#[unsafe(no_mangle)]
pub static utf8_enable: OwnSetting = OwnSetting::new(
    Setting::CLIENT | Setting::SERVER | Setting::ARCHIVE,
    c"utf8_enable",
    c"0",
    c"Enable UTF-8 support. For compatibility, this is disabled by default in most games.",
);

/// The characters that the bytes stand for if text isn't UTF-8. What isn't ASCII
/// comes from the font of the game, which has characters of its own from 0xE000.
#[unsafe(no_mangle)]
pub static u8_quake2utf8map: [c_int; 256] = {
    let mut map = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let ascii = byte >= 0x20 && byte < 0x80;
        map[byte] = byte as c_int + if ascii { 0 } else { GAME_FONT };
        byte += 1;
    }
    map
};

const GAME_FONT: c_int = 0xe000;

fn utf8() -> bool {
    utf8_enable.integer() != 0
}

/// Registers the setting.
#[unsafe(no_mangle)]
pub extern "C" fn u8_Init() {
    utf8_enable.register();
}

/// The number of bytes, but at most `limit`.
///
/// # Safety
///
/// `text` must be a C string.
unsafe fn bytes_within(text: *const c_char, limit: usize) -> usize {
    // SAFETY: the caller guarantees this.
    unsafe { CStr::from_ptr(text) }.count_bytes().min(limit)
}

/// Writes a number if the caller wants it.
///
/// # Safety
///
/// `out` must be null or writable.
unsafe fn give<T>(out: *mut T, value: T) {
    if !out.is_null() {
        // SAFETY: the caller guarantees this.
        unsafe { out.write(value) };
    }
}

/// The number of characters.
///
/// # Safety
///
/// `text` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_strlen(text: *const c_char) -> usize {
    // SAFETY: the caller guarantees a string.
    unsafe {
        if utf8() {
            characters::count(Bytes::new(text))
        } else {
            bytes_within(text, usize::MAX)
        }
    }
}

/// The number of characters that are completely in the first `length` bytes.
///
/// # Safety
///
/// `text` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_strnlen(text: *const c_char, length: usize) -> usize {
    // SAFETY: the caller guarantees a string.
    unsafe {
        if utf8() {
            characters::count_within(Bytes::new(text), length)
        } else {
            bytes_within(text, length)
        }
    }
}

/// How many bytes the first `count` characters take.
///
/// # Safety
///
/// `text` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_bytelen(text: *const c_char, count: usize) -> usize {
    // SAFETY: the caller guarantees a string.
    unsafe {
        if utf8() {
            characters::prefix(Bytes::new(text), count).0
        } else {
            bytes_within(text, count)
        }
    }
}

/// Where a character is, or -1. `length` gets how many bytes it takes.
///
/// # Safety
///
/// `text` must be a C string, and `length` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_byteofs(
    text: *const c_char,
    index: usize,
    length: *mut usize,
) -> c_int {
    // SAFETY: the caller guarantees both.
    unsafe {
        let (position, bytes) = if utf8() {
            match characters::position(Bytes::new(text), index) {
                Some(found) => found,
                None => return -1,
            }
        } else if bytes_within(text, usize::MAX) < index {
            give(length, 0);
            return -1;
        } else {
            (index, 1)
        };
        give(length, bytes);
        position as c_int
    }
}

/// How many characters start before a position, or -1. `within` gets how far the
/// position is from the start of the last one, or 0 if it is between characters.
///
/// # Safety
///
/// `text` must be a C string, and `within` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_charidx(
    text: *const c_char,
    position: usize,
    within: *mut usize,
) -> c_int {
    // SAFETY: the caller guarantees both.
    unsafe {
        let (index, distance) = if utf8() {
            match characters::index(Bytes::new(text), position) {
                Some(found) => found,
                None => return -1,
            }
        } else {
            (position, 0)
        };
        give(within, distance);
        index as c_int
    }
}

/// Where the character before a position starts, or the one around it.
///
/// # Safety
///
/// `text` must be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_prevbyte(text: *const c_char, position: usize) -> usize {
    if utf8() {
        // SAFETY: the caller guarantees a string.
        characters::previous(unsafe { Bytes::new(text) }, position)
    } else {
        position.saturating_sub(1)
    }
}

/// The first character, or 0. `end` gets where it ends.
///
/// # Safety
///
/// `text` must be a C string, and `end` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_getchar_utf8_enabled(
    text: *const c_char,
    end: *mut *const c_char,
) -> c_int {
    // SAFETY: the caller guarantees both.
    unsafe { u8_getnchar_utf8_enabled(text, end, PATIENCE) }
}

/// The first character if it starts in the first `limit` bytes, or 0. `end` gets
/// where it ends.
///
/// # Safety
///
/// `text` must be a C string, or have a complete character or `limit` bytes. `end`
/// must be null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_getnchar_utf8_enabled(
    text: *const c_char,
    end: *mut *const c_char,
    limit: usize,
) -> c_int {
    // SAFETY: the caller guarantees the text, so its end is part of it too.
    unsafe {
        let (character, length) = match characters::find(&mut Bytes::new(text), limit) {
            Ok(found @ Found { character, .. }) => (character, found.end()),
            Err(skipped) => (0, skipped),
        };
        give(end, text.add(length));
        character as c_int
    }
}

/// Writes a character and a terminator. Returns how many bytes the character
/// takes, 0 if it isn't valid, or -1 if there isn't enough room.
///
/// # Safety
///
/// `to` must be writable for `size` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_fromchar(character: c_int, to: *mut c_char, size: usize) -> c_int {
    if size == 0 || character == 0 {
        return 0;
    }
    let (bytes, length) = if utf8() && character >= 0x80 {
        characters::encode(character as u32)
    } else {
        // One of the characters of the game's font, or a byte as it is.
        let font = !utf8() && character >= GAME_FONT;
        let byte = character - if font { GAME_FONT } else { 0 };
        ([byte as u8, 0, 0, 0], 1)
    };
    if length == 0 {
        return 0;
    }
    // SAFETY: there is room for one byte, and for the others if they are written.
    unsafe {
        if size <= length {
            to.write(if length == 1 { bytes[0] as c_char } else { 0 });
            return -1;
        }
        ptr::copy_nonoverlapping(bytes.as_ptr().cast(), to, length);
        to.add(length).write(0);
    }
    length as c_int
}

/// Writes a character to a buffer of 16 bytes and returns the buffer, or null if
/// the character isn't valid. `length` gets how many bytes it takes.
///
/// # Safety
///
/// `buffer` must be writable for 16 bytes, and `length` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_encodech(
    character: c_int,
    length: *mut usize,
    buffer: *mut c_char,
) -> *mut c_char {
    // SAFETY: the caller guarantees both.
    unsafe {
        match u8_fromchar(character, buffer, 16) {
            0 => ptr::null_mut(),
            bytes => {
                give(length, bytes as usize);
                buffer
            }
        }
    }
}

/// The visible length of a text with color codes. If `size` isn't 0, only that
/// many bytes count. `valid` gets whether the text doesn't end within a code.
///
/// # Safety
///
/// `text` must be a C string or have `size` bytes, and `valid` be null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_COM_StringLengthNoColors(
    text: *const c_char,
    size: usize,
    valid: *mut bool,
) -> usize {
    // SAFETY: the caller guarantees both.
    unsafe {
        if !utf8() {
            return COM_StringLengthNoColors(text, size, valid);
        }
        let size = if size == 0 { usize::MAX } else { size };
        let (length, complete) = color::visible(Bytes::new(text).take(size));
        give(valid, complete);
        length
    }
}

/// Copies the first `bytes` of a text, which are `width` characters, with spaces
/// up to the smallest width.
///
/// # Safety
///
/// `out` must be writable for `size` bytes, `text` be a C string, and `bytes` not
/// be more than it has.
unsafe fn pad(
    (out, size): (*mut c_char, usize),
    text: *const c_char,
    (bytes, width): (usize, usize),
    left: bool,
    smallest: usize,
) -> usize {
    let spaces = smallest.saturating_sub(width) as c_int;
    let (before, after) = if left { (0, spaces) } else { (spaces, 0) };
    // SAFETY: the caller guarantees the buffer and the text, and these arguments
    // belong to the format.
    unsafe {
        dpsnprintf(
            out,
            size,
            c"%*s%.*s%*s".as_ptr(),
            before,
            c"".as_ptr(),
            bytes as c_int,
            text,
            after,
            c"".as_ptr(),
        ) as usize
    }
}

/// Copies a text of at most `largest` characters, with spaces up to `smallest`.
/// Returns how many bytes that takes, or a negative number if they don't fit.
///
/// # Safety
///
/// `out` must be writable for `size` bytes, and `text` be a C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_strpad(
    out: *mut c_char,
    size: usize,
    text: *const c_char,
    left: bool,
    smallest: usize,
    largest: usize,
) -> usize {
    // SAFETY: the caller guarantees the buffer and the text, and the arguments
    // belong to the format.
    unsafe {
        if utf8() {
            let measured = characters::prefix(Bytes::new(text), largest);
            return pad((out, size), text, measured, left, smallest);
        }
        let width = smallest as c_int;
        let width = if left { width.wrapping_neg() } else { width };
        dpsnprintf(out, size, c"%*.*s".as_ptr(), width, largest as c_int, text) as usize
    }
}

/// Like [`u8_strpad`], but color codes don't count for the width.
///
/// # Safety
///
/// As for [`u8_strpad`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn u8_strpad_colorcodes(
    out: *mut c_char,
    size: usize,
    text: *const c_char,
    left: bool,
    smallest: usize,
    largest: usize,
) -> usize {
    // SAFETY: the caller guarantees the buffer and the text.
    unsafe {
        let measured = color::prefix(Bytes::new(text), largest, utf8());
        pad((out, size), text, measured, left, smallest)
    }
}

/// The upper case of a character, or the character itself.
#[unsafe(no_mangle)]
pub extern "C" fn u8_toupper(character: c_int) -> c_int {
    case::upper(character as u32) as c_int
}

/// The lower case of a character, or the character itself.
#[unsafe(no_mangle)]
pub extern "C" fn u8_tolower(character: c_int) -> c_int {
    case::lower(character as u32) as c_int
}

/// Converts `length` characters of Windows. Leaves out what doesn't fit in `size`
/// bytes and returns how many there are, without the terminator behind them.
///
/// # Safety
///
/// `text` must have that many, and `to` be writable for one byte more than `size`.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn towtf8(
    text: *const u16,
    length: c_int,
    to: *mut c_char,
    size: c_int,
) -> c_int {
    let (size, mut used) = (crate::raw::length(size), 0);
    // SAFETY: the caller guarantees the text and the room for this.
    unsafe {
        for &unit in crate::raw::slice(text, crate::raw::length(length)) {
            let bytes = dp_text::wide::encode(unit);
            if used + bytes.clone().count() > size {
                break;
            }
            for byte in bytes {
                to.add(used).write(byte as c_char);
                used += 1;
            }
        }
        to.add(used).write(0);
    }
    used as c_int
}

/// The opposite of [`towtf8`]. `length` counts bytes, and `size` characters.
/// Returns -1 if the text isn't valid; what comes before that is still written.
///
/// # Safety
///
/// `text` must have that many bytes, and `to` be writable for one character more
/// than `size`.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn fromwtf8(
    text: *const c_char,
    length: c_int,
    to: *mut u16,
    size: c_int,
) -> c_int {
    let mut used = 0;
    let mut valid = true;
    // SAFETY: the caller guarantees the text and the room for this.
    unsafe {
        let text = crate::raw::slice(text.cast(), crate::raw::length(length));
        for unit in dp_text::wide::decode(text).take(crate::raw::length(size)) {
            let Some(unit) = unit else {
                valid = false;
                break;
            };
            to.add(used).write(unit);
            used += 1;
        }
        to.add(used).write(0);
    }
    if valid { used as c_int } else { -1 }
}

/// The number of characters before the terminator.
///
/// # Safety
///
/// `text` must be terminated.
#[cfg(windows)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wstrlen(text: *const u16) -> c_int {
    let mut length = 0;
    // SAFETY: this never goes past the terminator.
    while unsafe { *text.add(length) } != 0 {
        length += 1;
    }
    length as c_int
}
