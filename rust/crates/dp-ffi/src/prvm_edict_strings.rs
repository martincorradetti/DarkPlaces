//! Replaces the functions of `prvm_edict.c` that give QuakeC programs their texts; declared in
//! `progsvm.h`. The rest of that file is still C.
//!
//! A program only sees numbers. The smallest are places in the texts of the program itself. Then
//! come places in a buffer for temporary texts, which is used again for each call from the engine.
//! From `KNOWN` on they are places in a list of single texts, which either belong to the engine or
//! were allocated for the program.

use core::ffi::{CStr, c_char, c_int, c_ulong, c_void};
use core::ptr;

use crate::engine::{self, Setting};
use crate::program::Program;
use crate::raw;

/// `PRVM_KNOWNSTRINGBASE`, the number of the first text in the list.
const KNOWN: c_int = 0x4000_0000;

/// `KNOWNSTRINGFLAG_ENGINE`: the program can't free it, but the engine can replace it.
const ENGINE: u8 = 1;
/// `KNOWNSTRINGFLAG_GCMARK`: it was used since the last search for unused texts.
const USED: u8 = 2;
/// `KNOWNSTRINGFLAG_GCPRUNE`: the search didn't find a use.
const UNUSED: u8 = 4;

/// `VM_TEMPSTRING_MAXSIZE`: temporary texts must be shorter.
const LONGEST: usize = 16384;
/// The smallest buffer for temporary texts, and the size that is too large.
const SMALLEST_BUFFER: c_int = 65536;
const LARGEST_BUFFER: usize = 1 << 28;

/// How many places the list gets when it is full.
const MORE: c_int = 128;

unsafe extern "C" {
    static mut prvm_stringdebug: Setting;
    static mut developer_insane: Setting;

    fn VM_Warning(program: *mut Program, format: *const c_char, ...);
    /// Where the program is, as a text that must be freed, or null if it doesn't test for leaks.
    fn PRVM_AllocationOrigin(program: *mut Program) -> *const c_char;
}

/// Allocates cleared memory for a program.
///
/// # Safety
///
/// The program must have its memory pool.
unsafe fn allocate<T>(program: *mut Program, count: usize, line: u32) -> *mut T {
    // SAFETY: the caller guarantees this.
    unsafe {
        engine::allocate(
            (*program).pool,
            count * size_of::<T>(),
            c"prvm_edict_strings.rs",
            line,
        )
        .cast()
    }
}

/// How large a buffer of this size must become for `needed` bytes.
fn grown(capacity: c_int, needed: usize) -> c_int {
    let mut capacity = capacity.max(SMALLEST_BUFFER);
    while (capacity as usize) < needed {
        capacity *= 2;
    }
    capacity
}

/// Prints why a number isn't one of a text, if a setting says so.
macro_rules! invalid {
    ($program:expr, $format:literal $(, $argument:expr)*) => {{
        if prvm_stringdebug.integer != 0 {
            VM_Warning($program, $format.as_ptr() $(, $argument)*);
        }
        c"".as_ptr()
    }};
}

/// The text with this number. It is empty if there is none.
///
/// # Safety
///
/// `prog` must be a program. What this returns may only be used until something frees or changes
/// it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GetString(prog: *mut Program, num: c_int) -> *const c_char {
    // SAFETY: the caller guarantees the program, whose sizes are those of its lists.
    unsafe {
        let own = (*prog).strings_size;
        let temporary = &raw const (*prog).temporary_strings;
        if num < 0 {
            return invalid!(
                prog,
                c"PRVM_GetString: Invalid string offset (%i < 0)\n",
                num
            );
        }
        if num < own {
            return (*prog).strings.add(num as usize);
        }
        if i64::from(num) <= i64::from(own) + i64::from((*temporary).capacity) {
            let place = num - own;
            let size = (*temporary).size;
            if place < size {
                return (*temporary).data.add(place as usize).cast();
            }
            return invalid!(
                prog,
                c"PRVM_GetString: Invalid temp-string offset (%i >= %i prog->tempstringsbuf.cursize)\n",
                place,
                size
            );
        }
        if num & KNOWN == 0 {
            return invalid!(
                prog,
                c"PRVM_GetString: Invalid constant-string offset (%i >= %i prog->stringssize)\n",
                num,
                own
            );
        }
        let place = num - KNOWN;
        let count = (*prog).known_count;
        if place >= count {
            return invalid!(
                prog,
                c"PRVM_GetString: Invalid zone-string offset (%i >= %i)\n",
                place,
                count
            );
        }
        let text = *(*prog).known_strings.add(place as usize);
        if text.is_null() {
            return invalid!(
                prog,
                c"PRVM_GetString: Invalid zone-string offset (%i has been freed)\n",
                place
            );
        }
        // A program that moves a text from variable to variable could hide it from the search for
        // unused ones, but not if it reads it.
        let flags = (*prog).known_flags.add(place as usize);
        *flags = *flags & !UNUSED | USED;
        text
    }
}

/// Replaces a text of the engine, for example because a setting has changed. Returns the old one.
///
/// # Safety
///
/// `prog` must be a program, and the text must exist as long as the program can use it. If the
/// number is wrong, this leaves with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ChangeEngineString(
    prog: *mut Program,
    i: c_int,
    s: *const c_char,
) -> *const c_char {
    let place = i.wrapping_sub(KNOWN);
    // SAFETY: the caller guarantees the program, and the place is one of the list.
    unsafe {
        if !(0..(*prog).known_count).contains(&place) {
            ((*prog).error)(
                c"PRVM_ChangeEngineString: string index %i is out of bounds".as_ptr(),
                place,
            );
        }
        if *(*prog).known_flags.add(place as usize) & ENGINE == 0 {
            ((*prog).error)(
                c"PRVM_ChangeEngineString: string index %i is not an engine string".as_ptr(),
                place,
            );
        }
        ptr::replace((*prog).known_strings.add(place as usize), s)
    }
}

/// Finds a free place in the list, or the one after the last.
///
/// # Safety
///
/// `program` must be a program.
unsafe fn free_place(program: *mut Program) -> c_int {
    // SAFETY: the caller guarantees this, and the places are in the list.
    unsafe {
        let count = (*program).known_count;
        let is_free = |&place: &c_int| (*(*program).known_strings.add(place as usize)).is_null();
        let first = (*program).first_free;
        (first..count).find(is_free).unwrap_or(first.max(count))
    }
}

/// Puts a text into a place from [`free_place`]. The list gets larger if it must.
///
/// # Safety
///
/// `program` must be a program, and the text must exist as long as the program can use it.
unsafe fn add(program: *mut Program, place: c_int, flags: u8, text: *const c_char) {
    // SAFETY: the caller guarantees this. The new lists have space for all places.
    unsafe {
        let tests_leaks = (*program).tests_leaks;
        if place >= (*program).known_count {
            if place >= (*program).known_capacity {
                let count = (*program).known_count as usize;
                let strings = (*program).known_strings;
                let flags = (*program).known_flags;
                let origins = (*program).known_origins;
                (*program).known_capacity += MORE;
                let capacity = (*program).known_capacity as usize;
                // The old lists stay in the memory of the program, as in C.
                (*program).known_strings = allocate(program, capacity, line!());
                (*program).known_flags = allocate(program, capacity, line!());
                if tests_leaks {
                    (*program).known_origins = allocate(program, capacity, line!());
                }
                if count != 0 {
                    ptr::copy_nonoverlapping(strings, (*program).known_strings, count);
                    ptr::copy_nonoverlapping(flags, (*program).known_flags, count);
                    if tests_leaks {
                        ptr::copy_nonoverlapping(origins, (*program).known_origins, count);
                    }
                }
            }
            (*program).known_count += 1;
        }
        (*program).first_free = place + 1;
        let place = place as usize;
        *(*program).known_strings.add(place) = text;
        *(*program).known_flags.add(place) = flags;
        if tests_leaks {
            *(*program).known_origins.add(place) = ptr::null();
        }
    }
}

/// The number for a text of the engine, which isn't copied.
///
/// # Safety
///
/// `prog` must be a program, and the text null or one that exists as long as the program can use
/// it. If it is one of the program itself, this leaves with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_SetEngineString(prog: *mut Program, s: *const c_char) -> c_int {
    if s.is_null() {
        return 0;
    }
    // SAFETY: the caller guarantees this. The addresses are only compared.
    unsafe {
        let own = (*prog).strings.addr();
        if (own..=own + (*prog).strings_size as usize).contains(&s.addr()) {
            ((*prog).error)(c"PRVM_SetEngineString: s in prog->strings area".as_ptr());
        }
        let temporary = &raw const (*prog).temporary_strings;
        let start = (*temporary).data.addr();
        if (start..start + (*temporary).capacity as usize).contains(&s.addr()) {
            return (*prog).strings_size + (s.addr() - start) as c_int;
        }
        let known = raw::slice((*prog).known_strings, (*prog).known_count as usize);
        if let Some(place) = known.iter().position(|&text| text == s) {
            return KNOWN + place as c_int;
        }
        if developer_insane.integer != 0 {
            engine::Con_DPrintf(c"new engine string %p = \"%s\"\n".as_ptr(), s, s);
        }
        let place = free_place(prog);
        add(prog, place, USED | ENGINE, s);
        KNOWN + place
    }
}

/// Copies a text for the program, which can use it until it returns to the engine. Returns its
/// number, or 0 if it is null or too long.
///
/// # Safety
///
/// `prog` must be a program, and the text null or `slen` bytes and a zero. If the program uses too
/// much memory, this leaves with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_SetTempString(
    prog: *mut Program,
    s: *const c_char,
    slen: usize,
) -> c_int {
    if s.is_null() || slen >= LONGEST {
        return 0;
    }
    let size = slen + 1;
    // SAFETY: the caller guarantees this. The buffer has space for the text after what is used.
    unsafe {
        let buffer = &raw mut (*prog).temporary_strings;
        let used = (*buffer).size;
        if developer_insane.integer != 0 {
            engine::Con_DPrintf(
                c"PRVM_SetTempString %s: cursize %i, new tempstring size %lu\n".as_ptr(),
                (*prog).name,
                used,
                size as c_ulong,
            );
        }
        let needed = used as usize + size;
        let mut old = ptr::null_mut();
        if ((*buffer).capacity as usize) < needed {
            if needed >= LARGEST_BUFFER {
                ((*prog).error)(
                    c"PRVM_SetTempString %s: ran out of tempstring memory!  (refusing to grow tempstring buffer over 256MB, cursize %i, new tempstring size %lu)\n".as_ptr(),
                    (*prog).name,
                    used,
                    size as c_ulong,
                );
            }
            let before = (*buffer).capacity;
            (*buffer).capacity = grown(before, needed);
            engine::Con_DPrintf(
                c"PRVM_SetTempString %s: enlarging tempstrings buffer (%iKB -> %iKB)\n".as_ptr(),
                (*prog).name,
                before / 1024,
                (*buffer).capacity / 1024,
            );
            old = (*buffer).data;
            (*buffer).data = allocate(prog, (*buffer).capacity as usize, line!());
            if !old.is_null() {
                ptr::copy_nonoverlapping(old, (*buffer).data, used as usize);
            }
        }
        let text = (*buffer).data.add(used as usize);
        ptr::copy(s.cast(), text, size);
        if !old.is_null() {
            engine::free(old.cast(), c"prvm_edict_strings.rs", line!());
        }
        (*buffer).size += size as c_int;
        PRVM_SetEngineString(prog, text.cast())
    }
}

/// Allocates a text for the program with space for `bufferlength` bytes, all zero. Returns its
/// number, and in `pointer` where it is.
///
/// # Safety
///
/// `prog` must be a program, and `pointer` null or valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_AllocString(
    prog: *mut Program,
    bufferlength: usize,
    pointer: *mut *mut c_char,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe {
        let (text, number) = if bufferlength == 0 {
            (ptr::null_mut(), 0)
        } else {
            let place = free_place(prog);
            let text = allocate(prog, bufferlength, line!());
            add(prog, place, USED, text);
            if (*prog).tests_leaks {
                *(*prog).known_origins.add(place as usize) = PRVM_AllocationOrigin(prog);
            }
            (text, KNOWN + place)
        };
        if !pointer.is_null() {
            *pointer = text;
        }
        number
    }
}

/// Frees a text from [`PRVM_AllocString`].
///
/// # Safety
///
/// `prog` must be a program. If the number isn't one of such a text, this leaves with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_FreeString(prog: *mut Program, num: c_int) {
    const FILE: &CStr = c"prvm_edict_strings.rs";
    // SAFETY: the caller guarantees the program, and the place is one of the list.
    unsafe {
        let fail = |format: &CStr| -> ! { ((*prog).error)(format.as_ptr(), (*prog).name) };
        if num == 0 {
            fail(c"PRVM_FreeString %s: attempt to free a NULL string");
        }
        if (0..(*prog).strings_size).contains(&num) {
            fail(c"PRVM_FreeString %s: attempt to free a constant string");
        }
        let place = num.wrapping_sub(KNOWN);
        if num < KNOWN || place >= (*prog).known_count {
            ((*prog).error)(
                c"PRVM_FreeString %s: invalid string offset %i".as_ptr(),
                (*prog).name,
                num,
            );
        }
        let place = place as usize;
        let text = (*prog).known_strings.add(place);
        let flags = (*prog).known_flags.add(place);
        if (*text).is_null() {
            fail(c"PRVM_FreeString %s: attempt to free a non-existent or already freed string");
        }
        if *flags == 0 || *flags & ENGINE != 0 {
            fail(c"PRVM_FreeString %s: attempt to free a string owned by the engine");
        }
        engine::free((*text).cast_mut().cast::<c_void>(), FILE, line!());
        if (*prog).tests_leaks {
            let origin = *(*prog).known_origins.add(place);
            if !origin.is_null() {
                engine::free(origin.cast_mut().cast::<c_void>(), FILE, line!());
            }
        }
        *text = ptr::null();
        *flags = 0;
        (*prog).first_free = (*prog).first_free.min(place as c_int);
    }
}
