//! Replaces the functions of `prvm_edict.c` for the entities and global variables of QuakeC
//! programs; declared in `progsvm.h`. They make, find, free, print, write and read them, also for
//! the commands of the console.
//!
//! Each field and each variable has a definition with its name, its type and its place among the
//! numbers of an entity or of the program. Maps and saved games are texts with these names. Errors
//! leave with `longjmp`, and nothing here has a destructor.

// Tests of other files have their own versions of some functions, see `oracle` in `Cargo.toml`.
#![cfg_attr(feature = "oracle", allow(non_snake_case))]

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_text::entity::{self, Reuse};
use dp_text::{savegame, setting};

use super::loader::{
    PRVM_MEM_IncreaseEdicts, prvm_breakpointdump, prvm_reuseedicts_neverinsameframe,
    prvm_reuseedicts_startuptime, sv_entfields_noescapes,
};
use super::strings::{PRVM_AllocString, PRVM_SetTempString};
use crate::engine::{self, MAX_INPUTLINE, Setting};
use crate::file::tempmempool;
use crate::program::{
    ARGUMENT, Definition, Entity, Field, Function, Global, Known, PRVM_GetString, Program, Value,
    client_program, known_place, server_program,
};
use crate::raw;

const FILE: &CStr = c"prvm_edict/entities.rs";

/// `etype_t`: what a variable or field contains.
mod kind {
    pub const VOID: u32 = 0;
    pub const STRING: u32 = 1;
    pub const FLOAT: u32 = 2;
    pub const VECTOR: u32 = 3;
    pub const ENTITY: u32 = 4;
    pub const FIELD: u32 = 5;
    pub const FUNCTION: u32 = 6;
    pub const POINTER: u32 = 7;
    /// `DEF_SAVEGLOBAL`: the variable belongs into saved games.
    pub const SAVED: u32 = 1 << 15;
}

/// The longest text that is printed or written at once, with a zero.
const LINE: usize = MAX_INPUTLINE as usize;
/// Space for the messages about what the engine is doing.
const MESSAGE: usize = 1024;
/// How long the name of a field can be in a map, with a zero.
const NAME: usize = 256;
/// Space for the functions that wait for others.
const TRACE: usize = 448;

/// `entityview_t` in `rust/bridge_common.c`.
#[repr(C)]
struct View {
    /// The time since the engine was started.
    now: f64,
    /// The time in the game of the server.
    time: f64,
    /// Whether there is a program for the menu.
    has_menu: bool,
}

/// `settingsview_t` there: the settings that the source of a command knows.
#[repr(C)]
struct Settings {
    list: *mut c_void,
    flags: c_uint,
}

unsafe extern "C" {
    /// The last word that was read from a text.
    static mut com_token: [c_char; LINE];
    static mut developer: Setting;
    static mut developer_entityparsing: Setting;

    fn atoi(text: *const c_char) -> c_int;
    fn strcmp(a: *const c_char, b: *const c_char) -> c_int;
    /// Reads the next word of a text to [`com_token`], and moves `text` behind it. At the end of
    /// the text, the word is empty, `text` becomes null, and this returns false.
    fn COM_ParseToken_Simple(
        text: *mut *const c_char,
        newlines: bool,
        backslashes: bool,
        comments: bool,
    ) -> bool;
    /// The same in the way of the console.
    fn COM_ParseToken_Console(text: *mut *const c_char) -> bool;
    fn matchpattern(text: *const c_char, pattern: *const c_char, any_case: c_int) -> c_int;

    fn FS_Print(file: *mut c_void, text: *const c_char) -> c_int;
    fn FS_Printf(file: *mut c_void, format: *const c_char, ...) -> c_int;

    fn Cvar_FindVar(settings: *mut c_void, name: *const c_char, flags: c_uint) -> *mut Setting;
    /// Whether the user can't change a setting. Prints a message if so.
    fn Cvar_Readonly(setting: *mut Setting, command: *const c_char) -> bool;
    /// Makes or changes a setting.
    fn Cvar_Get(
        settings: *mut c_void,
        name: *const c_char,
        value: *const c_char,
        flags: c_uint,
        description: *const c_char,
    ) -> *mut Setting;

    /// Writes which functions of the program wait for others.
    fn PRVM_ShortStackTrace(program: *mut Program, text: *mut c_char, size: usize);
    /// Prints where the program is.
    fn PRVM_PrintState(program: *mut Program, level: c_int);
    fn SV_Savegame_to(program: *mut Program, name: *const c_char);
    /// Puts an entity into the world of the server.
    fn SV_LinkEdict(entity: *mut Entity);

    // These are in `rust/bridge_common.c`.
    fn Bridge_EntityView() -> View;
    #[allow(
        clashing_extern_declarations,
        reason = "cvar.rs knows what is in the list"
    )]
    fn Bridge_CommandSettings(command: *mut c_void) -> Settings;
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
    /// Everything after the name of the command, or null.
    fn Bridge_Arguments(command: *mut c_void) -> *const c_char;
}

/// The value of a setting as a whole number.
macro_rules! setting {
    ($setting:ident) => {
        $setting.integer
    };
}

/// Stops the program with a message, and leaves with `longjmp`.
macro_rules! fail {
    ($program:expr, $format:expr $(, $argument:expr)*) => {
        ((*$program).error)($format.as_ptr() $(, $argument)*)
    };
}

/// Copies a string that may be too long. `function` is for the warning then.
macro_rules! copy_string {
    ($to:expr, $size:expr, $from:expr, $function:expr) => {
        engine::dp__strlcpy($to, $from, $size, $function.as_ptr(), line!())
    };
}

/// The word that was read last.
fn word() -> *const c_char {
    (&raw const com_token).cast()
}

/// Whether it starts with this.
fn begins_with(letter: u8) -> bool {
    // SAFETY: there is always at least a zero.
    unsafe { *word() == letter as c_char }
}

/// A text of a program.
///
/// # Safety
///
/// `program` must be a program. The text may only be used until something frees or changes it.
#[inline(always)]
unsafe fn text(program: *mut Program, number: c_int) -> *const c_char {
    // SAFETY: the caller guarantees this. Nearly all names are here.
    unsafe {
        if number >= 0 && number < (*program).strings_size {
            (*program).strings.add(number as usize)
        } else {
            PRVM_GetString(program, number)
        }
    }
}

/// How many numbers a value has.
fn size(kind: u32) -> usize {
    match kind & !kind::SAVED {
        kind::VECTOR => 3,
        kind::POINTER => size_of::<usize>() / 4,
        _ => 1,
    }
}

// --- finding ---

/// All fields of the entities of a program.
///
/// # Safety
///
/// `program` must be a program, and stay as it is while this is in use.
unsafe fn fields(program: *mut Program) -> impl Iterator<Item = *mut Definition> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let first = (*program).field_definitions;
        (0..raw::length((*program).field_definition_count)).map(move |i| first.wrapping_add(i))
    }
}

/// All global variables of a program that have a definition.
///
/// # Safety
///
/// As for [`fields`].
unsafe fn globals(program: *mut Program) -> impl Iterator<Item = *mut Definition> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let first = (*program).global_definitions;
        (0..raw::length((*program).global_definition_count)).map(move |i| first.wrapping_add(i))
    }
}

/// The first one with this name, or null.
///
/// # Safety
///
/// `list` must be the things of `program`, whose names `number` tells, and `name` a string.
#[inline(always)]
unsafe fn named<T>(
    program: *mut Program,
    mut list: impl Iterator<Item = *mut T>,
    number: impl Fn(*mut T) -> c_int,
    name: *const c_char,
) -> *mut T {
    // SAFETY: the caller guarantees this. Most names differ at the start.
    unsafe {
        let start = *name;
        let is_same = |thing: &*mut T| {
            let other = text(program, number(*thing));
            *other == start && strcmp(other, name) == 0
        };
        list.find(is_same).unwrap_or(ptr::null_mut())
    }
}

/// Finds the field with this name, or null.
///
/// # Safety
///
/// `prog` must be a program, and `name` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_FindField(
    prog: *mut Program,
    name: *const c_char,
) -> *mut Definition {
    // SAFETY: the caller guarantees this.
    unsafe { named(prog, fields(prog), |field| (*field).name, name) }
}

/// Finds the global variable with this name, or null.
///
/// # Safety
///
/// As for [`PRVM_ED_FindField`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_FindGlobal(
    prog: *mut Program,
    name: *const c_char,
) -> *mut Definition {
    // SAFETY: the caller guarantees this.
    unsafe { named(prog, globals(prog), |global| (*global).name, name) }
}

/// Finds the function with this name, or null.
///
/// # Safety
///
/// As for [`PRVM_ED_FindField`].
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_FindFunction(
    prog: *mut Program,
    name: *const c_char,
) -> *mut Function {
    // SAFETY: the caller guarantees this.
    unsafe {
        let first = (*prog).functions;
        let functions = (0..raw::length((*prog).function_count)).map(|i| first.wrapping_add(i));
        named(prog, functions, |function| (*function).name, name)
    }
}

/// Where the field with this name is in an entity, or -1.
///
/// # Safety
///
/// As for [`PRVM_ED_FindField`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_FindFieldOffset(
    prog: *mut Program,
    field: *const c_char,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { PRVM_ED_FindField(prog, field).as_ref() }.map_or(-1, |field| field.place as c_int)
}

/// Where the global variable with this name is, or -1.
///
/// # Safety
///
/// As for [`PRVM_ED_FindField`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_FindGlobalOffset(
    prog: *mut Program,
    global: *const c_char,
) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { PRVM_ED_FindGlobal(prog, global).as_ref() }.map_or(-1, |global| global.place as c_int)
}

/// The number of the function with this name, or 0.
///
/// # Safety
///
/// As for [`PRVM_ED_FindField`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_FindFunctionOffset(
    prog: *mut Program,
    function: *const c_char,
) -> c_uint {
    // SAFETY: the caller guarantees this.
    unsafe { function_number(prog, PRVM_ED_FindFunction(prog, function)) as c_uint }
}

/// The number of a function, or 0 for none.
///
/// # Safety
///
/// `function` must be null or one of `program`.
unsafe fn function_number(program: *mut Program, function: *mut Function) -> c_int {
    if function.is_null() {
        return 0;
    }
    // SAFETY: the caller guarantees this.
    unsafe { function.offset_from((*program).functions) as c_int }
}

/// The program with this name, or null.
///
/// # Safety
///
/// `str` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ProgFromString(str: *const c_char) -> *mut Program {
    // SAFETY: the caller guarantees this.
    match unsafe { CStr::from_ptr(str) }.to_bytes() {
        b"server" => server_program(),
        b"client" => client_program(),
        // SAFETY: always works.
        b"menu" if unsafe { Bridge_EntityView() }.has_menu => client_program().wrapping_add(1),
        _ => ptr::null_mut(),
    }
}

/// The same for commands. Prints a message if there is no such program or it isn't loaded.
///
/// # Safety
///
/// `str` must be a string.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_FriendlyProgFromString(str: *const c_char) -> *mut Program {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let program = PRVM_ProgFromString(str);
        if program.is_null() {
            engine::Con_Printf(c"%s: unknown program name\n".as_ptr(), str);
            return program;
        }
        if !(*program).loaded {
            engine::Con_Printf(c"%s: program is not loaded\n".as_ptr(), str);
            return ptr::null_mut();
        }
        program
    }
}

/// The first field at this place, or null.
///
/// # Safety
///
/// `prog` must be a program.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_FieldAtOfs(prog: *mut Program, ofs: c_uint) -> *mut Definition {
    // SAFETY: the caller guarantees this.
    unsafe { fields(prog).find(|&field| (*field).place == ofs) }.unwrap_or(ptr::null_mut())
}

/// The first global variable at this place, or null.
///
/// # Safety
///
/// `program` must be a program.
unsafe fn global_at(program: *mut Program, place: c_int) -> *mut Definition {
    // SAFETY: the caller guarantees this.
    unsafe { globals(program).find(|&global| (*global).place == place as u32) }
        .unwrap_or(ptr::null_mut())
}

/// Where the value of a global variable is. If the program has no such place, this prints a
/// message.
///
/// # Safety
///
/// `program` must be loaded, and `global` one of its definitions.
unsafe fn global_value(program: *mut Program, global: *const Definition) -> Option<*mut Value> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let place = (*global).place as c_int;
        let place = known_place(place, size((*global).kind), (*program).global_count)?;
        Some((*program).globals.add(place).cast())
    }
}

/// The same for a field of an entity.
///
/// # Safety
///
/// `program` must be loaded, and have the definition and the entity.
#[inline(always)]
unsafe fn field_value(
    program: *mut Program,
    entity: *mut Entity,
    field: *const Definition,
) -> Option<*mut Value> {
    // SAFETY: the caller guarantees this.
    unsafe {
        let place = (*field).place as c_int;
        let place = known_place(place, size((*field).kind), (*program).entity_size)?;
        Some((*entity).fields.add(place).cast())
    }
}

/// Where the value of the global variable with this name is, or null.
///
/// # Safety
///
/// `prog` must be loaded, and `name` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_FindGlobalEval(
    prog: *mut Program,
    name: *const c_char,
) -> *mut Value {
    // SAFETY: the caller guarantees this.
    unsafe {
        let global = PRVM_ED_FindGlobal(prog, name);
        if global.is_null() {
            return ptr::null_mut();
        }
        global_value(prog, global).unwrap_or(ptr::null_mut())
    }
}

/// The number of an entity.
///
/// # Safety
///
/// It must be one of the program.
unsafe fn entity_number(program: *mut Program, entity: *mut Entity) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { entity.offset_from((*program).entities) as c_int }
}

// --- making and freeing ---

/// Until this time, all numbers of entities can be used again, see [`Reuse::always_at`].
static mut ALWAYS_AT: f64 = 0.0;

/// Which numbers of entities a program can use again.
///
/// # Safety
///
/// `program` must be a program, and only the main thread may call this.
unsafe fn reuse(program: *mut Program) -> Reuse {
    // SAFETY: the caller guarantees this.
    unsafe {
        Reuse {
            now: Bridge_EntityView().now,
            start: (*program).load_time,
            free_time: prvm_reuseedicts_startuptime.value(),
            never_in_frame: prvm_reuseedicts_neverinsameframe.integer() != 0,
            always_at: ALWAYS_AT,
        }
    }
}

/// Forgets where the program made an entity.
///
/// # Safety
///
/// It must be an entity of a program.
unsafe fn forget_origin(entity: *mut Entity) {
    // SAFETY: the caller guarantees this, and what each entity has begins in the same way.
    unsafe {
        let origin = &raw mut (*(*entity).private).origin;
        if !(*origin).is_null() {
            engine::free((*origin).cast_mut().cast(), FILE, line!());
            *origin = ptr::null();
        }
    }
}

/// Clears an entity, which is in use from now on.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_ClearEdict(prog: *mut Program, e: *mut Entity) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*e).fields.write_bytes(0, raw::length((*prog).entity_size));
        (*e).free = false;
        (*e).free_time = Bridge_EntityView().now;
        forget_origin(e);
        (*(*e).private).origin = PRVM_AllocationOrigin(prog);
        if let Some(prepare) = (*prog).prepare_entity {
            prepare(prog, e);
        }
    }
}

/// Where the program is, as a text that has to be freed. Null if it doesn't test for leaks, or if
/// it isn't the program that asks.
///
/// # Safety
///
/// `prog` must be loaded.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_AllocationOrigin(prog: *mut Program) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe {
        if !(*prog).tests_leaks || (*prog).depth <= 0 {
            return ptr::null();
        }
        let trace = engine::allocate((*prog).pool, TRACE, FILE, line!()).cast();
        PRVM_ShortStackTrace(prog, trace, TRACE);
        trace
    }
}

/// Whether the number of an entity can be used again.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_CanAlloc(prog: *mut Program, e: *mut Entity) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe { (*e).free && reuse(prog).allows((*e).free_time) }
}

/// Makes an entity. It gets the first number that can be used again, or a new one. If there are
/// too many, this leaves with `longjmp`.
///
/// # Safety
///
/// `prog` must be loaded.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_Alloc(prog: *mut Program) -> *mut Entity {
    // SAFETY: the caller guarantees this, and the numbers are checked.
    unsafe {
        let reuse = reuse(prog);
        let mut number = (*prog).reserved_entities + 1;
        while number < (*prog).entity_count {
            let entity = Program::entity(prog, number);
            if (*entity).free && reuse.allows((*entity).free_time) {
                PRVM_ED_ClearEdict(prog, entity);
                return entity;
            }
            number += 1;
        }
        if number == (*prog).entity_limit {
            fail!(prog, c"%s: PRVM_ED_Alloc: no free edicts", (*prog).name);
        }
        (*prog).entity_count += 1;
        if (*prog).entity_count >= (*prog).max_entities {
            PRVM_MEM_IncreaseEdicts(prog);
        }
        let entity = Program::entity(prog, number);
        PRVM_ED_ClearEdict(prog, entity);
        entity
    }
}

/// Frees an entity, except for the world and those of players. Others may still refer to it, and
/// find its fields as they were.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_Free(prog: *mut Program, ed: *mut Entity) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if entity_number(prog, ed) <= (*prog).reserved_entities {
            return;
        }
        if let Some(free) = (*prog).free_entity {
            free(prog, ed);
        }
        (*ed).free = true;
        (*ed).free_time = Bridge_EntityView().now;
        forget_origin(ed);
    }
}

// --- printing ---

/// Writes a value for people to `line`, and returns it.
///
/// # Safety
///
/// `program` must be loaded, `value` have the [`size`] of its kind, and `line` have [`LINE`] bytes.
unsafe fn value_text(
    program: *mut Program,
    kind: u32,
    value: *const Value,
    line: *mut c_char,
) -> *const c_char {
    let kind = kind & !kind::SAVED;
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let number: c_int = value.cast::<c_int>().read();
        match kind {
            kind::STRING => {
                let string = text(program, number);
                copy_string!(line, LINE, string, c"PRVM_ValueString");
            }
            kind::ENTITY => {
                let format = if (0..(*program).max_entities).contains(&number) {
                    c"entity %i"
                } else {
                    c"entity %i (invalid!)"
                };
                engine::dpsnprintf(line, LINE, format.as_ptr(), number);
            }
            kind::FUNCTION => {
                if let Some(name) = function_name(program, number) {
                    engine::dpsnprintf(line, LINE, c"%s()".as_ptr(), name);
                } else {
                    let format = c"function %i() (invalid!)";
                    engine::dpsnprintf(line, LINE, format.as_ptr(), number);
                }
            }
            kind::FIELD => {
                write_field_name(program, number, line, LINE, c"field %i (invalid!)");
            }
            kind::VOID => {
                engine::dpsnprintf(line, LINE, c"void".as_ptr());
            }
            kind::FLOAT => {
                let number = f64::from(value.cast::<f32>().read());
                engine::dpsnprintf(line, LINE, c"%.9g".as_ptr(), number);
            }
            kind::VECTOR => {
                let [x, y, z] = (*value).0.map(f64::from);
                engine::dpsnprintf(line, LINE, c"'%.9g %.9g %.9g'".as_ptr(), x, y, z);
            }
            kind::POINTER => {
                engine::dpsnprintf(line, LINE, c"pointer".as_ptr());
            }
            _ => {
                engine::dpsnprintf(line, LINE, c"bad type %i".as_ptr(), kind as c_int);
            }
        }
        line
    }
}

/// The name of the function with this number, if the program has it.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn function_name(program: *mut Program, number: c_int) -> Option<*const c_char> {
    // SAFETY: the caller guarantees this, and the number is checked.
    unsafe {
        (0..(*program).function_count)
            .contains(&number)
            .then(|| text(program, (*(*program).functions.add(number as usize)).name))
    }
}

/// Writes the name of the field at this place, or a message if there is none.
///
/// # Safety
///
/// `program` must be loaded, `line` have `size` bytes, and `invalid` need a number.
unsafe fn write_field_name(
    program: *mut Program,
    place: c_int,
    line: *mut c_char,
    size: usize,
    invalid: &CStr,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let field = PRVM_ED_FieldAtOfs(program, place as c_uint);
        if field.is_null() {
            engine::dpsnprintf(line, size, invalid.as_ptr(), place);
        } else {
            let name = text(program, (*field).name);
            engine::dpsnprintf(line, size, c".%s".as_ptr(), name);
        }
    }
}

/// Writes a value to `line` as it is in maps and saved games, and returns `line`.
///
/// # Safety
///
/// `prog` must be loaded, `val` have the [`size`] of its type, and `line` have `linelength` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_UglyValueString(
    prog: *mut Program,
    r#type: c_uint,
    val: *mut Value,
    line: *mut c_char,
    linelength: usize,
) -> *mut c_char {
    if linelength == 0 {
        return line;
    }
    let kind = r#type & !kind::SAVED;
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let number: c_int = val.cast::<c_int>().read();
        match kind {
            kind::STRING => {
                let line = raw::slice_mut(line.cast::<u8>(), linelength);
                let length = savegame::escape(raw::text(text(prog, number)), line);
                line[length] = 0;
            }
            kind::ENTITY => {
                engine::dpsnprintf(line, linelength, c"%i".as_ptr(), number);
            }
            kind::FUNCTION => {
                if let Some(name) = function_name(prog, number) {
                    copy_string!(line, linelength, name, c"PRVM_UglyValueString");
                } else {
                    let format = c"bad function %i (invalid!)";
                    engine::dpsnprintf(line, linelength, format.as_ptr(), number);
                }
            }
            kind::FIELD => {
                write_field_name(prog, number, line, linelength, c"field %i(invalid!)");
            }
            kind::VOID => {
                engine::dpsnprintf(line, linelength, c"void".as_ptr());
            }
            kind::FLOAT => {
                let number = f64::from(val.cast::<f32>().read());
                engine::dpsnprintf(line, linelength, c"%.9g".as_ptr(), number);
            }
            kind::VECTOR => {
                let [x, y, z] = (*val).0.map(f64::from);
                let format = c"%.9g %.9g %.9g".as_ptr();
                engine::dpsnprintf(line, linelength, format, x, y, z);
            }
            _ => {
                let format = c"bad type %i".as_ptr();
                engine::dpsnprintf(line, linelength, format, kind as c_int);
            }
        }
    }
    line
}

/// Writes the name of the global variable at this place to `line`, and its value if `value` is
/// set. Returns `line`.
///
/// # Safety
///
/// `program` must be loaded, and `line` have `size` bytes.
unsafe fn global_text(
    program: *mut Program,
    place: c_int,
    line: *mut c_char,
    size: usize,
    value: bool,
) -> *mut c_char {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let global = global_at(program, place);
        if global.is_null() {
            engine::dpsnprintf(line, size, c"GLOBAL%i".as_ptr(), place);
            return line;
        }
        let name = text(program, (*global).name);
        match value.then(|| global_value(program, global)).flatten() {
            Some(value) => {
                let mut buffer = [0; LINE];
                let value = value_text(program, (*global).kind, value, buffer.as_mut_ptr());
                engine::dpsnprintf(line, size, c"%s (=%s)".as_ptr(), name, value);
            }
            None => {
                engine::dpsnprintf(line, size, c"%s".as_ptr(), name);
            }
        }
        line
    }
}

/// Writes the name and value of the global variable at a place to `line`, and returns `line`.
///
/// # Safety
///
/// `prog` must be loaded, and `line` have `linelength` bytes.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_GlobalString(
    prog: *mut Program,
    ofs: c_int,
    line: *mut c_char,
    linelength: usize,
) -> *mut c_char {
    // SAFETY: the caller guarantees this.
    unsafe { global_text(prog, ofs, line, linelength, true) }
}

/// The same without the value.
///
/// # Safety
///
/// As for [`PRVM_GlobalString`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GlobalStringNoContents(
    prog: *mut Program,
    ofs: c_int,
    line: *mut c_char,
    linelength: usize,
) -> *mut c_char {
    // SAFETY: the caller guarantees this.
    unsafe { global_text(prog, ofs, line, linelength, false) }
}

/// A list that is printed in pieces, because it can be long.
struct List {
    /// Always has a zero after what is used.
    text: [u8; LINE],
    used: usize,
}

impl List {
    const fn new() -> Self {
        Self {
            text: [0; LINE],
            used: 0,
        }
    }

    /// Adds a text. What doesn't fit is missing.
    fn push(&mut self, text: &[u8]) {
        let space = &mut self.text[self.used..LINE - 1];
        let length = text.len().min(space.len());
        space[..length].copy_from_slice(&text[..length]);
        self.used += length;
        self.text[self.used] = 0;
    }

    /// Adds a name or value that may be cut off, and spaces up to a width.
    fn push_column(&mut self, text: &[u8], width: usize) {
        let start = self.used;
        for part in entity::shortened(text) {
            self.push(part);
        }
        while self.used < start + width {
            self.push(b" ");
        }
    }

    /// Prints what there is and starts again.
    fn print(&mut self) {
        // SAFETY: there is a zero at the end.
        unsafe { engine::Con_Print(self.text.as_ptr().cast()) };
        self.used = 0;
        self.text[0] = 0;
    }

    /// The same if it is long.
    fn print_if_long(&mut self) {
        if self.used >= LINE / 2 {
            self.print();
        }
    }
}

/// Whether a value isn't 0. Compares the bits, so that -0 is a value.
///
/// # Safety
///
/// It must have this kind.
#[inline(always)]
unsafe fn is_set(value: *const Value, kind: u32) -> bool {
    let numbers = value.cast::<u32>();
    // SAFETY: the caller guarantees this.
    (0..size(kind)).any(|i| unsafe { *numbers.add(i) != 0 })
}

/// Prints the fields of an entity that aren't 0, or only those whose names fit a pattern.
///
/// # Safety
///
/// `prog` must be loaded and have the entity, and `wildcard_fieldname` be null or a string.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_Print(
    prog: *mut Program,
    ed: *mut Entity,
    wildcard_fieldname: *const c_char,
) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        if (*ed).free {
            engine::Con_Printf(c"%s: FREE\n".as_ptr(), (*prog).name);
            return;
        }
        let mut list = List::new();
        let mut buffer = [0; LINE];
        let buffer: *mut c_char = buffer.as_mut_ptr();
        let number = entity_number(prog, ed);
        let format = c"\n%s EDICT %i:\n".as_ptr();
        engine::dpsnprintf(buffer, LINE, format, (*prog).name, number);
        list.push(raw::text(buffer));
        for field in fields(prog).skip(1) {
            let name = text(prog, (*field).name);
            if entity::is_component(raw::text(name)) {
                continue;
            }
            if !wildcard_fieldname.is_null() && matchpattern(name, wildcard_fieldname, 1) == 0 {
                continue;
            }
            let Some(value) = field_value(prog, ed, field) else {
                continue;
            };
            if !is_set(value, (*field).kind) {
                continue;
            }
            list.push_column(raw::text(name), 14);
            list.push(b" ");
            let value = value_text(prog, (*field).kind, value, buffer);
            list.push_column(raw::text(value), 0);
            list.push(b"\n");
            list.print_if_long();
        }
        if list.used != 0 {
            list.print();
        }
    }
}

/// Prints the entity with this number. If there is none, this leaves with `longjmp`.
///
/// # Safety
///
/// As for [`PRVM_ED_Print`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_PrintNum(
    prog: *mut Program,
    ent: c_int,
    wildcard_fieldname: *const c_char,
) {
    // SAFETY: the caller guarantees this.
    unsafe { PRVM_ED_Print(prog, Program::entity(prog, ent), wildcard_fieldname) };
}

// --- commands that print ---

/// The arguments of a command.
#[derive(Clone, Copy)]
struct Command(*mut c_void);

impl Command {
    /// How many there are, with the name of the command.
    ///
    /// # Safety
    ///
    /// The command must be one that the engine has read, here and below.
    unsafe fn count(self) -> c_int {
        // SAFETY: the caller guarantees this.
        unsafe { Bridge_ArgumentCount(self.0) }
    }

    /// One of them, or an empty string.
    ///
    /// # Safety
    ///
    /// As above.
    unsafe fn word(self, number: c_int) -> *const c_char {
        // SAFETY: the caller guarantees this.
        unsafe { Bridge_Argument(self.0, number) }
    }

    /// One of them, or null.
    ///
    /// # Safety
    ///
    /// As above.
    unsafe fn optional_word(self, number: c_int) -> *const c_char {
        // SAFETY: the caller guarantees this.
        unsafe {
            if self.count() > number {
                self.word(number)
            } else {
                ptr::null()
            }
        }
    }

    /// The program that the first argument names. Prints `usage` if the number of arguments isn't
    /// one of `counts`, and a message if there is no such program.
    ///
    /// # Safety
    ///
    /// As above.
    unsafe fn program(
        self,
        counts: core::ops::RangeInclusive<c_int>,
        usage: &CStr,
    ) -> Option<*mut Program> {
        // SAFETY: the caller guarantees this.
        unsafe {
            if !counts.contains(&self.count()) {
                engine::Con_Print(usage.as_ptr());
                return None;
            }
            let program = PRVM_FriendlyProgFromString(self.word(1));
            (!program.is_null()).then_some(program)
        }
    }
}

/// The command `prvm_edicts`.
///
/// # Safety
///
/// `cmd` must be the source of a command that the engine has read. This is the same for all other
/// commands here. If the number of an entity is wrong, they leave with `longjmp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_PrintEdicts_f(cmd: *mut c_void) {
    let command = Command(cmd);
    let usage = c"prvm_edicts <program name> <optional field name wildcard>\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        let Some(program) = command.program(2..=3, usage) else {
            return;
        };
        let count = (*program).entity_count;
        engine::Con_Printf(c"%s: %i entities\n".as_ptr(), (*program).name, count);
        for number in 0..count {
            PRVM_ED_PrintNum(program, number, command.optional_word(2));
        }
    }
}

/// The command `prvm_edict`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_PrintEdict_f(cmd: *mut c_void) {
    let command = Command(cmd);
    let usage = c"prvm_edict <program name> <edict number> <optional field name wildcard>\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        let Some(program) = command.program(3..=4, usage) else {
            return;
        };
        let number = atoi(command.word(2));
        if number >= (*program).entity_count {
            engine::Con_Print(c"Bad edict number\n".as_ptr());
            return;
        }
        PRVM_ED_PrintNum(program, number, command.optional_word(3));
    }
}

/// The command `prvm_edictcount`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_Count_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if let Some(program) = Command(cmd).program(2..=2, c"prvm_count <program name>\n") {
            if let Some(count) = (*program).count_entities {
                count(program);
            }
        }
    }
}

/// Whether the name of a field looks like that of a part of a vector to `prvm_fields`. A short name
/// may be the end of a longer one.
///
/// # Safety
///
/// `program` must be loaded.
unsafe fn is_part(program: *mut Program, field: *const Definition, name: &[u8]) -> bool {
    // SAFETY: the caller guarantees this, and the place is checked.
    unsafe {
        let start = (*field).name;
        let before = start.wrapping_add(name.len() as c_int - 2);
        let own = 0..(*program).strings_size;
        entity::is_unsaved(name)
            || name.len() < 2
                && own.contains(&start)
                && own.contains(&before)
                && *(*program).strings.add(before as usize) == b'_' as c_char
    }
}

/// The command `prvm_fields`: how many entities use each field.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Fields_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this. There is a counter for each field, and nothing leaves
    // with an error while the memory for them is in use.
    unsafe {
        let Some(program) = Command(cmd).program(2..=2, c"prvm_fields <program name>\n") else {
            return;
        };
        let count = raw::length((*program).field_definition_count);
        let bytes = count * size_of::<c_int>();
        let counts: *mut c_int = engine::allocate(tempmempool, bytes, FILE, line!()).cast();
        for number in 0..raw::length((*program).max_entities) {
            let entity = (*program).entities.add(number);
            if (*entity).free {
                continue;
            }
            for (i, field) in fields(program).enumerate().skip(1) {
                let name = raw::text(text(program, (*field).name));
                if is_part(program, field, name) {
                    continue;
                }
                let value = field_value(program, entity, field);
                if value.is_some_and(|value| is_set(value, (*field).kind)) {
                    *counts.add(i) += 1;
                }
            }
        }

        let mut list = List::new();
        let mut buffer = [0; 64];
        let (space, buffer): (_, *mut c_char) = (buffer.len(), buffer.as_mut_ptr());
        let (mut used, mut used_size) = (0, 0);
        for (i, field) in fields(program).enumerate() {
            let name = raw::text(text(program, (*field).name));
            if is_part(program, field, name) {
                continue;
            }
            let kind = (*field).kind & !kind::SAVED;
            list.push(match kind {
                kind::STRING => b"string   ",
                kind::ENTITY => b"entity   ",
                kind::FUNCTION => b"function ",
                kind::FIELD => b"field    ",
                kind::VOID => b"void     ",
                kind::FLOAT => b"float    ",
                kind::VECTOR => b"vector   ",
                kind::POINTER => b"pointer  ",
                _ => {
                    engine::dpsnprintf(buffer, space, c"bad type %i ".as_ptr(), kind as c_int);
                    raw::text(buffer)
                }
            });
            list.push_column(name, 25);
            let users = *counts.add(i);
            engine::dpsnprintf(buffer, space, c"%5d".as_ptr(), users);
            list.push(raw::text(buffer));
            list.push(b"\n");
            // As in C, the rest at the end is never printed.
            list.print_if_long();
            if users != 0 {
                used += 1;
                used_size += size(kind) as c_int;
            }
        }
        engine::free(counts.cast(), FILE, line!());
        let size = (*program).entity_size.wrapping_mul(4);
        let space = (*program).max_entities;
        engine::Con_Printf(
            c"%s: %i entity fields (%i in use), totalling %i bytes per edict (%i in use), %i edicts allocated, %i bytes total spent on edict fields (%i needed)\n".as_ptr(),
            (*program).name,
            (*program).entity_size,
            used,
            size,
            used_size * 4,
            space,
            size.wrapping_mul(space),
            (used_size * 4).wrapping_mul(space),
        );
    }
}

/// The command `prvm_globals`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Globals_f(cmd: *mut c_void) {
    let command = Command(cmd);
    let usage = c"prvm_globals <program name> <optional name wildcard>\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        let Some(program) = command.program(2..=3, usage) else {
            return;
        };
        let wildcard = command.optional_word(2);
        engine::Con_Printf(c"%s :".as_ptr(), (*program).name);
        let mut left_out = 0;
        for global in globals(program) {
            let name = text(program, (*global).name);
            if !wildcard.is_null() && matchpattern(name, wildcard, 1) == 0 {
                left_out += 1;
                continue;
            }
            engine::Con_Printf(c"%s\n".as_ptr(), name);
        }
        let count = (*program).global_count;
        let format = c"%i global variables, %i culled, totalling %i bytes\n";
        engine::Con_Printf(format.as_ptr(), count, left_out, count.wrapping_mul(4));
    }
}

/// The global variable that the second argument names. Prints a message if there is none.
///
/// # Safety
///
/// `program` must be loaded. See also [`PRVM_ED_PrintEdicts_f`].
unsafe fn named_global(program: *mut Program, command: Command) -> Option<*mut Definition> {
    // SAFETY: the caller guarantees this, and the format fits the arguments.
    unsafe {
        let name = command.word(2);
        let global = PRVM_ED_FindGlobal(program, name);
        if global.is_null() {
            engine::Con_Printf(c"No global '%s' in %s!\n".as_ptr(), name, command.word(1));
            return None;
        }
        Some(global)
    }
}

/// The command `prvm_global`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Global_f(cmd: *mut c_void) {
    let command = Command(cmd);
    // SAFETY: the caller guarantees this.
    unsafe {
        let usage = c"prvm_global <program name> <global name>\n";
        let Some(program) = command.program(3..=3, usage) else {
            return;
        };
        let Some(global) = named_global(program, command) else {
            return;
        };
        if let Some(value) = global_value(program, global) {
            let mut buffer = [0; LINE];
            let value = value_text(program, (*global).kind, value, buffer.as_mut_ptr());
            engine::Con_Printf(c"%s: %s\n".as_ptr(), command.word(2), value);
        }
    }
}

/// Prints a value, or gives it to the setting that an argument names.
///
/// # Safety
///
/// `program` must be loaded, and `value` have this kind. See also [`PRVM_ED_PrintEdicts_f`].
unsafe fn show_value(
    program: *mut Program,
    (kind, value): (u32, *mut Value),
    command: Command,
    argument: c_int,
    name: &CStr,
) {
    let mut buffer = [0; LINE];
    // SAFETY: the caller guarantees this.
    unsafe {
        let value = PRVM_UglyValueString(program, kind, value, buffer.as_mut_ptr(), LINE);
        let setting = command.optional_word(argument);
        if setting.is_null() {
            engine::Con_Printf(c"%s\n".as_ptr(), value);
            return;
        }
        let Settings { list, flags } = Bridge_CommandSettings(command.0);
        let known = Cvar_FindVar(list, setting, flags);
        if known.is_null() || !Cvar_Readonly(known, name.as_ptr()) {
            Cvar_Get(list, setting, value, flags, ptr::null());
        }
    }
}

/// The command `prvm_edictget`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_EdictGet_f(cmd: *mut c_void) {
    let command = Command(cmd);
    let usage = c"prvm_edictget <program name> <edict number> <field> [<cvar>]\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        let Some(program) = command.program(4..=5, usage) else {
            return;
        };
        let entity = Program::entity(program, atoi(command.word(2)));
        let field = PRVM_ED_FindField(program, command.word(3));
        if field.is_null() {
            engine::Con_Printf(c"Key %s not found !\n".as_ptr(), command.word(3));
            return;
        }
        if let Some(value) = field_value(program, entity, field) {
            show_value(
                program,
                ((*field).kind, value),
                command,
                4,
                c"prvm_edictget",
            );
        }
    }
}

/// The command `prvm_globalget`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_GlobalGet_f(cmd: *mut c_void) {
    let command = Command(cmd);
    // SAFETY: the caller guarantees this.
    unsafe {
        let usage = c"prvm_globalget <program name> <global> [<cvar>]\n";
        let Some(program) = command.program(3..=4, usage) else {
            return;
        };
        let Some(global) = named_global(program, command) else {
            return;
        };
        if let Some(value) = global_value(program, global) {
            show_value(
                program,
                ((*global).kind, value),
                command,
                3,
                c"prvm_globalget",
            );
        }
    }
}

// --- writing and reading ---

/// Writes a name and a value to a saved game.
///
/// # Safety
///
/// `program` must be loaded, the file open, and `value` have this kind. `state` is what the engine
/// is doing, for messages meanwhile. What is in `buffer` doesn't matter.
unsafe fn write_value(
    program: *mut Program,
    file: *mut c_void,
    name: *const c_char,
    (kind, value): (u32, *mut Value),
    buffer: &mut [c_char; LINE],
    state: impl FnOnce(*mut c_char, usize),
) {
    let mut message = [0; MESSAGE];
    // SAFETY: the caller guarantees this, and the message exists as long as the program has it.
    unsafe {
        state(message.as_mut_ptr(), message.len());
        (*program).state = message.as_ptr();
        FS_Printf(file, c"\"%s\" ".as_ptr(), name);
        let value = PRVM_UglyValueString(program, kind, value, buffer.as_mut_ptr(), LINE);
        FS_Printf(file, c"\"%s\"\n".as_ptr(), value);
        (*program).state = ptr::null();
    }
}

/// Writes an entity to a saved game.
///
/// # Safety
///
/// `prog` must be loaded and have the entity, and the file be open.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_Write(prog: *mut Program, f: *mut c_void, ed: *mut Entity) {
    let mut buffer = [0; LINE];
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        FS_Print(f, c"{\n".as_ptr());
        let fields = fields(prog).enumerate().skip(1);
        for (i, field) in fields.take_while(|_| !(*ed).free) {
            let name = text(prog, (*field).name);
            if setting!(developer_entityparsing) != 0 {
                let format = c"PRVM_ED_Write: at entity %d field %s\n".as_ptr();
                engine::Con_Printf(format, entity_number(prog, ed), name);
            }
            if entity::is_unsaved(raw::text(name)) {
                continue;
            }
            let Some(value) = field_value(prog, ed, field) else {
                continue;
            };
            if !is_set(value, (*field).kind) {
                continue;
            }
            // Its number is that of the field, as in C.
            let state = |text, size| {
                let format = c"PRVM_ED_Write, ent=%d, name=%s".as_ptr();
                engine::dpsnprintf(text, size, format, i as c_int, name);
            };
            write_value(prog, f, name, ((*field).kind, value), &mut buffer, state);
        }
        FS_Print(f, c"}\n".as_ptr());
    }
}

/// Writes the global variables that belong into saved games.
///
/// # Safety
///
/// `prog` must be loaded, and the file be open.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_WriteGlobals(prog: *mut Program, f: *mut c_void) {
    let mut buffer = [0; LINE];
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        FS_Print(f, c"{\n".as_ptr());
        for global in globals(prog) {
            let kind = (*global).kind;
            let is_saved = matches!(
                kind & !kind::SAVED,
                kind::STRING | kind::FLOAT | kind::ENTITY
            );
            if kind & kind::SAVED == 0 || !is_saved {
                continue;
            }
            let name = text(prog, (*global).name);
            if setting!(developer_entityparsing) != 0 {
                let format = c"PRVM_ED_WriteGlobals: at global %s\n".as_ptr();
                engine::Con_Printf(format, name);
            }
            if let Some(value) = global_value(prog, global) {
                let state = |text, size| {
                    let format = c"PRVM_ED_WriteGlobals, name=%s".as_ptr();
                    engine::dpsnprintf(text, size, format, name);
                };
                write_value(prog, f, name, (kind, value), &mut buffer, state);
            }
        }
        FS_Print(f, c"}\n".as_ptr());
    }
}

/// Reads the global variables of a saved game. If the text is wrong, this leaves with `longjmp`.
///
/// # Safety
///
/// `prog` must be loaded, and `data` be a string, after its first brace.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_ParseGlobals(prog: *mut Program, mut data: *const c_char) {
    let mut name = [0; LINE];
    let name: *mut c_char = name.as_mut_ptr();
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let prints = || setting!(developer_entityparsing) != 0;
        let end = c"PRVM_ED_ParseGlobals: EOF without closing brace";
        loop {
            if !COM_ParseToken_Simple(&mut data, false, false, true) {
                fail!(prog, end);
            }
            if begins_with(b'}') {
                return;
            }
            if prints() {
                engine::Con_Printf(c"Key: \"%s\"".as_ptr(), word());
            }
            copy_string!(name, LINE, word(), c"PRVM_ED_ParseGlobals");
            if !COM_ParseToken_Simple(&mut data, false, true, true) {
                fail!(prog, end);
            }
            if prints() {
                engine::Con_Printf(c" \"%s\"\n".as_ptr(), word());
            }
            if begins_with(b'}') {
                fail!(prog, c"PRVM_ED_ParseGlobals: closing brace without data");
            }
            let global = PRVM_ED_FindGlobal(prog, name);
            if global.is_null() {
                let format = c"'%s' is not a global on %s\n".as_ptr();
                engine::Con_DPrintf(format, name, (*prog).name);
                continue;
            }
            if !PRVM_ED_ParseEpair(prog, ptr::null_mut(), global, word(), true) {
                fail!(prog, c"PRVM_ED_ParseGlobals: parse error");
            }
        }
    }
}

/// Reads the value of a field of an entity, or of a global variable if `ent` is null. Returns
/// false if the text isn't one for this type. If it is the number of an entity that can't exist,
/// this leaves with `longjmp`.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity and the definition. `s` must be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_ParseEpair(
    prog: *mut Program,
    ent: *mut Entity,
    key: *mut Definition,
    s: *const c_char,
    parsebackslash: bool,
) -> bool {
    if key.is_null() {
        return false;
    }
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let title = (*prog).name;
        // The fields of entities move if there are more entities.
        let place = || {
            if ent.is_null() {
                global_value(prog, key)
            } else {
                field_value(prog, ent, key)
            }
        };
        let Some(value) = place() else {
            return false;
        };
        let number: *mut c_int = value.cast();
        // The place of a word, or that of the end.
        let from = |place: Option<usize>| s.add(place.unwrap_or(raw::text(s).len()));
        match (*key).kind & !kind::SAVED {
            kind::STRING => {
                let old = raw::text(s);
                let mut new = ptr::null_mut();
                *number = PRVM_AllocString(prog, old.len() + 1, &mut new);
                // The rest is zero already.
                if parsebackslash {
                    for (i, byte) in entity::unescape(old).enumerate() {
                        *new.add(i) = byte as c_char;
                    }
                } else {
                    ptr::copy_nonoverlapping(s, new, old.len());
                }
            }
            kind::FLOAT => {
                let start = from(setting::words(raw::text(s)).next());
                *value.cast::<f32>() = engine::atof(start) as f32;
            }
            kind::VECTOR => {
                // Numbers that are missing don't change.
                for (i, start) in setting::words(raw::text(s)).take(3).enumerate() {
                    *value.cast::<f32>().add(i) = engine::atof(s.add(start)) as f32;
                }
            }
            kind::ENTITY => {
                let entity = atoi(from(setting::words(raw::text(s)).next()));
                let limit = (*prog).entity_limit;
                if entity >= limit {
                    let format = c"PRVM_ED_ParseEpair: ev_entity reference too large (edict %u >= MAX_EDICTS %u) on %s\n".as_ptr();
                    engine::Con_Printf(format, entity, limit, title);
                }
                let space = || (*prog).max_entities;
                while entity >= space() && space() < limit {
                    PRVM_MEM_IncreaseEdicts(prog);
                }
                let entity = entity_number(prog, Program::entity(prog, entity));
                if let Some(value) = place() {
                    *value.cast::<c_int>() = entity;
                }
            }
            kind::FIELD => {
                if *s != b'.' as c_char {
                    let format = c"PRVM_ED_ParseEpair: Bogus field name %s in %s\n".as_ptr();
                    engine::Con_DPrintf(format, s, title);
                    return false;
                }
                let field = PRVM_ED_FindField(prog, s.add(1));
                if field.is_null() {
                    let format = c"PRVM_ED_ParseEpair: Can't find field %s in %s\n".as_ptr();
                    engine::Con_DPrintf(format, s, title);
                    return false;
                }
                *number = (*field).place as c_int;
            }
            kind::FUNCTION => {
                let function = PRVM_ED_FindFunction(prog, s);
                if function.is_null() {
                    let format = c"PRVM_ED_ParseEpair: Can't find function %s in %s\n".as_ptr();
                    engine::Con_Printf(format, s, title);
                    return false;
                }
                *number = function_number(prog, function);
            }
            _ => {
                let format =
                    c"PRVM_ED_ParseEpair: Unknown key->type %i for key \"%s\" on %s\n".as_ptr();
                let name = text(prog, (*key).name);
                engine::Con_Printf(format, (*key).kind as c_int, name, title);
                return false;
            }
        }
    }
    true
}

// --- commands that change something ---

/// Calls the function `GameCommand` of a program with the arguments of a command.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
unsafe fn game_command(cmd: *mut c_void, name: &CStr, usage: &CStr) {
    // SAFETY: the caller guarantees this, and the place of the argument is checked.
    unsafe {
        if Bridge_ArgumentCount(cmd) < 1 {
            engine::Con_Printf(c"%s text...\n".as_ptr(), usage.as_ptr());
            return;
        }
        let program = PRVM_FriendlyProgFromString(name.as_ptr());
        if program.is_null() {
            return;
        }
        let function = (*program).function_places[Known::GameCommand as usize];
        if function == 0 {
            let format = c"%s program do not support GameCommand!\n".as_ptr();
            engine::Con_Printf(format, name.as_ptr());
            return;
        }
        let used = (*program).temporary_strings.size;
        let arguments = match Bridge_Arguments(cmd) {
            arguments if arguments.is_null() => c"".as_ptr(),
            arguments => arguments,
        };
        let length = raw::text(arguments).len();
        let argument = PRVM_SetTempString(program, arguments, length);
        if let Some(place) = known_place(ARGUMENT as c_int, 1, (*program).global_count) {
            *(*program).globals.add(place).cast::<c_int>() = argument;
        }
        let message = c"QC function GameCommand is missing".as_ptr();
        ((*program).execute)(program, function, message);
        (*program).temporary_strings.size = used;
    }
}

/// The command `sv_cmd`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GameCommand_Server_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { game_command(cmd, c"server", c"sv_cmd") };
}

/// The command `cl_cmd`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GameCommand_Client_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { game_command(cmd, c"client", c"cl_cmd") };
}

/// The command `menu_cmd`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GameCommand_Menu_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { game_command(cmd, c"menu", c"menu_cmd") };
}

/// The command `prvm_edictset`. Without a value, it prints the one that the field has.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_EdictSet_f(cmd: *mut c_void) {
    let command = Command(cmd);
    // SAFETY: the caller guarantees this.
    unsafe {
        if command.count() == 4 {
            PRVM_ED_EdictGet_f(cmd);
            return;
        }
        let usage = c"prvm_edictset <program name> <edict number> <field> <value>\n";
        let Some(program) = command.program(5..=5, usage) else {
            return;
        };
        let entity = Program::entity(program, atoi(command.word(2)));
        let field = PRVM_ED_FindField(program, command.word(3));
        if field.is_null() {
            engine::Con_Printf(c"Key %s not found!\n".as_ptr(), command.word(3));
        } else {
            PRVM_ED_ParseEpair(program, entity, field, command.word(4), true);
        }
    }
}

/// The command `prvm_globalset`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GlobalSet_f(cmd: *mut c_void) {
    let command = Command(cmd);
    // SAFETY: the caller guarantees this.
    unsafe {
        let usage = c"prvm_globalset <program name> <global name> <value>\n";
        let Some(program) = command.program(4..=4, usage) else {
            return;
        };
        if let Some(global) = named_global(program, command) {
            PRVM_ED_ParseEpair(program, ptr::null_mut(), global, command.word(3), true);
        }
    }
}

// --- entities of maps ---

/// Whether the backslashes in the values of a field stay as they are, because of the setting for
/// broken maps. Changes [`com_token`].
///
/// # Safety
///
/// `name` must be a string.
unsafe fn keeps_backslashes(name: *const c_char) -> bool {
    // SAFETY: the caller guarantees this, and the value of a setting is a string.
    unsafe {
        let mut names = sv_entfields_noescapes.string();
        while COM_ParseToken_Console(&mut names) {
            if strcmp(word(), name) == 0 {
                return true;
            }
        }
        false
    }
}

/// Reads the fields of an entity, which must be empty. Returns the place behind it. If the text is
/// wrong, this leaves with `longjmp`.
///
/// # Safety
///
/// `prog` must be loaded and have the entity, and `data` be a string, after the brace at the start.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_ED_ParseEdict(
    prog: *mut Program,
    mut data: *const c_char,
    ent: *mut Entity,
    saveload: bool,
) -> *const c_char {
    const FUNCTION: &CStr = c"PRVM_ED_ParseEdict";
    let mut is_empty = true;
    // Once this is false, it stays so for the other fields, as in C.
    let mut has_escapes = true;
    let mut name = [0; NAME];
    let mut angles = [0; NAME];
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let prints = || setting!(developer_entityparsing) != 0;
        let end = c"PRVM_ED_ParseEdict: EOF without closing brace";
        loop {
            if !COM_ParseToken_Simple(&mut data, false, false, true) {
                fail!(prog, end);
            }
            if prints() {
                engine::Con_Printf(c"Key: \"%s\"".as_ptr(), word());
            }
            if begins_with(b'}') {
                break;
            }
            // Some editors write only one of the angles, and the light of a lamp has the name of a
            // function in the game.
            let key = CStr::from_ptr(word()).to_bytes();
            let is_angle = key == b"angle";
            let key = match key {
                b"angle" => c"angles".as_ptr(),
                b"light" => c"light_lev".as_ptr(),
                _ => word(),
            };
            let mut length = copy_string!(name.as_mut_ptr(), NAME, key, FUNCTION);
            while length != 0 && name[length - 1] == b' ' as c_char {
                length -= 1;
                name[length] = 0;
            }
            if !saveload && keeps_backslashes(name.as_ptr()) {
                has_escapes = false;
            }

            if !COM_ParseToken_Simple(&mut data, false, has_escapes, true) {
                fail!(prog, end);
            }
            if prints() {
                engine::Con_Printf(c" \"%s\"\n".as_ptr(), word());
            }
            if begins_with(b'}') {
                fail!(prog, c"PRVM_ED_ParseEdict: closing brace without data");
            }
            is_empty = false;
            // Those with an underscore are comments for tools.
            if matches!(name[0] as u8, 0 | b'_') {
                continue;
            }
            let field = PRVM_ED_FindField(prog, name.as_ptr());
            if field.is_null() {
                let format = c"%s: '%s' is not a field\n".as_ptr();
                engine::Con_DPrintf(format, (*prog).name, name.as_ptr());
                continue;
            }
            let mut value = word();
            if is_angle {
                let mut angle = [0; 32];
                copy_string!(angle.as_mut_ptr(), angle.len(), value, FUNCTION);
                let format = c"0 %s 0".as_ptr();
                engine::dpsnprintf(angles.as_mut_ptr(), NAME, format, angle.as_ptr());
                value = angles.as_ptr();
            }
            if !PRVM_ED_ParseEpair(prog, ent, field, value, false) {
                fail!(prog, c"PRVM_ED_ParseEdict: parse error");
            }
        }
        if is_empty {
            (*ent).free = true;
            (*ent).free_time = Bridge_EntityView().now;
        }
    }
    data
}

/// Runs a function of the game that the engine knows, for an entity. Returns whether there is one.
///
/// # Safety
///
/// `program` must be loaded, and have the entity.
unsafe fn call_for(
    program: *mut Program,
    entity: *mut Entity,
    function: Known,
    message: &CStr,
) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let function = (*program).function_places[function as usize];
        if function == 0 {
            return false;
        }
        run_for(program, entity, function, message);
        true
    }
}

/// Runs any function of the game for an entity.
///
/// # Safety
///
/// As for [`call_for`].
unsafe fn run_for(program: *mut Program, entity: *mut Entity, function: c_int, message: &CStr) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let time = Bridge_EntityView().time as f32;
        Program::set_global(program, Global::Time, [time]);
        let number = entity_number(program, entity);
        Program::set_global_integer(program, Global::Current, number);
        ((*program).execute)(program, function, message.as_ptr());
    }
}

/// Tells the game that it is about to make an entity of a map.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_CallPrespawnFunction(prog: *mut Program, ent: *mut Entity) {
    let message = c"QC function SV_OnEntityPreSpawnFunction is missing";
    // SAFETY: the caller guarantees this.
    unsafe { call_for(prog, ent, Known::PreSpawnFunction, message) };
}

/// Tells the game that it has made an entity of a map.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_CallPostspawnFunction(prog: *mut Program, ent: *mut Entity) {
    let message = c"QC function SV_OnEntityPostSpawnFunction is missing";
    // SAFETY: the caller guarantees this.
    unsafe {
        if !(*ent).free {
            call_for(prog, ent, Known::PostSpawnFunction, message);
        }
    }
}

/// Gives the program the text of an entity, if it has a variable for that.
///
/// # Safety
///
/// `program` must be loaded, and all bytes from `start` to `end` belong to one text.
unsafe fn give_text(program: *mut Program, start: *const c_char, end: *const c_char) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let place = PRVM_ED_FindGlobalEval(program, c"__fullspawndata".as_ptr());
        if place.is_null() {
            return;
        }
        let length = end.offset_from(start) as usize;
        let mut copy = ptr::null_mut();
        *place.cast::<c_int>() = PRVM_AllocString(program, length + 1, &mut copy);
        for i in 0..length {
            let byte = *start.add(i);
            // Commands are single lines.
            *copy.add(i) = if byte == b'\n' as c_char {
                b'\t' as c_char
            } else {
                byte
            };
        }
    }
}

/// Runs the function that makes an entity of a map, which has the name of its class. If there is
/// none, the entity is freed. Returns whether it was made.
///
/// # Safety
///
/// `prog` must be loaded, and have the entity. `start` and `data` must be null, or the start and
/// the end of its text.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_CallSpawnFunction(
    prog: *mut Program,
    ent: *mut Entity,
    data: *const c_char,
    start: *const c_char,
) -> bool {
    // SAFETY: the caller guarantees this, and the format fits the argument.
    unsafe {
        if (*ent).free {
            PRVM_ED_Free(prog, ent);
            return false;
        }
        let class = || Program::integer(prog, ent, Field::ClassName);
        if class() == 0 {
            engine::Con_Print(c"No classname for:\n".as_ptr());
            PRVM_ED_Print(prog, ent, ptr::null());
            PRVM_ED_Free(prog, ent);
            return false;
        }
        if !data.is_null() && !start.is_null() {
            give_text(prog, start, data);
        }

        let class = text(prog, class());
        let mut name = [0; MESSAGE];
        let format = c"spawnfunc_%s".as_ptr();
        engine::dpsnprintf(name.as_mut_ptr(), name.len(), format, class);
        let mut function = PRVM_ED_FindFunction(prog, name.as_ptr());
        if function.is_null() && Program::global_float(prog, Global::RequireSpawnPrefix) == 0.0 {
            function = PRVM_ED_FindFunction(prog, class);
        }
        if !function.is_null() {
            run_for(prog, ent, function_number(prog, function), c"");
            return true;
        }
        let message = c"QC function SV_OnEntityNoSpawnFunction is missing";
        if call_for(prog, ent, Known::NoSpawnFunction, message) {
            return true;
        }
        engine::Con_DPrint(c"No spawn function for:\n".as_ptr());
        if setting!(developer) > 0 {
            PRVM_ED_Print(prog, ent, ptr::null());
        }
        PRVM_ED_Free(prog, ent);
        false
    }
}

/// Makes all entities of a map. If the text is wrong, this leaves with `longjmp`.
///
/// # Safety
///
/// `prog` must be loaded, and `data` be a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ED_LoadFromFile(prog: *mut Program, mut data: *const c_char) {
    let (mut read, mut refused, mut made, mut gone) = (0, 0, 0, 0);
    // SAFETY: the caller guarantees this, only the main thread loads maps, and the formats fit the
    // arguments.
    unsafe {
        let title = (*prog).name;
        ALWAYS_AT = Bridge_EntityView().now;
        loop {
            let start = data;
            if !COM_ParseToken_Simple(&mut data, false, false, true) {
                break;
            }
            if !begins_with(b'{') {
                let format = c"PRVM_ED_LoadFromFile: %s: found %s when expecting {";
                fail!(prog, format, title, word());
            }
            let entity = if (*prog).loads_into_world {
                (*prog).loads_into_world = false;
                Program::entity(prog, 0)
            } else {
                PRVM_ED_Alloc(prog)
            };
            if entity != (*prog).entities {
                // What was called for a new entity may have changed it.
                let size = raw::length((*prog).entity_size);
                (*entity).fields.write_bytes(0, size);
            }
            data = PRVM_ED_ParseEdict(prog, data, entity, false);
            read += 1;

            if (*prog)
                .wants_entity
                .is_some_and(|wants| !wants(prog, entity))
            {
                PRVM_ED_Free(prog, entity);
                refused += 1;
                continue;
            }
            PRVM_ED_CallPrespawnFunction(prog, entity);
            if (*entity).free {
                refused += 1;
                continue;
            }
            SV_LinkEdict(entity);
            if !PRVM_ED_CallSpawnFunction(prog, entity, data, start) {
                continue;
            }
            PRVM_ED_CallPostspawnFunction(prog, entity);
            made += 1;
            if (*entity).free {
                gone += 1;
            }
        }
        engine::Con_DPrintf(
            c"%s: %i new entities parsed, %i new inhibited, %i (%i new) spawned (whereas %i removed self, %i stayed)\n".as_ptr(),
            title,
            read,
            refused,
            (*prog).entity_count,
            made,
            gone,
            made - gone,
        );
        ALWAYS_AT = 0.0;
    }
}

// --- breakpoints and watchpoints ---

/// Where a program stops for a message, and what it watches, as the user has entered it.
#[derive(Clone, Copy)]
struct Watched {
    /// A function or the number of a statement.
    statement: [c_char; NAME],
    global: [c_char; NAME],
    entity: c_int,
    field: [c_char; NAME],
}

/// For the programs of the server, the client and the menu.
static mut WATCHED: [Watched; 3] = [Watched {
    statement: [0; NAME],
    global: [0; NAME],
    entity: 0,
    field: [0; NAME],
}; 3];

/// What the user has entered for a program.
///
/// # Safety
///
/// `program` must be one of the three.
unsafe fn watched_by(program: *mut Program) -> *mut Watched {
    // SAFETY: the caller guarantees this.
    unsafe {
        let number = program.offset_from(server_program()) as usize;
        (&raw mut WATCHED).cast::<Watched>().add(number)
    }
}

/// Prints a message and where the program is.
///
/// # Safety
///
/// `prog` must be loaded, and `text` a string.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_Breakpoint(
    prog: *mut Program,
    stack_index: c_int,
    text: *const c_char,
) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        engine::Con_Printf(c"PRVM_Breakpoint: %s\n".as_ptr(), text);
        PRVM_PrintState(prog, stack_index);
        if prvm_breakpointdump.integer() != 0 {
            let mut name = [0; MESSAGE];
            let format = c"breakpoint-%s.dmp".as_ptr();
            engine::dpsnprintf(name.as_mut_ptr(), name.len(), format, (*prog).name);
            SV_Savegame_to(prog, name.as_ptr());
        }
    }
}

/// How many bytes of a value are watched.
fn watched_size(kind: u32) -> usize {
    if kind & !kind::SAVED == kind::VECTOR {
        12
    } else {
        4
    }
}

/// Prints a message if the value `n` isn't `o`, and remembers it.
///
/// # Safety
///
/// `prog` must be loaded, `text` a string, and both values have this type.
#[cfg_attr(not(feature = "oracle"), unsafe(no_mangle))]
pub unsafe extern "C" fn PRVM_Watchpoint(
    prog: *mut Program,
    stack_index: c_int,
    text: *const c_char,
    r#type: c_uint,
    o: *mut Value,
    n: *mut Value,
) {
    let size = watched_size(r#type);
    // SAFETY: the caller guarantees this, and the format fits the arguments.
    unsafe {
        if raw::slice(o.cast::<u8>(), size) == raw::slice(n.cast::<u8>(), size) {
            return;
        }
        let mut message = [0; MESSAGE];
        let [mut before, mut after] = [[0; 128]; 2];
        PRVM_UglyValueString(prog, r#type, o, before.as_mut_ptr(), before.len());
        PRVM_UglyValueString(prog, r#type, n, after.as_mut_ptr(), after.len());
        engine::dpsnprintf(
            message.as_mut_ptr(),
            message.len(),
            c"%s: %s -> %s".as_ptr(),
            text,
            before.as_ptr(),
            after.as_ptr(),
        );
        PRVM_Breakpoint(prog, stack_index, message.as_ptr());
        ptr::copy(n.cast::<u8>(), o.cast::<u8>(), size);
    }
}

/// Finds the breakpoint of a program.
///
/// # Safety
///
/// `program` must be loaded, and `wanted` a string.
unsafe fn update_breakpoint(program: *mut Program, wanted: *const c_char) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let title = (*program).name;
        if *wanted == 0 {
            (*program).break_statement = -1;
            return;
        }
        if (*wanted as u8).is_ascii_digit() {
            (*program).break_statement = atoi(wanted);
            (*program).break_level = 0;
        } else {
            let function = PRVM_ED_FindFunction(program, wanted);
            if function.is_null() {
                let format = c"%s progs: no function or statement named %s to break on!\n";
                engine::Con_Printf(format.as_ptr(), title, wanted);
                (*program).break_statement = -1;
            } else {
                (*program).break_statement = (*function).first_statement;
                (*program).break_level = 1;
            }
        }
        let statement = (*program).break_statement;
        // This is also printed if there is none, but not for functions of the engine.
        if statement >= -1 {
            let format = c"%s progs: breakpoint is at statement %d\n".as_ptr();
            engine::Con_Printf(format, title, statement);
        }
    }
}

/// Finds the global variable that is watched, and remembers its value.
///
/// # Safety
///
/// As for [`update_breakpoint`].
unsafe fn update_watched_global(program: *mut Program, wanted: *const c_char) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments.
    unsafe {
        let title = (*program).name;
        (*program).watched_global_kind = kind::VOID as c_int;
        if *wanted == 0 {
            return;
        }
        let global = PRVM_ED_FindGlobal(program, wanted);
        if global.is_null() {
            let format = c"%s progs: no global named '%s' to watch!\n".as_ptr();
            engine::Con_Printf(format, title, wanted);
        } else if let Some(value) = global_value(program, global) {
            (*program).watched_global = (*global).place as c_int;
            (*program).watched_global_kind = (*global).kind as c_int;
            let to = (&raw mut (*program).watched_global_value).cast::<u8>();
            ptr::copy_nonoverlapping(value.cast(), to, watched_size((*global).kind));
        }
        if (*program).watched_global_kind != kind::VOID as c_int {
            let format = c"%s progs: global watchpoint is at global index %d\n".as_ptr();
            engine::Con_Printf(format, title, (*program).watched_global);
        }
    }
}

/// The same for a field of an entity. If the number of the entity is below 0, this leaves with
/// `longjmp`.
///
/// # Safety
///
/// As for [`update_breakpoint`].
unsafe fn update_watched_field(program: *mut Program, entity: c_int, wanted: *const c_char) {
    // SAFETY: the caller guarantees this, and the formats fit the arguments. Each field that is
    // watched is inside the entities.
    unsafe {
        let title = (*program).name;
        (*program).watched_field_kind = kind::VOID as c_int;
        if *wanted == 0 {
            return;
        }
        let field = PRVM_ED_FindField(program, wanted);
        if field.is_null() {
            let format = c"%s progs: no field named '%s' to watch!\n".as_ptr();
            engine::Con_Printf(format, title, wanted);
        } else if known_place(
            (*field).place as c_int,
            size((*field).kind),
            (*program).entity_size,
        )
        .is_some()
        {
            let size = watched_size((*field).kind);
            (*program).watched_entity = entity;
            (*program).watched_field = (*field).place as c_int;
            (*program).watched_field_kind = (*field).kind as c_int;
            let to = (&raw mut (*program).watched_field_value).cast::<u8>();
            if entity < (*program).entity_count {
                let entity = Program::entity(program, entity);
                // Entities that don't exist yet will be empty.
                if (*program).entities.is_null() {
                    to.write_bytes(0, size);
                } else if let Some(value) = field_value(program, entity, field) {
                    ptr::copy_nonoverlapping(value.cast(), to, size);
                }
            } else {
                to.write_bytes(0, size);
            }
        }
        // C asks for the entity here, not for the type.
        if (*program).watched_entity != 0 {
            let format =
                c"%s progs: edict field watchpoint is at edict %d field index %d\n".as_ptr();
            let (entity, field) = ((*program).watched_entity, (*program).watched_field);
            engine::Con_Printf(format, title, entity, field);
        }
    }
}

/// Finds the breakpoint and what is watched again, because the user has changed them or the
/// program was loaded.
///
/// # Safety
///
/// `prog` must be the program of the server, the client or the menu.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_UpdateBreakpoints(prog: *mut Program) {
    // SAFETY: the caller guarantees this, and the texts are strings.
    unsafe {
        if !(*prog).loaded {
            return;
        }
        let watched = watched_by(prog);
        update_breakpoint(prog, (&raw const (*watched).statement).cast());
        update_watched_global(prog, (&raw const (*watched).global).cast());
        let field = (&raw const (*watched).field).cast();
        update_watched_field(prog, (*watched).entity, field);
    }
}

/// A command that sets a breakpoint or something to watch if it has `count` arguments, and removes
/// it if only the program is given. `list` is where the last argument goes.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
unsafe fn watch(
    cmd: *mut c_void,
    count: c_int,
    usage: &CStr,
    function: &CStr,
    list: impl Fn(*mut Watched) -> *mut [c_char; NAME],
) {
    let command = Command(cmd);
    // SAFETY: the caller guarantees this.
    unsafe {
        let arguments = command.count();
        let program = if arguments == 2 {
            PRVM_FriendlyProgFromString(command.word(1))
        } else if arguments == count {
            // Before the program is loaded, too.
            PRVM_ProgFromString(command.word(1))
        } else {
            engine::Con_Printf(c"%s".as_ptr(), usage.as_ptr());
            return;
        };
        if program.is_null() {
            return;
        }
        let watched = watched_by(program);
        let place = list(watched).cast::<c_char>();
        if arguments == 2 {
            *place = 0;
        } else {
            if count == 4 {
                (*watched).entity = atoi(command.word(2));
            }
            copy_string!(place, NAME, command.word(count - 1), function);
        }
        PRVM_UpdateBreakpoints(program);
    }
}

/// The command `prvm_breakpoint`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Breakpoint_f(cmd: *mut c_void) {
    let usage = c"prvm_breakpoint <program name> <function name | statement>\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        watch(cmd, 3, usage, c"PRVM_Breakpoint_f", |watched| {
            &raw mut (*watched).statement
        });
    }
}

/// The command `prvm_globalwatchpoint`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_GlobalWatchpoint_f(cmd: *mut c_void) {
    let usage = c"prvm_globalwatchpoint <program name> <global name>\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        watch(cmd, 3, usage, c"PRVM_GlobalWatchpoint_f", |watched| {
            &raw mut (*watched).global
        });
    }
}

/// The command `prvm_edictwatchpoint`.
///
/// # Safety
///
/// See [`PRVM_ED_PrintEdicts_f`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_EdictWatchpoint_f(cmd: *mut c_void) {
    let usage = c"prvm_edictwatchpoint <program name> <edict number> <field name>\n";
    // SAFETY: the caller guarantees this.
    unsafe {
        watch(cmd, 4, usage, c"PRVM_EdictWatchpoint_f", |watched| {
            &raw mut (*watched).field
        });
    }
}
