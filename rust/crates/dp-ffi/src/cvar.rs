//! Replaces `cvar.c`; declared in `cvar.h`.
//!
//! The settings, which are called cvars. Other files have them as `cvar_t` and read the
//! values without asking, so they stay where they are, in a list that is sorted by name. A
//! table of hashes finds them faster. Only the main thread uses all of this.

// The names of functions that are exported can have any case.
#![cfg_attr(feature = "oracle", allow(non_snake_case))]

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::iter;
use core::mem::offset_of;
use core::ptr;

use dp_physics::whole;
use dp_text::pattern;
use dp_text::setting;

pub use crate::engine::Setting;
use crate::engine::{self, zonemempool};

const FILE: &CStr = c"cvar.rs";

/// `CVAR_HASHSIZE`
const HASHES: usize = 65536;
/// `MAX_INPUTLINE`: how long the text of a command can be.
const LONGEST: usize = 16384;

// `CF_...`: what a setting is for, and how it may change.
const READONLY: c_uint = 1 << 6;
const NOTIFY: c_uint = 1 << 7;
const USERINFO: c_uint = 1 << 9;
const PERSISTENT: c_uint = 1 << 10;
const PRIVATE: c_uint = 1 << 11;
const REGISTERED: c_uint = 1 << 29;
const DEFAULTSET: c_uint = 1 << 30;
const ALLOCATED: c_uint = 1 << 31;
/// Any setting that is for something.
const ANY: c_uint = !0;

/// `cvar_hash_t`: a name with a certain hash.
#[repr(C)]
#[derive(Debug)]
pub struct Link {
    setting: *mut Setting,
    next: *mut Link,
}

/// `cvar_state_t`: all settings that a source of commands can use.
#[repr(C)]
#[derive(Debug)]
pub struct Settings {
    first: *mut Setting,
    links: [*mut Link; HASHES],
}

impl Settings {
    const fn new() -> Self {
        Self {
            first: ptr::null_mut(),
            links: [ptr::null_mut(); HASHES],
        }
    }
}

/// The settings of the engine, and of the user and the game.
#[unsafe(no_mangle)]
pub static mut cvars_all: Settings = Settings::new();

/// For commands that come from a client, which can't use settings.
#[unsafe(no_mangle)]
pub static mut cvars_null: Settings = Settings::new();

/// The sizes and offsets that the C compiler has to agree with.
#[doc(hidden)]
pub const LAYOUT: [usize; 18] = [
    size_of::<Setting>(),
    offset_of!(Setting, name),
    offset_of!(Setting, string),
    offset_of!(Setting, description),
    offset_of!(Setting, integer),
    offset_of!(Setting, value),
    offset_of!(Setting, default),
    offset_of!(Setting, callback),
    offset_of!(Setting, aliases),
    offset_of!(Setting, aliases_size),
    offset_of!(Setting, initial),
    offset_of!(Setting, definitions),
    offset_of!(Setting, texts),
    offset_of!(Setting, next),
    size_of::<Settings>(),
    offset_of!(Settings, links),
    size_of::<Link>(),
    offset_of!(Link, next),
];

const NO_DESCRIPTION: &CStr = c"custom cvar";
const EMPTY: *const c_char = c"".as_ptr();

/// The description of settings without one. Other files compare this pointer.
#[unsafe(no_mangle)]
pub static mut cvar_dummy_description: *const c_char = NO_DESCRIPTION.as_ptr();

/// `settingsview_t` in `rust/bridge_common.c`.
#[repr(C)]
struct View {
    settings: *mut Settings,
    /// Which of them the source of the command can use.
    flags: c_uint,
}

/// `programfield_t` in `rust/bridge_common.c`: a global variable of a QuakeC program.
#[repr(C)]
struct Global {
    program: *mut c_void,
    kind: c_int,
    /// Three numbers for a vector.
    value: *mut f32,
}

// `etype_t`
const TEXT: c_int = 1;
const NUMBER: c_int = 2;
const VECTOR: c_int = 3;

unsafe extern "C" {
    /// Commands from this computer.
    static mut cmd_local: *mut c_void;
    /// Memory for a short time.
    static mut tempmempool: *mut c_void;

    fn Cmd_Exists(command: *mut c_void, name: *const c_char) -> bool;
    fn Cmd_QuoteString(
        out: *mut c_char,
        size: usize,
        text: *const c_char,
        special: *const c_char,
        put_quotes: bool,
    ) -> bool;
    fn FS_Printf(file: *mut c_void, format: *const c_char, ...) -> c_int;
    fn SV_BroadcastPrintf(format: *const c_char, ...);
    /// Tells the server something about the player.
    fn CL_SetInfo(
        key: *const c_char,
        value: *const c_char,
        send: bool,
        allow_star_key: bool,
        allow_model: bool,
        quiet: bool,
    );
    /// Replaces a text that a program can use, or adds one. Returns `text`.
    fn PRVM_ChangeEngineString(
        program: *mut c_void,
        number: c_int,
        text: *const c_char,
    ) -> *const c_char;

    // These are in `rust/bridge_common.c`.
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
    fn Bridge_CommandSettings(command: *mut c_void) -> View;
    /// Whether a server runs that tells players about changes.
    fn Bridge_ServerTellsChanges() -> bool;
    /// The name of a program, or null if it isn't loaded.
    fn Bridge_LoadedProgram(index: c_int) -> *const c_char;
    fn Bridge_ProgramGlobal(index: c_int, definition: c_int) -> Global;
}

/// `Con_Printf`, or another function of this kind.
macro_rules! print {
    ($function:ident, $format:literal $(, $value:expr)*) => {
        engine::$function($format.as_ptr() $(, $value)*)
    };
}

/// Whether to print what happens to settings.
fn is_talkative() -> bool {
    // SAFETY: a setting of the engine.
    unsafe { engine::developer_extra.integer != 0 }
}

/// Which part of the table has a name.
fn hash(name: &CStr) -> usize {
    dp_hash::crc16::checksum(name.to_bytes()).into()
}

/// A copy of a text in the engine's memory.
fn copy(text: &CStr) -> *mut c_char {
    let bytes = text.to_bytes_with_nul();
    // SAFETY: the pool always exists, and there is enough space.
    unsafe {
        let place = engine::allocate(zonemempool, bytes.len(), FILE, line!()).cast::<u8>();
        place.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        place.cast()
    }
}

/// Frees a text from [`copy`], or something else with this pool. Null is allowed.
///
/// # Safety
///
/// Nothing may use it afterwards.
unsafe fn free<T>(data: *const T) {
    if !data.is_null() {
        // SAFETY: the caller guarantees this.
        unsafe { engine::free(data.cast_mut().cast(), FILE, line!()) };
    }
}

/// The settings from `first` on.
///
/// # Safety
///
/// It must be null or a setting from a list, which stays the same while this is used, except
/// for a setting that was already returned.
unsafe fn list(first: *mut Setting) -> impl Iterator<Item = *mut Setting> {
    let mut next = first;
    iter::from_fn(move || {
        let setting = next;
        // SAFETY: the caller guarantees this.
        next = unsafe { setting.as_ref()? }.next;
        Some(setting)
    })
}

/// The other names of a setting.
///
/// # Safety
///
/// The setting must exist, and not get other names while this is used.
unsafe fn aliases<'a>(setting: *const Setting) -> impl Iterator<Item = &'a CStr> {
    // SAFETY: the caller guarantees this.
    let mut next = unsafe { (*setting).aliases };
    iter::from_fn(move || {
        // SAFETY: as above. There is a null pointer at the end.
        unsafe {
            if next.is_null() || (*next).is_null() {
                return None;
            }
            let alias = CStr::from_ptr(*next);
            next = next.add(1);
            Some(alias)
        }
    })
}

/// The name of a setting.
///
/// # Safety
///
/// The setting must exist while this is used.
unsafe fn name_of<'a>(setting: *const Setting) -> &'a CStr {
    // SAFETY: the caller guarantees this.
    unsafe { CStr::from_ptr((*setting).name) }
}

/// The pointer to the link with this name, if the setting has one of these flags.
///
/// # Safety
///
/// `settings` must be complete, and nothing may change them while the result is used.
unsafe fn find_link(settings: *mut Settings, name: &CStr, flags: c_uint) -> Option<*mut *mut Link> {
    // SAFETY: the caller guarantees this. There are enough hashes for any number.
    unsafe {
        let mut place = (&raw mut (*settings).links)
            .cast::<*mut Link>()
            .add(hash(name));
        while !(*place).is_null() {
            let link = *place;
            let setting = (*link).setting;
            if (*setting).flags & flags != 0
                && (name_of(setting) == name || aliases(setting).any(|alias| alias == name))
            {
                return Some(place);
            }
            place = &raw mut (*link).next;
        }
        None
    }
}

/// The pointer to a link of this setting that was added with this name.
///
/// # Safety
///
/// As for [`find_link`].
unsafe fn link_to(
    settings: *mut Settings,
    name: &CStr,
    setting: *const Setting,
) -> Option<*mut *mut Link> {
    // SAFETY: the caller guarantees this. There are enough hashes for any number.
    unsafe {
        let mut place = (&raw mut (*settings).links)
            .cast::<*mut Link>()
            .add(hash(name));
        while !(*place).is_null() && !ptr::eq((**place).setting, setting) {
            place = &raw mut (**place).next;
        }
        (!(*place).is_null()).then_some(place)
    }
}

/// The setting with this name, or null.
///
/// # Safety
///
/// As for [`find_link`].
unsafe fn find(settings: *mut Settings, name: &CStr, flags: c_uint) -> *mut Setting {
    // SAFETY: the caller guarantees this.
    unsafe { find_link(settings, name, flags).map_or(ptr::null_mut(), |link| (**link).setting) }
}

/// Finds a setting by one of its names. Returns null if there is none with one of these
/// flags.
///
/// # Safety
///
/// Only the main thread may call this and the functions below. `cvars` must be complete, here
/// and below, and `var_name` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_FindVar(
    cvars: *mut Settings,
    var_name: *const c_char,
    neededflags: c_uint,
) -> *mut Setting {
    // SAFETY: the caller guarantees this.
    unsafe { find(cvars, CStr::from_ptr(var_name), neededflags) }
}

/// Finds the next setting after one with this name, or the first one if that is empty.
///
/// # Safety
///
/// `prev_var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_FindVarAfter(
    cvars: *mut Settings,
    prev_var_name: *const c_char,
    neededflags: c_uint,
) -> *mut Setting {
    // SAFETY: the caller guarantees this.
    unsafe {
        let name = CStr::from_ptr(prev_var_name);
        let first = if name.is_empty() {
            (*cvars).first
        } else {
            match find(cvars, name, neededflags) {
                before if before.is_null() => return before,
                before => (*before).next,
            }
        };
        (list(first).find(|&setting| (*setting).flags & neededflags != 0))
            .unwrap_or(ptr::null_mut())
    }
}

/// The value of a setting, or `def` if there is none.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_VariableValueOr(
    cvars: *mut Settings,
    var_name: *const c_char,
    def: f32,
    neededflags: c_uint,
) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe {
        let setting = Cvar_FindVar(cvars, var_name, neededflags);
        if setting.is_null() {
            return def;
        }
        engine::atof((*setting).string) as f32
    }
}

/// The value of a setting, or 0 if there is none.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_VariableValue(
    cvars: *mut Settings,
    var_name: *const c_char,
    neededflags: c_uint,
) -> f32 {
    // SAFETY: the caller guarantees this.
    unsafe { Cvar_VariableValueOr(cvars, var_name, 0.0, neededflags) }
}

/// The value of a setting as it was entered, or `def` if there is none.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_VariableStringOr(
    cvars: *mut Settings,
    var_name: *const c_char,
    def: *const c_char,
    neededflags: c_uint,
) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe {
        let setting = Cvar_FindVar(cvars, var_name, neededflags);
        setting.as_ref().map_or(def, |setting| setting.string)
    }
}

/// The same, or an empty string.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_VariableString(
    cvars: *mut Settings,
    var_name: *const c_char,
    neededflags: c_uint,
) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe { Cvar_VariableStringOr(cvars, var_name, EMPTY, neededflags) }
}

/// The default value of a setting, or an empty string.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_VariableDefString(
    cvars: *mut Settings,
    var_name: *const c_char,
    neededflags: c_uint,
) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe {
        let setting = Cvar_FindVar(cvars, var_name, neededflags);
        setting.as_ref().map_or(EMPTY, |setting| setting.default)
    }
}

/// The description of a setting, or an empty string.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_VariableDescription(
    cvars: *mut Settings,
    var_name: *const c_char,
    neededflags: c_uint,
) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe {
        let setting = Cvar_FindVar(cvars, var_name, neededflags);
        (setting.as_ref()).map_or(EMPTY, |setting| setting.description)
    }
}

/// The names that begin with `partial`, in any case, and the settings that they belong to. If
/// the main name does, the other ones are left out.
///
/// # Safety
///
/// The settings must stay the same while this is used.
unsafe fn completions<'a>(
    settings: *mut Settings,
    partial: &CStr,
    flags: c_uint,
) -> impl Iterator<Item = (*mut Setting, &'a CStr)> {
    let begins = move |name: &CStr| setting::begins_with(name.to_bytes(), partial.to_bytes());
    // SAFETY: the caller guarantees this.
    unsafe {
        (list((*settings).first))
            .filter(move |&setting| (*setting).flags & flags != 0)
            .flat_map(move |setting| {
                let main = Some(name_of(setting)).filter(|name| begins(name));
                let others = aliases(setting).filter(move |alias| main.is_none() && begins(alias));
                main.into_iter()
                    .chain(others)
                    .map(move |name| (setting, name))
            })
    }
}

/// The first name that begins with `partial`, without other names of settings. Returns null
/// if there is none, or if `partial` is empty.
///
/// # Safety
///
/// `partial` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_CompleteVariable(
    cvars: *mut Settings,
    partial: *const c_char,
    neededflags: c_uint,
) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe {
        let partial = CStr::from_ptr(partial);
        if partial.is_empty() {
            return ptr::null();
        }
        (list((*cvars).first))
            .filter(|&setting| (*setting).flags & neededflags != 0)
            .map(|setting| name_of(setting))
            .find(|name| setting::begins_with(name.to_bytes(), partial.to_bytes()))
            .map_or(ptr::null(), CStr::as_ptr)
    }
}

/// How many names begin with `partial`, or 0 if that is empty.
///
/// # Safety
///
/// `partial` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_CompleteCountPossible(
    cvars: *mut Settings,
    partial: *const c_char,
    neededflags: c_uint,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe {
        let partial = CStr::from_ptr(partial);
        if partial.is_empty() {
            return 0;
        }
        completions(cvars, partial, neededflags).count() as c_int
    }
}

/// The names that begin with `partial`, and a null pointer after them. The caller frees the
/// list, but not the names.
///
/// # Safety
///
/// `partial` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_CompleteBuildList(
    cvars: *mut Settings,
    partial: *const c_char,
    neededflags: c_uint,
) -> *mut *const c_char {
    // SAFETY: the caller guarantees this. There is space for all names and two null pointers.
    unsafe {
        let names = || completions(cvars, CStr::from_ptr(partial), neededflags);
        let count = names().count();
        let size = (count + 2) * size_of::<*const c_char>();
        let out: *mut *const c_char = engine::allocate(tempmempool, size, FILE, line!()).cast();
        for (i, (_, name)) in names().enumerate() {
            out.add(i).write(name.as_ptr());
        }
        out.add(count).write(ptr::null());
        out
    }
}

/// Prints the value and the default value of a setting, and with `full` its description.
/// `name` can be one of its other names.
///
/// # Safety
///
/// `cvar` must be a complete setting and `name` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_PrintHelp(cvar: *mut Setting, name: *const c_char, full: bool) {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        let setting = &*cvar;
        if name_of(cvar) == CStr::from_ptr(name) {
            print!(Con_Printf, c"^3%s^7", name);
        } else {
            print!(Con_Printf, c"^6%s^7 (alias of ^3%s^7)", name, setting.name);
        }
        let value = if setting.flags & PRIVATE != 0 {
            c"********".as_ptr()
        } else {
            setting.string
        };
        print!(
            Con_Printf,
            c" is \"%s^7\" [\"%s^7\"]", value, setting.default
        );
        if full {
            print!(Con_Printf, c" %s", setting.description);
        }
        engine::Con_Print(c"\n".as_ptr());
    }
}

/// Prints all settings whose names begin with `partial`.
///
/// # Safety
///
/// `partial` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_CompleteCvarPrint(
    cvars: *mut Settings,
    partial: *const c_char,
    neededflags: c_uint,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        for (setting, name) in completions(cvars, CStr::from_ptr(partial), neededflags) {
            Cvar_PrintHelp(setting, name.as_ptr(), true);
        }
    }
}

/// The programs that have the value of a setting in a global variable, and which one it is.
fn users(setting: &Setting) -> impl Iterator<Item = (usize, *const c_char)> {
    let definitions = setting.definitions;
    (0..definitions.len()).filter_map(move |index| {
        // SAFETY: there are so many programs.
        let program = unsafe { Bridge_LoadedProgram(index as c_int) };
        (!program.is_null() && definitions[index] >= 0).then_some((index, program))
    })
}

/// Writes the value of a setting to the programs that have it.
///
/// # Safety
///
/// `setting` must be complete.
unsafe fn update_programs(setting: *mut Setting) {
    // SAFETY: the caller guarantees this. A program that is loaded has the variable, with
    // space for its kind.
    unsafe {
        for (index, _) in users(&*setting) {
            let global = Bridge_ProgramGlobal(index as c_int, (*setting).definitions[index]);
            let text = (*setting).string;
            match global.kind {
                NUMBER => *global.value = (*setting).value,
                VECTOR => {
                    let mut vector = [0.0; 3];
                    let words = setting::words(CStr::from_ptr(text).to_bytes());
                    for (number, place) in vector.iter_mut().zip(words) {
                        *number = engine::atof(text.add(place)) as f32;
                    }
                    global.value.cast::<[f32; 3]>().write_unaligned(vector);
                }
                TEXT => {
                    let number = (*setting).texts[index];
                    PRVM_ChangeEngineString(global.program, number, text);
                    global.value.cast::<c_int>().write((*setting).texts[index]);
                }
                _ => {}
            }
        }
    }
}

/// Writes all values to the programs that have them, after a saved game was loaded.
///
/// # Safety
///
/// `cvars` must be complete.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Cvar_UpdateAllAutoCvars(cvars: *mut Settings) {
    // SAFETY: the caller guarantees this.
    unsafe { list((*cvars).first).for_each(|setting| update_programs(setting)) };
}

/// Calls what has to happen after a change.
///
/// # Safety
///
/// `var` must be null or a complete setting.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Cvar_Callback(var: *mut Setting) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if var.is_null() {
            engine::Con_Print(c"^3Cvar_Callback: var == NULL\n".as_ptr());
        } else if let Some(callback) = (*var).callback {
            callback(var);
        }
    }
}

/// Sets the numbers of a setting to what its text says.
///
/// # Safety
///
/// `setting` must be complete.
unsafe fn read_number(setting: *mut Setting) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*setting).value = engine::atof((*setting).string) as f32;
        (*setting).integer = whole((*setting).value);
    }
}

/// Changes a setting, and tells everything that has to know.
///
/// # Safety
///
/// `setting` must be complete and in the engine's memory. `value` must be a string, and can
/// be the setting's own.
unsafe fn change(setting: *mut Setting, value: *const c_char) {
    // SAFETY: the caller guarantees this. The old text is only freed after the new one was
    // copied, and there is as much space as before if the length is the same.
    unsafe {
        let old = (*setting).string;
        let (before, text) = (CStr::from_ptr(old), CStr::from_ptr(value));
        if before != text {
            let length = text.count_bytes();
            if before.count_bytes() == length {
                old.cast_mut().copy_from(value, length + 1);
            } else {
                (*setting).string = copy(text);
                free(old);
            }
            read_number(setting);
            if (*setting).flags & NOTIFY != 0 && Bridge_ServerTellsChanges() {
                let format = c"\x03^3Server cvar \"%s\" changed to \"%s\"\n";
                SV_BroadcastPrintf(format.as_ptr(), (*setting).name, (*setting).string);
            }
            if (*setting).flags & USERINFO != 0 {
                let (name, value) = ((*setting).name, (*setting).string);
                CL_SetInfo(name, value, true, false, false, false);
            }
            update_programs(setting);
        }
        Cvar_Callback(setting);
    }
}

/// Changes a setting. Prints a warning if it isn't registered.
///
/// # Safety
///
/// `var` must be null or a complete setting, and `value` a string.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Cvar_SetQuick(var: *mut Setting, value: *const c_char) {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        if var.is_null() {
            engine::Con_Print(c"^3Cvar_SetQuick: var == NULL\n".as_ptr());
            return;
        }
        let setting = &*var;
        if setting.flags & (REGISTERED | ALLOCATED) == 0 {
            let format =
                c"^3Warning: Cvar_SetQuick() cannot set unregistered cvar \"%s\"\n".as_ptr();
            engine::Con_Printf(format, setting.name);
            return;
        }
        if is_talkative() {
            let format = c"Cvar_SetQuick({\"%s\", \"%s\", %i, \"%s\"}, \"%s\");\n".as_ptr();
            let (name, flags) = (setting.name, setting.flags);
            engine::Con_DPrintf(format, name, setting.string, flags, setting.default, value);
        }
        change(var, value);
    }
}

/// Changes a setting by its name. Prints a warning if there is none.
///
/// # Safety
///
/// `var_name` and `value` must be strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_Set(
    cvars: *mut Settings,
    var_name: *const c_char,
    value: *const c_char,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let setting = Cvar_FindVar(cvars, var_name, ANY);
        if setting.is_null() {
            print!(Con_Printf, c"^3Cvar_Set: variable %s not found\n", var_name);
            return;
        }
        Cvar_SetQuick(setting, value);
    }
}

/// Calls something with a number as a text. Whole numbers have no decimals.
fn with_text(value: f32, call: impl FnOnce(*const c_char)) {
    // The longest number has 39 digits, a sign, a point and 6 decimals.
    let mut text = [0; 64];
    let buffer = text.as_mut_ptr();
    // SAFETY: this ends with 0, and the formats fit the numbers.
    unsafe {
        if whole(value) as f32 == value {
            engine::dpsnprintf(buffer, text.len(), c"%i".as_ptr(), whole(value));
        } else {
            engine::dpsnprintf(buffer, text.len(), c"%f".as_ptr(), f64::from(value));
        }
    }
    call(buffer);
}

/// Changes a setting to a number.
///
/// # Safety
///
/// `var` must be null or a complete setting.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Cvar_SetValueQuick(var: *mut Setting, value: f32) {
    // SAFETY: the caller guarantees this.
    with_text(value, |text| unsafe { Cvar_SetQuick(var, text) });
}

/// Changes a setting to a number, by its name.
///
/// # Safety
///
/// `var_name` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_SetValue(cvars: *mut Settings, var_name: *const c_char, value: f32) {
    // SAFETY: the caller guarantees this.
    with_text(value, |text| unsafe { Cvar_Set(cvars, var_name, text) });
}

/// Whether this program has settings with these flags: a dedicated server has none that are
/// only for the client.
fn is_used(flags: c_uint) -> bool {
    // SAFETY: the engine makes this before it registers settings.
    flags & unsafe { Bridge_CommandSettings(cmd_local) }.flags != 0
}

/// Sets what is called after each change of a setting.
///
/// # Safety
///
/// `variable` must be null or a complete setting.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_RegisterCallback(
    variable: *mut Setting,
    callback: Option<unsafe extern "C" fn(*mut Setting)>,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if variable.is_null() {
            engine::Con_Print(c"^3Cvar_RegisterCallback: var == NULL\n".as_ptr());
        } else if is_used((*variable).flags) {
            (*variable).callback = callback;
        } else if is_talkative() {
            let format = c"^6Cvar_RegisterCallback: rejecting cvar \"%s\"\n".as_ptr();
            engine::Con_DPrintf(format, (*variable).name);
        }
    }
}

/// Adds a name to the table.
///
/// # Safety
///
/// `settings` must be complete, and `setting` must stay where it is.
unsafe fn add_link(settings: *mut Settings, name: &CStr, setting: *mut Setting) {
    // SAFETY: the caller guarantees this, and there is enough memory for a link.
    unsafe {
        let link: *mut Link =
            engine::allocate(zonemempool, size_of::<Link>(), FILE, line!()).cast();
        let first = (&raw mut (*settings).links)
            .cast::<*mut Link>()
            .add(hash(name));
        link.write(Link {
            setting,
            next: *first,
        });
        *first = link;
    }
}

/// Adds another name to a setting, unless a command has it.
///
/// # Safety
///
/// `variable` must be registered, and `name` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_RegisterVirtual(variable: *mut Setting, name: *const c_char) {
    // SAFETY: the caller guarantees this, and the formats fit the values. The list of names
    // gets space for one more and the null pointer, and what is new is cleared.
    unsafe {
        if !is_used((*variable).flags) {
            if is_talkative() {
                let format =
                    c"^6Cvar_RegisterVirtual: rejecting cvar \"%s\" alias \"%s\"\n".as_ptr();
                engine::Con_DPrintf(format, (*variable).name, name);
            }
            return;
        }
        let alias = CStr::from_ptr(name);
        if alias.is_empty() {
            print!(
                Con_Printf,
                c"^3Cvar_RegisterVirtual: invalid virtual cvar name\n"
            );
            return;
        }
        if Cmd_Exists(cmd_local, name) {
            print!(
                Con_Printf,
                c"^3Cvar_RegisterVirtual: %s is a command\n", name
            );
            return;
        }
        // C also looks for a setting with this name, but never finds one (see
        // `KNOWN_BUGS.md`).

        let known = (*variable).aliases_size as usize;
        let size = (known + 2) * size_of::<*mut c_char>();
        let old = (*variable).aliases;
        let new: *mut *mut c_char =
            engine::reallocate(zonemempool, old.cast(), size, FILE, line!()).cast();
        new.add(known).write(copy(alias));
        (*variable).aliases = new;
        (*variable).aliases_size += 1;
        add_link(&raw mut cvars_all, alias, variable);
    }
}

/// Adds a setting to the list and to the table.
///
/// # Safety
///
/// `settings` must be complete. `setting` must have a name, and stay where it is.
unsafe fn add(settings: *mut Settings, setting: *mut Setting) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let name = name_of(setting);
        let mut place = &raw mut (*settings).first;
        while !(*place).is_null() && name_of(*place) < name {
            place = &raw mut (**place).next;
        }
        (*setting).next = *place;
        *place = setting;
        add_link(settings, name, setting);
    }
}

/// The pointer in the list that points to this setting.
///
/// # Safety
///
/// `setting` must be in the list.
unsafe fn place_of(settings: *mut Settings, setting: *mut Setting) -> *mut *mut Setting {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut place = &raw mut (*settings).first;
        while *place != setting {
            place = &raw mut (**place).next;
        }
        place
    }
}

/// Adds a setting of the engine. One that a user or a game made before gives it its value.
///
/// # Safety
///
/// `variable` must have flags, a name, a value and a description, and stay where it is.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn Cvar_RegisterVariable(variable: *mut Setting) {
    let settings = &raw mut cvars_all;
    // SAFETY: the caller guarantees this, and the formats fit the values. The table has the
    // new setting before the old one is freed.
    unsafe {
        // Not a reference, because this can be the known setting, too.
        let new = variable;
        if !is_used((*new).flags) {
            if is_talkative() {
                let format = c"^2Cvar_RegisterVariable: rejecting cvar \"%s\"\n".as_ptr();
                engine::Con_DPrintf(format, (*new).name);
            }
            return;
        }
        if is_talkative() {
            let format = c"Cvar_RegisterVariable({\"%s\", \"%s\", %i});\n".as_ptr();
            engine::Con_DPrintf(format, (*new).name, (*new).string, (*new).flags);
        }

        if let Some(link) = find_link(settings, CStr::from_ptr((*new).name), ANY) {
            let known = (**link).setting;
            let old = known;
            if (*old).flags & ALLOCATED == 0 {
                let format = c"Can't register variable %s, already defined\n".as_ptr();
                engine::Con_DPrintf(format, (*new).name);
                return;
            }
            if is_talkative() {
                let format =
                    c"...  replacing existing allocated cvar {\"%s\", \"%s\", %i}\n".as_ptr();
                engine::Con_DPrintf(format, (*old).name, (*old).string, (*old).flags);
            }
            (*new).flags &= !ALLOCATED;
            ((*new).string, (*new).default) = ((*old).string, (*old).default);
            ((*new).definitions, (*new).texts) = ((*old).definitions, (*old).texts);
            (*new).next = (*old).next;
            read_number(variable);
            ((*new).aliases, (*new).aliases_size) = ((*old).aliases, (*old).aliases_size);
            *place_of(settings, known) = variable;
            (**link).setting = variable;
            for name in iter::once(name_of(known)).chain(aliases(known)) {
                while let Some(link) = link_to(settings, name, known) {
                    (**link).setting = variable;
                }
            }
            free((*known).name);
            free(known);
            return;
        }

        if Cmd_Exists(cmd_local, (*new).name) {
            let format = c"^3Cvar_RegisterVariable: %s is a command\n".as_ptr();
            engine::Con_Printf(format, (*new).name);
            return;
        }
        (*new).name = copy(CStr::from_ptr((*new).name));
        (*new).string = copy(CStr::from_ptr((*new).string));
        prepare(variable);
        (*variable).flags |= REGISTERED;
        add(settings, variable);
    }
}

/// Sets what every new setting has: the default value, the numbers, and nothing else.
///
/// # Safety
///
/// `setting` must have a value.
unsafe fn prepare(setting: *mut Setting) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*setting).default = copy(CStr::from_ptr((*setting).string));
        (*setting).aliases = ptr::null_mut();
        (*setting).aliases_size = 0;
        (*setting).initial = ptr::null();
        (*setting).definitions = [-1; 3];
        read_number(setting);
    }
}

/// Changes a setting, or makes it. Returns null if that didn't work, because a command has
/// this name.
///
/// # Safety
///
/// `name` and `value` must be strings, and `newdescription` one or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_Get(
    cvars: *mut Settings,
    name: *const c_char,
    value: *const c_char,
    flags: c_uint,
    newdescription: *const c_char,
) -> *mut Setting {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        if is_talkative() {
            let format = c"Cvar_Get(\"%s\", \"%s\", %i);\n".as_ptr();
            engine::Con_DPrintf(format, name, value, flags);
        }
        let description = || {
            let text = CStr::from_ptr(newdescription);
            if text.is_empty() {
                cvar_dummy_description
            } else {
                copy(text)
            }
        };

        let known = Cvar_FindVar(cvars, name, ANY);
        if !known.is_null() {
            (*known).flags |= flags;
            change(known, value);
            if !newdescription.is_null() && (*known).flags & ALLOCATED != 0 {
                let new = description();
                free_description(known);
                (*known).description = new;
            }
            return known;
        }

        if *name == 0 {
            print!(Con_Printf, c"^3Cvar_Get: invalid variable name\n");
            return ptr::null_mut();
        }
        if Cmd_Exists(cmd_local, name) {
            print!(Con_Printf, c"^3Cvar_Get: %s is a command\n", name);
            return ptr::null_mut();
        }

        // Cleared memory, in which nothing is invalid.
        let size = size_of::<Setting>();
        let setting: *mut Setting = engine::allocate(zonemempool, size, FILE, line!()).cast();
        (*setting).flags = flags | ALLOCATED;
        (*setting).name = copy(CStr::from_ptr(name));
        (*setting).string = copy(CStr::from_ptr(value));
        (*setting).description = if newdescription.is_null() {
            cvar_dummy_description
        } else {
            description()
        };
        prepare(setting);
        add(cvars, setting);
        setting
    }
}

/// Frees the description of a setting, unless it is the one for all.
///
/// # Safety
///
/// [`Cvar_Get`] must have made the setting. The description has to be replaced.
unsafe fn free_description(setting: *mut Setting) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if (*setting).description != cvar_dummy_description {
            free((*setting).description);
        }
    }
}

/// Deletes a setting that a user or a game made. Returns whether that worked. Prints why not
/// if there is the name of a command.
///
/// # Safety
///
/// `settings` must be complete, and nothing may use the setting afterwards. `name` can belong
/// to it.
unsafe fn delete(settings: *mut Settings, name: &CStr, command: Option<*const c_char>) -> bool {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        let Some(place) = find_link(settings, name, ANY) else {
            if let Some(command) = command {
                let format = c"%s: cvar \"%s\" is not defined.\n".as_ptr();
                engine::Con_Printf(format, command, name.as_ptr());
            }
            return false;
        };
        let link = *place;
        let setting = (*link).setting;
        if (*setting).flags & ALLOCATED == 0 {
            if let Some(command) = command {
                let format = c"^3%s: engine cvar \"%s\" cannot be deleted!\n".as_ptr();
                engine::Con_Printf(format, command, (*setting).name);
            }
            return false;
        }
        let user = users(&*setting).next();
        if let Some((_, program)) = user {
            if let Some(command) = command {
                let format = c"^3%s: unable to delete cvar \"%s\", it is an autocvar used by running %s progs!\n".as_ptr();
                engine::Con_Printf(format, command, (*setting).name, program);
            }
            return false;
        }

        *place_of(settings, setting) = (*setting).next;
        *place = (*link).next;
        for name in iter::once(name_of(setting)).chain(aliases(setting)) {
            while let Some(place) = link_to(settings, name, setting) {
                let link = *place;
                *place = (*link).next;
                free(link);
            }
        }
        for name in aliases(setting) {
            free(name.as_ptr());
        }
        free((*setting).aliases);
        free_description(setting);
        free((*setting).name);
        free((*setting).string);
        free((*setting).default);
        free(setting);
        free(link);
        true
    }
}

/// Whether the user can't change a setting. Prints that, after the name of a command unless
/// that is null.
///
/// # Safety
///
/// `var` must be a complete setting, and `cmd_name` a string or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_Readonly(var: *mut Setting, cmd_name: *const c_char) -> bool {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        if (*var).flags & READONLY == 0 {
            return false;
        }
        engine::Con_Print(c"^3".as_ptr());
        if !cmd_name.is_null() {
            print!(Con_Printf, c"%s: ", cmd_name);
        }
        print!(Con_Printf, c"%s is read-only\n", (*var).name);
        true
    }
}

/// Prints or changes a setting if the command is its name. Returns whether there is one.
///
/// # Safety
///
/// `cmd` must be a source of commands that has read one, here and below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_Command(cmd: *mut c_void) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let view = Bridge_CommandSettings(cmd);
        let name = Bridge_Argument(cmd, 0);
        let setting = Cvar_FindVar(view.settings, name, view.flags);
        if setting.is_null() {
            return false;
        }
        if Bridge_ArgumentCount(cmd) == 1 {
            Cvar_PrintHelp(setting, name, true);
            return true;
        }
        if is_talkative() {
            engine::Con_DPrint(c"Cvar_Command: ".as_ptr());
        }
        if Cvar_Readonly(setting, ptr::null()) {
            return true;
        }
        Cvar_SetQuick(setting, Bridge_Argument(cmd, 1));
        if is_talkative() {
            engine::Con_DPrint(c"\n".as_ptr());
        }
        true
    }
}

/// The settings that a source of commands knows.
///
/// # Safety
///
/// `cmd` must be one, and the list may only change as [`list`] allows.
unsafe fn settings_of(cmd: *mut c_void) -> impl Iterator<Item = *mut Setting> {
    // SAFETY: the caller guarantees this.
    unsafe { list((*Bridge_CommandSettings(cmd).settings).first) }
}

/// Lets [`Cvar_LockDefaults_f`] set all default values again.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_UnlockDefaults(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { settings_of(cmd).for_each(|setting| (*setting).flags &= !DEFAULTSET) };
}

/// Makes the values the default values, unless that was already done.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_LockDefaults_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        for setting in settings_of(cmd).filter(|&setting| (*setting).flags & DEFAULTSET == 0) {
            (*setting).flags |= DEFAULTSET;
            free((*setting).default);
            (*setting).default = copy(CStr::from_ptr((*setting).string));
        }
    }
}

/// Remembers the values for [`Cvar_RestoreInitState`].
///
/// # Safety
///
/// `cvars` must be complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_SaveInitState(cvars: *mut Settings) {
    // SAFETY: the caller guarantees this.
    unsafe {
        list((*cvars).first)
            .filter(|&setting| (*setting).flags & (PERSISTENT | READONLY) == 0)
            .for_each(|setting| (*setting).initial = copy(CStr::from_ptr((*setting).string)));
    }
}

/// Sets all settings to the values that they had when the engine had started, and deletes
/// those that didn't exist then.
///
/// # Safety
///
/// `cvars` must be complete, and nothing may use the deleted ones.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_RestoreInitState(cvars: *mut Settings) {
    // SAFETY: the caller guarantees this, and the formats fit the values. Only the current
    // setting is deleted.
    unsafe {
        for setting in list((*cvars).first) {
            let name = (*setting).name;
            if !(*setting).initial.is_null() {
                let format = c"Cvar_RestoreInitState: Restoring cvar \"%s\"\n".as_ptr();
                engine::Con_DPrintf(format, name);
                // The default values stay. The files that are read next set them again,
                // because another game can have others.
                Cvar_SetQuick(setting, (*setting).initial);
                (*setting).flags &= !DEFAULTSET;
            } else if (*setting).flags & (PERSISTENT | READONLY) == 0 {
                print!(Con_DPrintf, c"Cvar_RestoreInitState: cvar \"%s\"", name);
                if delete(cvars, name_of(setting), None) {
                    engine::Con_DPrint(c"deleted.\n".as_ptr());
                } else {
                    engine::Con_DPrint(c"reset.\n".as_ptr());
                    Cvar_SetQuick(setting, (*setting).default);
                }
            }
        }
    }
}

/// Sets those settings to their default values that have only the given flags out of these.
///
/// # Safety
///
/// As for [`Cvar_Command`].
unsafe fn reset(cmd: *mut c_void, mask: c_uint, flags: c_uint) {
    // SAFETY: the caller guarantees this.
    unsafe {
        // What is called after a change can add settings, so the next one is only known then.
        let mut next = (*Bridge_CommandSettings(cmd).settings).first;
        while let Some(setting) = next.as_ref() {
            if setting.flags & mask == flags {
                Cvar_SetQuick(next, setting.default);
            }
            next = (*next).next;
        }
    }
}

/// Sets all settings to their default values.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_ResetToDefaults_All_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { reset(cmd, PERSISTENT | READONLY, 0) };
}

/// The same for those that aren't saved.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_ResetToDefaults_NoSaveOnly_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { reset(cmd, PERSISTENT | READONLY | Setting::ARCHIVE, 0) };
}

/// The same for those that are saved.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_ResetToDefaults_SaveOnly_f(cmd: *mut c_void) {
    let mask = PERSISTENT | READONLY | Setting::ARCHIVE;
    // SAFETY: the caller guarantees this.
    unsafe { reset(cmd, mask, Setting::ARCHIVE) };
}

/// Writes the commands that set all settings to a file, without those that have their
/// default value.
///
/// # Safety
///
/// `cvars` must be complete, and `f` an open file.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_WriteVariables(cvars: *mut Settings, f: *mut c_void) {
    let mut quoted = [[0; LONGEST]; 2];
    // SAFETY: the caller guarantees this. The function gets the sizes, and the format fits.
    unsafe {
        for setting in list((*cvars).first).map(|setting| &*setting) {
            let is_saved = setting.flags & Setting::ARCHIVE != 0;
            let is_changed = CStr::from_ptr(setting.string) != CStr::from_ptr(setting.default);
            let is_new = setting.flags & (ALLOCATED | DEFAULTSET) == ALLOCATED;
            if !is_saved || !(is_changed || is_new) {
                continue;
            }
            for (out, text) in quoted.iter_mut().zip([setting.name, setting.string]) {
                Cmd_QuoteString(out.as_mut_ptr(), LONGEST, text, c"\"\\$".as_ptr(), false);
            }
            let command = if setting.flags & ALLOCATED != 0 {
                c"seta "
            } else {
                c""
            };
            let format = c"%s\"%s\" \"%s\"\n".as_ptr();
            let [name, value] = &quoted;
            FS_Printf(f, format, command.as_ptr(), name.as_ptr(), value.as_ptr());
        }
    }
}

/// Prints all settings, or those that fit a pattern or begin with a word.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_List_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this. The buffer is large enough for its size, and the
    // formats fit the values.
    unsafe {
        let has_word = Bridge_ArgumentCount(cmd) > 1;
        let word = if has_word {
            Bridge_Argument(cmd, 1)
        } else {
            EMPTY
        };
        let is_pattern = (CStr::from_ptr(word).to_bytes().iter()).any(|c| b"*?".contains(c));
        let mut buffer = [0; 1024];
        let partial = if is_pattern {
            word
        } else {
            let buffer = &raw mut buffer;
            engine::dpsnprintf(buffer.cast(), 1024, c"%s*".as_ptr(), word);
            buffer.cast()
        };

        let options = pattern::Options {
            ignore_case: false,
            separators: b"",
            at_least_one: false,
        };
        let partial = CStr::from_ptr(partial);
        let fits = |name: &CStr| pattern::matches(name.to_bytes(), partial.to_bytes(), options);
        let mut count = 0;
        for setting in settings_of(cmd) {
            for name in iter::once(name_of(setting)).chain(aliases(setting)) {
                if fits(name) {
                    Cvar_PrintHelp(setting, name.as_ptr(), true);
                    count += 1;
                }
            }
        }

        let plural = if count > 1 { c"s" } else { c"" }.as_ptr();
        if is_pattern {
            let format = c"%i cvar%s matching \"%s\"\n".as_ptr();
            engine::Con_Printf(format, count, plural, word);
        } else if has_word {
            let format = c"%i cvar%s beginning with \"%s\"\n".as_ptr();
            engine::Con_Printf(format, count, plural, word);
        } else {
            print!(Con_Printf, c"%i cvar(s)\n", count);
        }
    }
}

/// `set` and `seta`, which only differ in their names and in a flag of the setting.
///
/// # Safety
///
/// As for [`Cvar_Command`].
unsafe fn set(cmd: *mut c_void, command: &CStr, lower: &CStr, flags: c_uint) {
    // SAFETY: the caller guarantees this, and the formats fit the values.
    unsafe {
        let count = Bridge_ArgumentCount(cmd);
        if count < 3 {
            let format = c"%s: wrong number of parameters, usage: %s <variablename> <value> [<description>]\n".as_ptr();
            engine::Con_Printf(format, command.as_ptr(), lower.as_ptr());
            return;
        }
        let view = Bridge_CommandSettings(cmd);
        let [name, value] = [1, 2].map(|number| Bridge_Argument(cmd, number));
        let known = Cvar_FindVar(view.settings, name, ANY);
        if !known.is_null() && Cvar_Readonly(known, command.as_ptr()) {
            return;
        }
        if is_talkative() {
            print!(Con_DPrintf, c"%s: ", command.as_ptr());
        }
        let description = if count > 3 {
            Bridge_Argument(cmd, 3)
        } else {
            ptr::null()
        };
        Cvar_Get(view.settings, name, value, view.flags | flags, description);
    }
}

/// Changes a setting, or makes it.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_Set_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { set(cmd, c"Set", c"set", 0) };
}

/// The same for one that is saved.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_SetA_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { set(cmd, c"SetA", c"seta", Setting::ARCHIVE) };
}

/// Deletes settings.
///
/// # Safety
///
/// As for [`Cvar_Command`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Cvar_Del_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this, and the format fits the value.
    unsafe {
        let count = Bridge_ArgumentCount(cmd);
        let command = Bridge_Argument(cmd, 0);
        if count < 2 {
            let format = c"%s: wrong number of parameters, usage: unset <variablename1> [<variablename2> ...]\n".as_ptr();
            engine::Con_Printf(format, command);
            return;
        }
        let settings = Bridge_CommandSettings(cmd).settings;
        for number in 1..count {
            let name = CStr::from_ptr(Bridge_Argument(cmd, number));
            delete(settings, name, Some(command));
        }
    }
}
