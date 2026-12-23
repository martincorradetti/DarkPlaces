//! Replaces `filematch.c`; declared in `filematch.h`.
//!
//! C code reads the strings of a list directly, so all of its memory belongs to
//! the engine.

use core::cmp::Ordering;
use core::ffi::{c_char, c_int};
use core::{ptr, slice};
use std::fs;
use std::path::PathBuf;

use dp_text::pattern::{self, Options};

use crate::engine;
use crate::raw::text;

/// `stringlist_t`. The first `count` strings are valid, or null if C code took
/// them out.
#[repr(C)]
pub struct List {
    capacity: c_int,
    count: c_int,
    strings: *mut *mut c_char,
}

impl List {
    /// The strings.
    ///
    /// # Safety
    ///
    /// The list must be valid.
    unsafe fn strings(&mut self) -> &mut [*mut c_char] {
        if self.strings.is_null() {
            return &mut [];
        }
        // SAFETY: the caller guarantees that this many are there.
        unsafe { slice::from_raw_parts_mut(self.strings, self.count.max(0) as usize) }
    }

    /// Adds a string of these parts.
    ///
    /// # Safety
    ///
    /// The list must be valid.
    unsafe fn push(&mut self, parts: [&[u8]; 2]) {
        // SAFETY: the caller guarantees the list. The new array has room for the old
        // strings and one more, and the new string for all parts, with a zero behind
        // them because the engine clears the memory.
        unsafe {
            if self.count >= self.capacity {
                self.capacity += 4096;
                let new = allocate(self.capacity as usize * size_of::<*mut c_char>());
                let new = new.cast::<*mut c_char>();
                new.copy_from_nonoverlapping(self.strings().as_ptr(), self.strings().len());
                free(self.strings);
                self.strings = new;
            }
            let [first, second] = parts;
            let string = allocate(first.len() + second.len() + 1);
            string.copy_from_nonoverlapping(first.as_ptr(), first.len());
            let end = string.add(first.len());
            end.copy_from_nonoverlapping(second.as_ptr(), second.len());
            self.strings.add(self.count as usize).write(string.cast());
            self.count += 1;
        }
    }
}

fn allocate(size: usize) -> *mut u8 {
    // SAFETY: the engine makes this pool at the start.
    unsafe { engine::allocate(engine::zonemempool, size, c"filematch.rs", line!()).cast() }
}

/// Frees memory, unless `data` is null.
///
/// # Safety
///
/// `data` must be null or come from the engine, and not be used afterwards.
unsafe fn free<T>(data: *mut T) {
    if !data.is_null() {
        // SAFETY: the caller guarantees this.
        unsafe { engine::free(data.cast(), c"filematch.rs", line!()) };
    }
}

/// Whether a pattern with `*` and `?`, which don't stand for `/`, `\` or `:`,
/// describes a whole text.
///
/// # Safety
///
/// `input` and `pattern` must be strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn matchpattern(
    input: *const c_char,
    pattern: *const c_char,
    caseinsensitive: c_int,
) -> c_int {
    // SAFETY: the caller guarantees both.
    unsafe {
        let separators = c"/\\:".as_ptr();
        matchpattern_with_separator(input, pattern, caseinsensitive, separators, false)
    }
}

/// The same with other separators. `*` can be made to stand for at least one
/// character.
///
/// # Safety
///
/// `input`, `pattern` and `separators` must be strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn matchpattern_with_separator(
    input: *const c_char,
    pattern: *const c_char,
    caseinsensitive: c_int,
    separators: *const c_char,
    wildcard_least_one: bool,
) -> c_int {
    // SAFETY: the caller guarantees all of them.
    let [input, pattern, separators] = unsafe { [text(input), text(pattern), text(separators)] };
    let options = Options {
        ignore_case: caseinsensitive != 0,
        separators,
        at_least_one: wildcard_least_one,
    };
    pattern::matches(input, pattern, options).into()
}

/// Makes an empty list.
///
/// # Safety
///
/// `list` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stringlistinit(list: *mut List) {
    let empty = List {
        capacity: 0,
        count: 0,
        strings: ptr::null_mut(),
    };
    // SAFETY: the caller guarantees this.
    unsafe { list.write(empty) };
}

/// Frees the strings of a list, which is empty then.
///
/// # Safety
///
/// `list` must be valid, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stringlistfreecontents(list: *mut List) {
    // SAFETY: the caller guarantees the list, whose memory comes from the engine.
    unsafe {
        for string in (*list).strings() {
            free(*string);
        }
        free((*list).strings);
        stringlistinit(list);
    }
}

/// Adds a copy of a string.
///
/// # Safety
///
/// `list` must be valid, and not in use elsewhere. `string` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stringlistappend(list: *mut List, string: *const c_char) {
    // SAFETY: the caller guarantees both.
    unsafe { (*list).push([text(string), &[]]) };
}

/// Sorts a list without regard to case. Strings that are equal then stay in the
/// order they had, or if `uniq` is set, only the first one of them stays.
///
/// # Safety
///
/// `list` must be valid, without null strings, and not in use elsewhere.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn stringlistsort(list: *mut List, uniq: bool) {
    // SAFETY: the caller guarantees the list, and that all of it are strings. They
    // stay where they are while the slices are in use.
    let strings = unsafe { (*list).strings() };
    // SAFETY: as above.
    let with_text = |&string: &*mut c_char| (string, unsafe { text(string) });
    let mut sorted: Vec<(*mut c_char, &[u8])> = strings.iter().map(with_text).collect();
    sorted.sort_by(|a, b| compare(a.1, b.1));
    if uniq {
        sorted.dedup_by(|next, kept| {
            let same = next.1.eq_ignore_ascii_case(kept.1);
            if same {
                // SAFETY: the string comes from the engine, and leaves the list.
                unsafe { free(next.0) };
            }
            same
        });
    }
    for (place, (string, _)) in strings.iter_mut().zip(&sorted) {
        *place = *string;
    }
    // SAFETY: as above.
    unsafe { (*list).count = sorted.len() as c_int };
}

/// How many bytes two strings have in common at the start.
fn common(a: &[u8], b: &[u8]) -> usize {
    // Eight at a time, because paths often begin with the same directory.
    let word = |bytes: &[u8]| u64::from_ne_bytes(bytes.try_into().unwrap());
    let words = a.chunks_exact(8).zip(b.chunks_exact(8));
    let start = 8 * words.take_while(|(a, b)| word(a) == word(b)).count();
    let rest = a[start..].iter().zip(&b[start..]);
    start + rest.take_while(|(a, b)| a == b).count()
}

/// The order of two strings without regard to the case of ASCII letters.
fn compare(mut a: &[u8], mut b: &[u8]) -> Ordering {
    loop {
        let start = common(a, b);
        (a, b) = (&a[start..], &b[start..]);
        let (Some((x, a_rest)), Some((y, b_rest))) = (a.split_first(), b.split_first()) else {
            return a.len().cmp(&b.len());
        };
        let order = x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase());
        if order.is_ne() {
            return order;
        }
        (a, b) = (a_rest, b_rest);
    }
}

/// The path of a directory for the operating system.
#[cfg(not(windows))]
fn os_path(path: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::OsStr::from_bytes(path).into()
}

/// The path of a directory for the operating system. An empty one is the current
/// directory.
#[cfg(windows)]
fn os_path(path: &[u8]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    let path = if path.is_empty() { b"." } else { path };
    let units: Vec<u16> = dp_text::wide::decode(path).flatten().collect();
    std::ffi::OsString::from_wide(&units).into()
}

/// A file name as the engine stores it.
#[cfg(not(windows))]
fn engine_name(name: std::ffi::OsString) -> Vec<u8> {
    std::os::unix::ffi::OsStringExt::into_vec(name)
}

/// A file name as the engine stores it.
#[cfg(windows)]
fn engine_name(name: std::ffi::OsString) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    name.encode_wide().flat_map(dp_text::wide::encode).collect()
}

/// Adds what is in the directory `basepath` + `path`, in no particular order, as
/// paths that begin with `path`. If there is no such directory, does nothing.
///
/// # Safety
///
/// `list` must be valid, and not in use elsewhere. `basepath` and `path` must be
/// strings, and not part of the list.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn listdirectory(
    list: *mut List,
    basepath: *const c_char,
    path: *const c_char,
) {
    // SAFETY: the caller guarantees all of them.
    let (list, basepath, path) = unsafe { (&mut *list, text(basepath), text(path)) };
    let Ok(entries) = fs::read_dir(os_path(&[basepath, path].concat())) else {
        return;
    };
    for entry in entries.map_while(Result::ok) {
        // SAFETY: the caller guarantees the list.
        unsafe { list.push([path, &engine_name(entry.file_name())]) };
    }
}
