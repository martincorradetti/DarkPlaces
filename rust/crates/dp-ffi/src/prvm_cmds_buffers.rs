//! Replaces the functions of `prvm_cmds.c` for lists of texts, which QuakeC calls string buffers,
//! and for finding texts; declared in `prvm_cmds.h`.
//!
//! Programs know a list by its number. A list and its texts own their memory, which is in the pool
//! of the program.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_text::rule::{self, Rule};

use crate::builtin::{Call, LONGEST, call, warning};
use crate::engine::{self, Setting};
use crate::file::OpenFile;
use crate::pool::{Pool, PoolText};
use crate::program::{OPEN_FILES, Program};
use crate::text_list::{TextList, TextLists};

const FILE: &CStr = c"prvm_cmds_buffers.rs";

/// `STRINGBUFFER_QCFLAGS`: what programs can choose.
const FLAGS_OF_PROGRAMS: c_int = 1;
/// `STRINGBUFFER_TEMP`: the list only exists because one with a higher number was needed.
const TEMPORARY: u8 = 128;

/// Programs can't have more texts in a list.
const MOST: c_int = 1_000_000;
/// The engine neither.
const MOST_OF_ENGINE: usize = 1 << 30;
/// How many lists the engine creates.
const MOST_LISTS: usize = 100_000;

/// The longest path of a file, with a terminator.
const PATH: usize = 1024;

unsafe extern "C" {
    static mut developer_extra: Setting;

    /// Returns how much was written.
    fn FS_Write(file: *mut c_void, data: *const c_void, size: usize) -> i64;
    /// Where the program is, if it tests for leaks. The text is in its pool.
    fn PRVM_AllocationOrigin(program: *mut Program) -> Option<PoolText>;
}

/// The memory of a program.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn pool(program: *mut Program) -> Pool {
    // SAFETY: the caller guarantees this.
    unsafe { Pool::new((*program).pool, FILE) }
}

/// The list with this number for the engine. Creates it, and those before it, if there are none
/// with such a high number. Returns null if the number is wrong or too high, or a list was removed.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BufStr_FindCreateReplace(
    prog: *mut Program,
    bufindex: c_int,
    flags: c_uint,
    _format: *const c_char,
) -> *mut TextList {
    let Ok(wanted) = usize::try_from(bufindex) else {
        return ptr::null_mut();
    };
    // SAFETY: the caller guarantees this.
    let mut lists = unsafe { TextLists::new(prog) };
    if wanted >= lists.end() {
        if wanted >= MOST_LISTS {
            return ptr::null_mut();
        }
        let mut number = 0;
        loop {
            number = lists.add(number);
            if let Some(list) = lists.get(number) {
                list.flags = TEMPORARY;
            }
            if number >= wanted {
                break;
            }
        }
    }
    let Some(list) = lists.take(wanted) else {
        return ptr::null_mut();
    };
    if list.flags & TEMPORARY != 0 {
        list.flags = flags as u8;
    }
    list
}

/// Sets a text of a list, or removes it if `str` is null.
///
/// # Safety
///
/// `prog` must be loaded, `stringbuffer` null or one of its lists, and `str` null or a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BufStr_Set(
    prog: *mut Program,
    stringbuffer: *mut TextList,
    strindex: c_int,
    str: *const c_char,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let Some(list) = stringbuffer.as_mut() else {
            return;
        };
        let place = usize::try_from(strindex)
            .ok()
            .filter(|&x| x < MOST_OF_ENGINE);
        if let Some(place) = place {
            let text = (!str.is_null()).then(|| CStr::from_ptr(str));
            list.set(pool(prog), place, text);
            list.trim();
        }
    }
}

/// Removes a list.
///
/// # Safety
///
/// `prog` must be loaded, and `stringbuffer` null or one of its lists.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BufStr_Del(prog: *mut Program, stringbuffer: *mut TextList) {
    // SAFETY: the caller guarantees this.
    unsafe { TextLists::new(prog).remove(stringbuffer) };
}

/// Removes all lists. New ones get numbers from 0 again.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn BufStr_Flush(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe { TextLists::new(prog).clear((*prog).pool) };
}

/// Finds the list in an argument, or prints that there is none.
macro_rules! list {
    ($call:expr, $argument:literal, $format:literal) => {{
        let list = $call.lists().take($call.whole($argument) as usize);
        if list.is_none() {
            warning!($call, $format, $call.whole($argument));
        }
        list
    }};
}

/// `float buf_create(string format, float flags)`: creates a list and returns its number. The only
/// format is "string". Both arguments are optional.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_create(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_buf_create", 0 to 2);
        if call.count() >= 1 && call.text(0) != c"string" {
            call.return_number(-1.0);
            return;
        }
        let origin = PRVM_AllocationOrigin(prog);
        let mut lists = call.lists();
        let number = lists.add(0);
        if let Some(list) = lists.get(number) {
            list.origin = origin;
            if call.count() >= 2 {
                list.flags = (call.whole(1) & FLAGS_OF_PROGRAMS) as u8;
            }
        }
        call.return_number(number as f32);
    }
}

/// `void buf_del(float list)`: removes a list.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_del(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let call = call!(prog, "VM_buf_del", 1);
        if let Some(list) = list!(call, 0, c"VM_buf_del: invalid buffer %i\n") {
            let list = ptr::from_mut(list);
            call.lists().remove(list);
        }
    }
}

/// `float buf_getsize(float list)`: behind the last text of a list, or -1 if there is no such list.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_getsize(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_buf_getsize", 1);
        call.return_number(-1.0);
        if let Some(list) = list!(call, 0, c"VM_buf_getsize: invalid buffer %i\n") {
            call.return_number(list.texts.len() as f32);
        }
    }
}

/// `void buf_copy(float from, float to)`: should copy the texts of a list to another one. As in C,
/// it removes those of the first list instead, whose size stays the same, and doesn't look at the
/// second one. See `KNOWN_BUGS.md`.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_copy(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let call = call!(prog, "VM_buf_copy", 2);
        let Some(list) = list!(call, 0, c"VM_buf_copy: invalid source buffer %i\n") else {
            return;
        };
        let to = call.whole(1);
        if to == call.whole(0) {
            warning!(call, c"VM_buf_copy: source == destination (%i)\n", to);
            return;
        }
        list.texts.fill_with(|| None);
    }
}

/// `void buf_sort(float list, float length, float backward)`: sorts the texts of a list by their
/// first characters, or by all if `length` is 0. Empty and missing texts are always at the end,
/// and missing ones there are removed.
///
/// Equal texts keep their order, and empty and missing ones get the opposite one. C leaves that to
/// `qsort`, which does the same on Linux, but not on Windows.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_sort(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let call = call!(prog, "VM_buf_sort", 3);
        let Some(list) = list!(call, 0, c"VM_buf_sort: invalid buffer %i\n") else {
            return;
        };
        if list.texts.is_empty() {
            let number = call.whole(0);
            warning!(
                call,
                c"VM_buf_sort: tried to sort empty buffer %i\n",
                number
            );
            return;
        }
        let length = usize::try_from(call.whole(1)).ok().filter(|&x| x > 0);
        sort(
            &mut list.texts,
            length.unwrap_or(usize::MAX),
            call.number(2) != 0.0,
        );
        list.trim();
    }
}

/// Sorts texts by their first `length` bytes.
fn sort(texts: &mut [Option<PoolText>], length: usize, backward: bool) {
    let filled = |x: &Option<PoolText>| x.as_ref().is_some_and(|x| x.bytes().next().is_some());
    texts.sort_by(|a, b| match (a, b) {
        (Some(x), Some(y)) if filled(a) && filled(b) => {
            let order = x.bytes().take(length).cmp(y.bytes().take(length));
            if backward { order.reverse() } else { order }
        }
        _ => filled(b).cmp(&filled(a)),
    });
    let end = texts.partition_point(filled);
    texts[end..].reverse();
}

/// A text that is put together. What doesn't fit is cut off, with a message.
struct Joined {
    bytes: [u8; LONGEST],
    length: usize,
}

impl Joined {
    fn append(&mut self, text: &CStr, function: &CStr) {
        let text = text.to_bytes();
        let space = LONGEST - 1 - self.length;
        let part = &text[..text.len().min(space)];
        self.bytes[self.length..][..part.len()].copy_from_slice(part);
        self.length += part.len();
        if part.len() < text.len() {
            cut_off(part, function);
        }
    }

    fn text(&self) -> &CStr {
        CStr::from_bytes_until_nul(&self.bytes[..=self.length]).unwrap_or_default()
    }
}

/// Prints that only a part of a text is used.
fn cut_off(part: &[u8], function: &CStr) {
    // SAFETY: the text has this length.
    unsafe {
        engine::Con_Printf(
            c"^3%s:%u: src string unterminated or truncated to %lu bytes: \"%.*s\"\n".as_ptr(),
            function.as_ptr(),
            line!() as c_uint,
            part.len() as core::ffi::c_ulong,
            part.len() as c_int,
            part.as_ptr(),
        );
    }
}

/// `string buf_implode(float list, string glue)`: joins the texts of a list, as far as they fit.
/// As in C, the glue is also before the first text.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_implode(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_buf_implode", 2);
        call.return_no_text();
        let list = list!(call, 0, c"VM_buf_implode: invalid buffer %i\n");
        let Some(list) = list.filter(|x| !x.texts.is_empty()) else {
            return;
        };
        let mut joined = Joined {
            bytes: [0; LONGEST],
            length: 0,
        };
        let glue = call.text(1);
        let mut length = 0;
        for (i, text) in list.texts.iter().enumerate() {
            let Some(text) = text else {
                continue;
            };
            let text = text.text();
            // The glue before the first text doesn't count.
            length += if i > 0 { glue.count_bytes() } else { 0 } + text.count_bytes();
            if length >= LONGEST - 1 {
                break;
            }
            joined.append(glue, c"VM_buf_implode");
            joined.append(text, c"VM_buf_implode");
        }
        call.return_text(joined.text());
    }
}

/// `string bufstr_get(float list, float place)`: a copy of a text, or no text.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_bufstr_get(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_bufstr_get", 2);
        call.return_no_text();
        let Some(list) = list!(call, 0, c"VM_bufstr_get: invalid buffer %i\n") else {
            return;
        };
        let place = usize::try_from(call.whole(1)).ok();
        if let Some(Some(text)) = place.and_then(|x| list.texts.get(x)) {
            call.return_text(text.text());
        }
    }
}

/// `void bufstr_set(float list, float place, string text)`: sets a text.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_bufstr_set(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let call = call!(prog, "VM_bufstr_set", 3);
        let Some(list) = list!(call, 0, c"VM_bufstr_set: invalid buffer %i\n") else {
            return;
        };
        let place = call.whole(1);
        match usize::try_from(place) {
            Ok(x) if place < MOST => {
                list.set(call.pool(FILE), x, Some(call.text(2)));
                list.trim();
            }
            _ => warning!(call, c"VM_bufstr_set: invalid string index %i\n", place),
        }
    }
}

/// `float bufstr_add(float list, string text, float order)`: adds a text at the first free place,
/// or at the end if `order` isn't 0. Returns the place.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_bufstr_add(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_bufstr_add", 3);
        call.return_number(-1.0);
        let Some(list) = list!(call, 0, c"VM_bufstr_add: invalid buffer %i\n") else {
            return;
        };
        if call.text_number(1) == 0 {
            let number = call.whole(0);
            let format = c"VM_bufstr_add: can not add an empty string to buffer %i\n";
            warning!(call, format, number);
            return;
        }
        let free = if call.whole(2) == 0 {
            list.texts.iter().position(Option::is_none)
        } else {
            None
        };
        let place = free.unwrap_or(list.texts.len());
        list.set(call.pool(FILE), place, Some(call.text(1)));
        call.return_number(place as f32);
    }
}

/// `void bufstr_free(float list, float place)`: removes a text.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_bufstr_free(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let call = call!(prog, "VM_bufstr_free", 2);
        let Some(list) = list!(call, 0, c"VM_bufstr_free: invalid buffer %i\n") else {
            return;
        };
        let place = call.whole(1);
        let Ok(x) = usize::try_from(place) else {
            warning!(call, c"VM_bufstr_free: invalid string index %i\n", place);
            return;
        };
        if let Some(text) = list.texts.get_mut(x) {
            *text = None;
        }
        list.trim();
    }
}

/// The next line of a file without its end, or `None` at the end of the file. What doesn't fit is
/// left out.
///
/// As in C, a file that ends with `\r` has another line, with the byte 255.
fn next_line<'a>(file: &mut OpenFile, line: &'a mut [u8; LONGEST]) -> Option<&'a CStr> {
    let mut length = 0;
    let mut next = loop {
        match file.byte() {
            Some(x) if x != b'\r' && x != b'\n' => {
                if length < LONGEST - 1 {
                    line[length] = x;
                    length += 1;
                }
            }
            end => break end,
        }
    };
    line[length] = 0;
    if next == Some(b'\r') {
        next = file.byte();
        if next != Some(b'\n') {
            file.put_back(next.unwrap_or(255));
        }
    }
    if next.is_none() && length == 0 {
        return None;
    }
    CStr::from_bytes_until_nul(line).ok()
}

/// `float buf_loadfile(string name, float list)`: appends the lines of a file to a list. Returns 1,
/// or 0 if there is no such file or list.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_loadfile(prog: *mut Program) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let mut call = call!(prog, "VM_buf_loadfile", 2);
        let name = call.text(0).as_ptr();
        let open = |format: &CStr| {
            let mut path = [0; PATH];
            engine::dpsnprintf(path.as_mut_ptr(), PATH, format.as_ptr(), name);
            OpenFile::open(path.as_ptr())
        };
        let Some(mut file) = open(c"data/%s").or_else(|| open(c"%s")) else {
            if developer_extra.integer != 0 {
                warning!(call, c"VM_buf_loadfile: failed to open file %s\n", name);
            }
            call.return_number(0.0);
            return;
        };
        let Some(list) = call.lists().take(call.whole(1) as usize) else {
            // Before the message, which may not find anything that has to be dropped.
            drop(file);
            let number = call.whole(1);
            warning!(call, c"VM_buf_loadfile: invalid buffer %i\n", number);
            call.return_number(0.0);
            return;
        };
        let mut line = [0; LONGEST];
        while let Some(line) = next_line(&mut file, &mut line) {
            let end = list.texts.len();
            list.set(call.pool(FILE), end, Some(line));
        }
        call.return_number(1.0);
    }
}

/// `float buf_writefile(float file, float list, float start, float count)`: writes texts of a list
/// to an open file, each with an end of line. The last two arguments are optional. Returns whether
/// it could, but nothing if the file is wrong.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_writefile(prog: *mut Program) {
    // SAFETY: the caller guarantees this, and only open files are in the list of files.
    unsafe {
        let mut call = call!(prog, "VM_buf_writefile", 2 to 4);
        let number = call.whole(0);
        let Some(place) = usize::try_from(number).ok().filter(|&x| x < OPEN_FILES) else {
            warning!(call, c"VM_buf_writefile: invalid file handle %i\n", number);
            return;
        };
        let file = (*prog).files[0][place];
        if file.is_null() {
            let format = c"VM_buf_writefile: no such file handle %i (or file has been closed)\n";
            warning!(call, format, number);
            return;
        }
        let Some(list) = list!(call, 1, c"VM_buf_writefile: invalid buffer %i\n") else {
            call.return_number(0.0);
            return;
        };

        let start = if call.count() > 2 { call.whole(2) } else { 0 };
        let rest = usize::try_from(start)
            .ok()
            .and_then(|x| list.texts.get(x..));
        let Some(rest) = rest.filter(|x| !x.is_empty()) else {
            warning!(
                call,
                c"VM_buf_writefile: wrong start string index %i\n",
                start
            );
            call.return_number(0.0);
            return;
        };
        let count = if call.count() > 3 {
            let count = call.whole(3);
            let Ok(count) = usize::try_from(count) else {
                warning!(call, c"VM_buf_writefile: wrong strings count %i\n", count);
                call.return_number(0.0);
                return;
            };
            count
        } else {
            rest.len()
        };
        for text in rest.iter().take(count).flatten() {
            let text = text.text();
            if !text.is_empty() {
                FS_Write(file, text.as_ptr().cast(), text.count_bytes());
            }
            FS_Write(file, c"\n".as_ptr().cast(), 1);
        }
        call.return_number(1.0);
    }
}

/// The rule in an argument, and what to compare with, which is the first argument of both. 0 is
/// the rule that the pattern needs. Gives the number if there is no such rule.
fn rule<'a>(call: &'a Call, function: &CStr) -> Result<(Rule, &'a [u8]), c_int> {
    let number = call.whole(2);
    if !(0..=5).contains(&number) {
        return Err(number);
    }
    let pattern = call.text(1).to_bytes();
    let rule = match number {
        0 => {
            let part = &pattern[..pattern.len().min(LONGEST - 1)];
            if part.len() < pattern.len() {
                cut_off(part, function);
            }
            return Ok(Rule::detect(part));
        }
        1 => Rule::Whole,
        2 => Rule::Start,
        3 => Rule::End,
        4 => Rule::Anywhere,
        _ => Rule::Pattern,
    };
    Ok((rule, pattern))
}

/// `float bufstr_find(float list, string pattern, float rule, float start, float step)`: the first
/// place with a text that fits, or -1. The last two arguments are optional.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_bufstr_find(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_bufstr_find", 3 to 5);
        call.return_number(-1.0);
        let Some(list) = list!(call, 0, c"VM_bufstr_find: invalid buffer %i\n") else {
            return;
        };
        let (rule, pattern) = match rule(&call, c"VM_bufstr_find") {
            Ok(rule) => rule,
            Err(number) => {
                warning!(call, c"VM_bufstr_find: invalid match rule %i\n", number);
                return;
            }
        };
        let start = if call.count() > 3 { call.whole(3) } else { 0 };
        let step = if call.count() > 4 { call.whole(4) } else { 1 };
        let mut places = core::iter::successors(Some(start), |x| {
            (step != 0).then(|| x.checked_add(step)).flatten()
        })
        .map_while(|x| Some((x, list.texts.get(usize::try_from(x).ok()?)?)));
        let found = places.find(|(_, text)| {
            text.as_ref()
                .is_some_and(|x| rule.applies(x.text().to_bytes(), pattern))
        });
        if let Some((place, _)) = found {
            call.return_number(place as f32);
        }
    }
}

/// `float matchpattern(string text, string pattern, float rule, float start)`: whether a text fits,
/// from an optional place on, but at least its last character.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_matchpattern(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut call = call!(prog, "VM_matchpattern", 2 to 4);
        let text = call.text(0).to_bytes();
        let (rule, pattern) = match rule(&call, c"VM_matchpattern") {
            Ok(rule) => rule,
            Err(number) => {
                warning!(call, c"VM_matchpattern: invalid match rule %i\n", number);
                return;
            }
        };
        let start = if call.count() > 3 {
            // Negative numbers become large ones, and those that are too large 0.
            let start = call.number(3);
            let start = if start < 9e18 { start as i64 as u32 } else { 0 };
            (start as usize).min(text.len().saturating_sub(1))
        } else {
            0
        };
        let fits = rule.applies(&text[start..], pattern);
        call.return_number(fits.into());
    }
}

/// `void buf_cvarlist(float list, string part, string other)`: replaces the texts of a list by the
/// names of all settings that start with a text, or that a pattern describes, without those for
/// which the same is true of an optional other text.
///
/// # Safety
///
/// `prog` must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn VM_buf_cvarlist(prog: *mut Program) {
    // SAFETY: the caller guarantees this. The settings and their names don't change meanwhile.
    unsafe {
        let call = call!(prog, "VM_buf_cvarlist", 2 to 3);
        // The message is wrong in C, too.
        let Some(list) = list!(call, 0, c"VM_bufstr_free: invalid buffer %i\n") else {
            return;
        };
        let wanted = call.text(1).to_bytes();
        let other = if call.count() == 3 {
            call.text(2).to_bytes()
        } else {
            b""
        };
        let fits = |name: &CStr, part: &[u8]| {
            if part.contains(&b'*') || part.contains(&b'?') {
                rule::matches(name.to_bytes(), part)
            } else {
                name.to_bytes().starts_with(part)
            }
        };
        let first = *engine::Bridge_CommandSettings((*prog).console).settings;
        let names = || {
            core::iter::successors(first.as_ref(), |x| x.next.as_ref())
                .map(|x| CStr::from_ptr(x.name))
                .filter(|x| fits(x, wanted) && (other.is_empty() || !fits(x, other)))
        };
        list.texts.clear();
        let pool = call.pool(FILE);
        list.texts.set_space(pool, names().count());
        for (place, name) in names().enumerate() {
            list.set(pool, place, Some(name));
        }
    }
}
