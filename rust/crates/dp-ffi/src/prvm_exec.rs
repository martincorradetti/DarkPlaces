//! Replaces `prvm_exec.c` and `prvm_execprogram.h`; declared in `progsvm.h`.
//!
//! Runs QuakeC programs. A program is a list of statements that work on its global variables,
//! which are numbers of 32 bits. The engine calls a function of a program with one of the
//! `ExecuteProgram` functions, and the program calls functions of the engine, which can do the
//! same again. Errors leave everything with `longjmp`, so nothing here has a destructor.

use core::ffi::{CStr, c_char, c_int, c_uint, c_void};
use core::ptr;

use dp_physics::whole;

use crate::engine::{self, Setting};
use crate::program::{Entity, Field, Function, Global, Program, Statement, Value};

const FILE: &CStr = c"prvm_exec.rs";

/// Where the addresses of global variables start, `PRVM_GLOBALSBASE`. The fields of the
/// entities follow after them.
const BASE: u32 = 0x8000_0000;
/// How many jumps a function can make until it counts as one that never ends.
const LONGEST: c_int = 10_000_000;
/// The largest number of functions that wait for others, `PRVM_MAX_STACK_DEPTH`.
const DEEPEST: c_int = 1024;
/// `PRVM_LOCALSTACK_SIZE`
const LOCALS: c_int = 16384;
/// `PRVM_OP_STATE`: the program can use [`op::STATE`].
const HAS_STATES: c_uint = 1;
/// `ev_void`
const NOTHING: c_int = 0;

// Where a program and the engine leave the result and the arguments of functions.
const RESULT: usize = 1;
const ARGUMENTS: usize = 4;

// What `prvm_coverage` tells about.
const FUNCTIONS: c_int = 1;
const STATEMENTS: c_int = 4;

/// Makes the numbers of the instructions, and their names for messages. Some of those start
/// with a color.
macro_rules! instructions {
    ($($name:ident = $number:literal, $text:literal;)*) => {
        $(pub const $name: u32 = $number;)*

        /// What an instruction is called, if it exists.
        pub fn name(op: u32) -> Option<&'static CStr> {
            match op {
                $($number => Some($text),)*
                _ => None,
            }
        }
    };
}

/// `opcode_t`. `F` is a number, `V` a vector, `S` a text, `E` or `ENT` an entity, `FLD` a field, `FNC` a
/// function, `I` an integer, `U` one without a sign and `P` an address.
#[allow(missing_docs, dead_code)]
mod op {
    use core::ffi::CStr;

    instructions! {
        DONE = 0, c"^5DONE";
        MUL_F = 1, c"MUL_F";
        MUL_V = 2, c"MUL_V";
        MUL_FV = 3, c"MUL_FV";
        MUL_VF = 4, c"MUL_VF";
        DIV_F = 5, c"DIV_F";
        ADD_F = 6, c"ADD_F";
        ADD_V = 7, c"ADD_V";
        SUB_F = 8, c"SUB_F";
        SUB_V = 9, c"SUB_V";
        EQ_F = 10, c"^2EQ_F";
        EQ_V = 11, c"^2EQ_V";
        EQ_S = 12, c"^2EQ_S";
        EQ_E = 13, c"^2EQ_E";
        EQ_FNC = 14, c"^2EQ_FNC";
        NE_F = 15, c"^2NE_F";
        NE_V = 16, c"^2NE_V";
        NE_S = 17, c"^2NE_S";
        NE_E = 18, c"^2NE_E";
        NE_FNC = 19, c"^2NE_FNC";
        LE_F = 20, c"^2LE_F";
        GE_F = 21, c"^2GE_F";
        LT_F = 22, c"^2LT_F";
        GT_F = 23, c"^2GT_F";
        LOAD_F = 24, c"^6LOAD_F";
        LOAD_V = 25, c"^6LOAD_V";
        LOAD_S = 26, c"^6LOAD_S";
        LOAD_ENT = 27, c"^6LOAD_ENT";
        LOAD_FLD = 28, c"^6LOAD_FLD";
        LOAD_FNC = 29, c"^6LOAD_FNC";
        ADDRESS = 30, c"^1ADDRESS";
        STORE_F = 31, c"STORE_F";
        STORE_V = 32, c"STORE_V";
        STORE_S = 33, c"STORE_S";
        STORE_ENT = 34, c"STORE_ENT";
        STORE_FLD = 35, c"STORE_FLD";
        STORE_FNC = 36, c"STORE_FNC";
        STOREP_F = 37, c"^1STOREP_F";
        STOREP_V = 38, c"^1STOREP_V";
        STOREP_S = 39, c"^1STOREP_S";
        STOREP_ENT = 40, c"^1STOREP_ENT";
        STOREP_FLD = 41, c"^1STOREP_FLD";
        STOREP_FNC = 42, c"^1STOREP_FNC";
        RETURN = 43, c"^5RETURN";
        NOT_F = 44, c"^2NOT_F";
        NOT_V = 45, c"^2NOT_V";
        NOT_S = 46, c"^2NOT_S";
        NOT_ENT = 47, c"^2NOT_ENT";
        NOT_FNC = 48, c"^2NOT_FNC";
        IF = 49, c"^5IF";
        IFNOT = 50, c"^5IFNOT";
        CALL0 = 51, c"^3CALL0";
        CALL1 = 52, c"^3CALL1";
        CALL2 = 53, c"^3CALL2";
        CALL3 = 54, c"^3CALL3";
        CALL4 = 55, c"^3CALL4";
        CALL5 = 56, c"^3CALL5";
        CALL6 = 57, c"^3CALL6";
        CALL7 = 58, c"^3CALL7";
        CALL8 = 59, c"^3CALL8";
        STATE = 60, c"^1STATE";
        GOTO = 61, c"^5GOTO";
        AND_F = 62, c"^2AND_F";
        OR_F = 63, c"^2OR_F";
        BITAND_F = 64, c"BITAND_F";
        BITOR_F = 65, c"BITOR_F";
        STORE_I = 113, c"STORE_I";
        ADD_I = 116, c"ADD_I";
        ADD_FI = 117, c"ADD_FI";
        ADD_IF = 118, c"ADD_IF";
        SUB_I = 119, c"SUB_I";
        SUB_FI = 120, c"SUB_FI";
        SUB_IF = 121, c"SUB_IF";
        CONV_ITOF = 122, c"CONV_ITOF";
        CONV_FTOI = 123, c"CONV_FTOI";
        LOAD_I = 126, c"^6LOAD_I";
        STOREP_I = 127, c"^1STOREP_I";
        BITAND_I = 130, c"BITAND_I";
        BITOR_I = 131, c"BITOR_I";
        MUL_I = 132, c"MUL_I";
        DIV_I = 133, c"DIV_I";
        EQ_I = 134, c"EQ_I";
        NE_I = 135, c"NE_I";
        NOT_I = 138, c"NOT_I";
        DIV_VF = 139, c"DIV_VF";
        RSHIFT_I = 141, c"RSHIFT_I";
        LSHIFT_I = 142, c"LSHIFT_I";
        GLOBALADDRESS = 143, c"GLOBALADDRESS";
        ADD_PIW = 144, c"ADD_PIW";
        LOADA_F = 145, c"LOADA_F";
        LOADA_V = 146, c"LOADA_V";
        LOADA_S = 147, c"LOADA_S";
        LOADA_ENT = 148, c"LOADA_ENT";
        LOADA_FLD = 149, c"LOADA_FLD";
        LOADA_FNC = 150, c"LOADA_FNC";
        LOADA_I = 151, c"LOADA_I";
        STORE_P = 152, c"STORE_P";
        LOAD_P = 153, c"^6FIELD_P";
        LOADP_F = 154, c"LOADP_F";
        LOADP_V = 155, c"LOADP_V";
        LOADP_S = 156, c"LOADP_S";
        LOADP_ENT = 157, c"LOADP_ENT";
        LOADP_FLD = 158, c"LOADP_FLD";
        LOADP_FNC = 159, c"LOADP_FNC";
        LOADP_I = 160, c"LOADP_I";
        LE_I = 161, c"LE_I";
        GE_I = 162, c"GE_I";
        LT_I = 163, c"LT_I";
        GT_I = 164, c"GT_I";
        LE_IF = 165, c"LE_IF";
        GE_IF = 166, c"GE_IF";
        LT_IF = 167, c"LT_IF";
        GT_IF = 168, c"GT_IF";
        LE_FI = 169, c"LE_FI";
        GE_FI = 170, c"GE_FI";
        LT_FI = 171, c"LT_FI";
        GT_FI = 172, c"GT_FI";
        EQ_IF = 173, c"EQ_IF";
        EQ_FI = 174, c"EQ_FI";
        MUL_IF = 179, c"MUL_IF";
        MUL_FI = 180, c"MUL_FI";
        MUL_VI = 181, c"MUL_VI";
        DIV_IF = 183, c"DIV_IF";
        DIV_FI = 184, c"DIV_FI";
        BITAND_IF = 185, c"BITAND_IF";
        BITOR_IF = 186, c"BITOR_IF";
        BITAND_FI = 187, c"BITAND_FI";
        BITOR_FI = 188, c"BITOR_FI";
        AND_I = 189, c"AND_I";
        OR_I = 190, c"OR_I";
        AND_IF = 191, c"AND_IF";
        OR_IF = 192, c"OR_IF";
        AND_FI = 193, c"AND_FI";
        OR_FI = 194, c"OR_FI";
        NE_IF = 195, c"NE_IF";
        NE_FI = 196, c"NE_FI";
        GSTOREP_I = 197, c"GSTOREP_I";
        GSTOREP_F = 198, c"GSTOREP_F";
        GSTOREP_ENT = 199, c"GSTOREP_ENT";
        GSTOREP_FLD = 200, c"GSTOREP_FLD";
        GSTOREP_S = 201, c"GSTOREP_S";
        GSTOREP_FNC = 202, c"GSTOREP_FNC";
        GSTOREP_V = 203, c"GSTOREP_V";
        GLOAD_I = 205, c"GLOAD_I";
        GLOAD_F = 206, c"GLOAD_F";
        GLOAD_FLD = 207, c"GLOAD_FLD";
        GLOAD_ENT = 208, c"GLOAD_ENT";
        GLOAD_S = 209, c"GLOAD_S";
        GLOAD_FNC = 210, c"GLOAD_FNC";
        BOUNDCHECK = 211, c"BOUNDCHECK";
        GLOAD_V = 216, c"GLOAD_V";
        LE_U = 225, c"^2LE_U";
        LT_U = 226, c"^2LT_U";
        DIV_U = 227, c"DIV_U";
        RSHIFT_U = 228, c"RSHIFT_U";
        // Not an instruction any more, but it still has a name.
        GADDRESS = 204, c"GADDRESS";
    }
}

unsafe extern "C" {
    static mut prvm_coverage: Setting;
    static mut prvm_statementprofiling: Setting;
    static mut prvm_timeprofiling: Setting;
    static mut prvm_traceqc: Setting;
    static mut prvm_garbagecollection_enable: Setting;
    static mut prvm_gameplayfix_div0is0: Setting;
    static mut prvm_errordump: Setting;
    static mut developer_insane: Setting;
    static mut prvm_runawaycheck: bool;

    /// The time in seconds, which can jump.
    fn Sys_DirtyTime() -> f64;
    fn strcmp(a: *const c_char, b: *const c_char) -> c_int;
    fn atoi(text: *const c_char) -> c_int;
    fn dp_stpecpy(to: *mut c_char, end: *mut c_char, from: *const c_char) -> *mut c_char;

    /// A text of a program, or an empty one if it doesn't have it. Also tells the garbage
    /// collection that the text is in use.
    fn PRVM_GetString(program: *mut Program, text: c_int) -> *const c_char;
    /// Prints a warning about a program, in the manner of `printf`.
    fn VM_Warning(program: *mut Program, format: *const c_char, ...);
    fn PRVM_ED_FieldAtOfs(program: *mut Program, place: c_uint) -> *const Definition;
    fn PRVM_ED_Print(program: *mut Program, entity: *mut Entity, wildcard: *const c_char);
    fn PRVM_ED_FindFunction(program: *mut Program, name: *const c_char) -> *mut Function;
    /// The program with this name, or null after a message.
    fn PRVM_FriendlyProgFromString(name: *const c_char) -> *mut Program;
    /// Writes the name and the value of a global variable, and returns `line`.
    fn PRVM_GlobalString(
        program: *mut Program,
        place: c_int,
        line: *mut c_char,
        size: usize,
    ) -> *const c_char;
    /// Prints a message and where the program is if the value has changed.
    fn PRVM_Watchpoint(
        program: *mut Program,
        level: c_int,
        text: *const c_char,
        kind: c_int,
        before: *mut Value,
        now: *mut Value,
    );
    fn PRVM_Breakpoint(program: *mut Program, level: c_int, text: *const c_char);
    fn PRVM_Prog_Reset(program: *mut Program);
    fn SV_Savegame_to(program: *mut Program, name: *const c_char);
    fn SV_FlushBroadcastMessages();

    /// The programs of the server, the client and the menu, in this order.
    fn Bridge_Programs(count: *mut c_int) -> *mut Program;
    fn Bridge_ArgumentCount(command: *mut c_void) -> c_int;
    fn Bridge_Argument(command: *mut c_void, number: c_int) -> *const c_char;
}

/// `mdef_t`: a variable of a program.
#[repr(C)]
struct Definition {
    kind: u32,
    place: u32,
    name: c_int,
}

/// Whether a setting for finding problems is on. Has all bits of `prvm_coverage`.
macro_rules! setting {
    ($setting:ident) => {
        (*&raw const $setting).integer
    };
}

/// Stops the program with a message, and leaves with `longjmp`.
macro_rules! fail {
    ($program:expr, $format:expr $(, $argument:expr)*) => {
        ((*$program).error)($format.as_ptr() $(, $argument)*)
    };
}

/// The same for errors that have the name of the program.
macro_rules! fail_in {
    ($program:expr, $format:expr $(, $argument:expr)*) => {
        fail!($program, $format, (*$program).name $(, $argument)*)
    };
}

/// Where a statement is in its program.
///
/// # Safety
///
/// The program must have the statement.
unsafe fn place_of(program: *const Program, statement: *const Statement) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { statement.offset_from((*program).statements) as c_int }
}

/// A text of a program for a message.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn text(program: *mut Program, text: c_int) -> *const c_char {
    // SAFETY: the caller guarantees this.
    unsafe { PRVM_GetString(program, text) }
}

/// Prints a statement, with the values of its global variables.
///
/// # Safety
///
/// The program must have the statement and be in a function.
#[cold]
unsafe fn print_statement(program: *mut Program, statement: *const Statement) {
    // SAFETY: the caller guarantees this. What isn't a variable of the program has no value to print.
    unsafe {
        let place = place_of(program, statement);
        let mut buffer = [0; engine::MAX_INPUTLINE as usize];
        let size = buffer.len();
        let buffer: *mut c_char = buffer.as_mut_ptr();
        engine::Con_Printf(c"s%i: ".as_ptr(), place);
        if !(*program).lines.is_null() {
            let file = text(program, (*(*program).function).file);
            let line = *(*program).lines.offset(place as isize);
            if (*program).columns.is_null() {
                engine::Con_Printf(c"%s:%i: ".as_ptr(), file, line);
            } else {
                let column = *(*program).columns.offset(place as isize);
                engine::Con_Printf(c"%s:%i:%i: ".as_ptr(), file, line, column);
            }
        }
        if setting!(prvm_statementprofiling) != 0 {
            let count = *(*program).statement_counts.offset(place as isize);
            engine::Con_Printf(c"%7.0f ".as_ptr(), count);
        }

        let Statement { op, operands } = *statement;
        let name = match op::name(op) {
            Some(name) => name.as_ptr(),
            None => {
                engine::dpsnprintf(buffer, size, c"OPCODE_%u".as_ptr(), op);
                buffer.cast_const()
            }
        };
        engine::Con_Printf(c"%s ".as_ptr(), name);
        let name = CStr::from_ptr(name).to_bytes();
        // Some start with a color, which can't be seen.
        let length = name.len() - if name[0] == b'^' { 2 } else { 0 };
        for _ in length..10 {
            engine::Con_Print(c" ".as_ptr());
        }

        let variable = |operand| {
            if operand < (*program).global_count {
                PRVM_GlobalString(program, operand, buffer, size)
            } else {
                engine::dpsnprintf(buffer, size, c"GLOBAL%i".as_ptr(), operand);
                buffer
            }
        };
        if op == op::GOTO {
            engine::Con_Printf(c"statement %i".as_ptr(), place + operands[0]);
        } else if operands[0] >= 0 {
            engine::Con_Printf(c"%s".as_ptr(), variable(operands[0]));
        }
        if op == op::IF || op == op::IFNOT {
            engine::Con_Printf(c", statement %i".as_ptr(), place + operands[1]);
        } else if operands[1] >= 0 {
            engine::Con_Printf(c", %s".as_ptr(), variable(operands[1]));
        }
        if operands[2] >= 0 {
            engine::Con_Printf(c", %s".as_ptr(), variable(operands[2]));
        }
        engine::Con_Print(c"\n".as_ptr());
    }
}

/// Prints all statements of a function.
///
/// # Safety
///
/// The program must be loaded, and `name` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_PrintFunctionStatements(prog: *mut Program, name: *const c_char) {
    // SAFETY: the caller guarantees this. The loader checks where functions start.
    unsafe {
        let title = (*prog).name;
        let function = PRVM_ED_FindFunction(prog, name);
        if function.is_null() {
            let format = c"%s progs: no function named %s\n";
            engine::Con_Printf(format.as_ptr(), title, name);
            return;
        }
        let first = (*function).first_statement;
        if first < 0 {
            let format = c"%s progs: function %s is builtin #%i\n";
            engine::Con_Printf(format.as_ptr(), title, name, first.wrapping_neg());
            return;
        }

        // It ends where the next one starts.
        let mut end = (*prog).statement_count;
        for i in 0..(*prog).function_count {
            let other = (*(*prog).functions.offset(i as isize)).first_statement;
            if first < other && other < end {
                end = other;
            }
        }

        let Function {
            first_local,
            locals,
            ..
        } = *function;
        let format = c"%s progs: disassembly of function %s (statements %i-%i, locals %i-%i):\n";
        let last_local = first_local.wrapping_add(locals).wrapping_sub(1);
        engine::Con_Printf(
            format.as_ptr(),
            title,
            name,
            first,
            end,
            first_local,
            last_local,
        );
        (*prog).function = function;
        let has_coverage = setting!(prvm_coverage) & STATEMENTS != 0;
        for i in first..end {
            print_statement(prog, (*prog).statements.offset(i as isize));
            if !has_coverage {
                *(*prog).statement_counts.offset(i as isize) = 0.0;
            }
        }
        if has_coverage {
            let message = c"Collecting statement coverage, not flushing statement profile.\n";
            engine::Con_Printf(message.as_ptr());
        }
    }
}

/// The command `prvm_printfunction`.
///
/// # Safety
///
/// `cmd` must be the source of a command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_PrintFunction_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if Bridge_ArgumentCount(cmd) != 3 {
            let message = c"usage: prvm_printfunction <program name> <function name>\n";
            engine::Con_Printf(message.as_ptr());
            return;
        }
        let program = PRVM_FriendlyProgFromString(Bridge_Argument(cmd, 1));
        if !program.is_null() {
            PRVM_PrintFunctionStatements(program, Bridge_Argument(cmd, 2));
        }
    }
}

/// Stores where the program is on top of the functions that wait, for the messages about them.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn store_place(program: *mut Program) {
    // SAFETY: the caller guarantees this. There is space for one more than the largest number.
    unsafe {
        let top = &mut (*program).stack[(*program).depth as usize];
        top.statement = (*program).statement;
        top.function = (*program).function;
    }
}

/// Whether the program knows the line of a statement in the source. The current statement can be
/// the one before the first, if the program has just jumped there.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn has_line(program: *const Program, statement: c_int) -> bool {
    // SAFETY: the caller guarantees this.
    unsafe {
        let statements = 0..(*program).statement_count;
        !(*program).lines.is_null() && statements.contains(&statement)
    }
}

/// Prints which functions wait for others.
///
/// # Safety
///
/// The program must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_StackTrace(prog: *mut Program) {
    // SAFETY: the caller guarantees this. The places were stored by this file.
    unsafe {
        store_place(prog);
        for i in (1..=(*prog).depth as usize).rev() {
            let frame = &(*prog).stack[i];
            let (statement, function) = (frame.statement, frame.function);
            if function.is_null() {
                engine::Con_Print(c"<NULL FUNCTION>\n".as_ptr());
                continue;
            }
            let file = text(prog, (*function).file);
            let name = text(prog, (*function).name);
            let place = statement.wrapping_sub((*function).first_statement);
            if !has_line(prog, statement) {
                let format = c"%12s : %s : statement %i\n";
                engine::Con_Printf(format.as_ptr(), file, name, place);
                continue;
            }
            let line = *(*prog).lines.offset(statement as isize);
            if (*prog).columns.is_null() {
                let format = c"%12s:%i : %s : statement %i\n";
                engine::Con_Printf(format.as_ptr(), file, line, name, place);
            } else {
                let column = *(*prog).columns.offset(statement as isize);
                let format = c"%12s:%i:%i : %s : statement %i\n";
                engine::Con_Printf(format.as_ptr(), file, line, column, name, place);
            }
        }
    }
}

/// Writes which functions wait for others in one line.
///
/// # Safety
///
/// The program must be loaded or null, and `buf` have so many bytes, at least one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ShortStackTrace(
    prog: *mut Program,
    buf: *mut c_char,
    bufsize: usize,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if prog.is_null() {
            let text = c"<NO PROG>".as_ptr();
            let function = c"PRVM_ShortStackTrace".as_ptr();
            engine::dp__strlcpy(buf, text, bufsize, function, line!());
            return;
        }
        let length = engine::dpsnprintf(buf, bufsize, c"(%s) ".as_ptr(), (*prog).name);
        let mut next = buf.offset(length.max(0) as isize);
        let end = buf.add(bufsize);

        store_place(prog);
        for i in (1..=(*prog).depth as usize).rev() {
            let frame = &(*prog).stack[i];
            let (statement, function) = (frame.statement, frame.function);
            let mut line = [0; 1024];
            let line = if function.is_null() {
                c"<NULL> ".as_ptr()
            } else {
                engine::dpsnprintf(
                    line.as_mut_ptr(),
                    line.len(),
                    c"%s:%s(%i) ".as_ptr(),
                    text(prog, (*function).file),
                    text(prog, (*function).name),
                    statement.wrapping_sub((*function).first_statement),
                );
                line.as_ptr()
            };
            next = dp_stpecpy(next, end, line);
            if next == end {
                break;
            }
        }
    }
}

/// The function with the highest result, if that is above 0. The first one of several.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn highest(
    program: *mut Program,
    measure: impl Fn(&Function) -> f64,
) -> Option<(*mut Function, f64)> {
    let mut best = None;
    let mut max = 0.0;
    // SAFETY: the caller guarantees this.
    unsafe {
        for i in 0..(*program).function_count {
            let function = (*program).functions.offset(i as isize);
            let value = measure(&*function);
            if max < value {
                max = value;
                best = Some((function, value));
            }
        }
    }
    best
}

/// Prints how long the functions took that the engine has called, and starts again.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn print_calls(program: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        engine::Con_Printf(c"%s Call Profile:\n".as_ptr(), (*program).name);
        let mut sum = 0.0;
        while let Some((function, time)) = highest(program, |function| function.engine_time) {
            sum += time;
            let name = text(program, (*function).name);
            engine::Con_Printf(c"%9.4f %s\n".as_ptr(), time, name);
            (*function).engine_time = 0.0;
        }
        let now = Sys_DirtyTime();
        let format = c"Total time since last profile reset: %9.4f\n";
        engine::Con_Printf(format.as_ptr(), now - (*program).profile_time);
        let format = c"       - used by QC code of this VM: %9.4f\n";
        engine::Con_Printf(format.as_ptr(), sum);
        (*program).profile_time = now;
    }
}

/// Prints what the functions have cost, and starts again. `sortby` is not 0 to include the
/// functions that they call.
///
/// # Safety
///
/// The program must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Profile(
    prog: *mut Program,
    maxfunctions: c_int,
    mut mintime: f64,
    sortby: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let is_timed = setting!(prvm_timeprofiling) != 0;
        let title = (*prog).name;
        if is_timed {
            let format = c"%s Profile:\n[CallCount]      [Time] [BuiltinTm] [Statement] [BuiltinCt] [TimeTotal] [StmtTotal] [BltnTotal] [self]\n";
            engine::Con_Printf(format.as_ptr(), title);
        } else {
            // Each statement counts as about 0.1 microseconds.
            mintime *= 10_000_000.0;
            let format = c"%s Profile:\n[CallCount] [Statement] [BuiltinCt] [StmtTotal] [BltnTotal] [self]\n";
            engine::Con_Printf(format.as_ptr(), title);
        }

        let measure = |f: &Function| match (is_timed, sortby != 0) {
            (true, true) if f.first_statement < 0 => f.time,
            (true, true) => f.total_time,
            (true, false) => f.time + f.builtin_time,
            (false, true) => f.total_statements + f.total_builtins + f.calls,
            (false, false) => f.statements + f.builtins + f.calls,
        };
        let mut printed = 0;
        while let Some((function, cost)) = highest(prog, measure) {
            let f = &mut *function;
            if printed < maxfunctions && cost > mintime {
                let name = text(prog, f.name);
                let is_builtin = f.first_statement < 0;
                if is_timed && is_builtin {
                    let format = c"%11.0f %11.6f ------------- builtin ------------- %11.6f ----------- builtin ----------- %s\n";
                    engine::Con_Printf(format.as_ptr(), f.calls, f.time, f.time, name);
                } else if is_timed {
                    let format =
                        c"%11.0f %11.6f %11.6f %11.0f %11.0f %11.6f %11.0f %11.0f %6.2f%% %s\n";
                    let share = if f.total_time > 0.0 {
                        f.time * 100.0 / f.total_time
                    } else {
                        -99.99
                    };
                    engine::Con_Printf(
                        format.as_ptr(),
                        f.calls,
                        f.time,
                        f.builtin_time,
                        f.statements,
                        f.builtins,
                        f.total_time,
                        f.total_statements,
                        f.total_builtins,
                        share,
                        name,
                    );
                } else if is_builtin {
                    let format =
                        c"%11.0f ----------------------- builtin ----------------------- %s\n";
                    engine::Con_Printf(format.as_ptr(), f.calls, name);
                } else {
                    let format = c"%11.0f %11.0f %11.0f %11.0f %11.0f %6.2f%% %s\n";
                    let total = f.total_statements + f.total_builtins;
                    let share = (f.statements + f.builtins) * 100.0 / total;
                    engine::Con_Printf(
                        format.as_ptr(),
                        f.calls,
                        f.statements,
                        f.builtins,
                        f.total_statements,
                        f.total_builtins,
                        share,
                        name,
                    );
                }
            }
            printed += 1;
            f.statements = 0.0;
            f.time = 0.0;
            f.builtin_time = 0.0;
            f.builtins = 0.0;
            f.total_statements = 0.0;
            f.total_time = 0.0;
            f.total_builtins = 0.0;
            f.calls = 0.0;
        }
    }
}

/// The command `prvm_callprofile`.
///
/// # Safety
///
/// `cmd` must be the source of a command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_CallProfile_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if Bridge_ArgumentCount(cmd) != 2 {
            engine::Con_Print(c"prvm_callprofile <program name>\n".as_ptr());
            return;
        }
        let program = PRVM_FriendlyProgFromString(Bridge_Argument(cmd, 1));
        if !program.is_null() {
            print_calls(program);
        }
    }
}

/// The commands `prvm_profile` and `prvm_childprofile`.
///
/// # Safety
///
/// `cmd` must be the source of a command.
unsafe fn profile(cmd: *mut c_void, usage: &CStr, sortby: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        if setting!(prvm_coverage) & FUNCTIONS != 0 {
            let message = c"Collecting function coverage, cannot profile - sorry!\n";
            engine::Con_Printf(message.as_ptr());
            return;
        }
        let most = match Bridge_ArgumentCount(cmd) {
            3 => atoi(Bridge_Argument(cmd, 2)),
            2 => 1 << 30,
            _ => {
                engine::Con_Print(usage.as_ptr());
                return;
            }
        };
        let program = PRVM_FriendlyProgFromString(Bridge_Argument(cmd, 1));
        if !program.is_null() {
            PRVM_Profile(program, most, 0.0, sortby);
        }
    }
}

/// The command `prvm_profile`.
///
/// # Safety
///
/// `cmd` must be the source of a command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Profile_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { profile(cmd, c"prvm_profile <program name>\n", 0) }
}

/// The command `prvm_childprofile`.
///
/// # Safety
///
/// `cmd` must be the source of a command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ChildProfile_f(cmd: *mut c_void) {
    // SAFETY: the caller guarantees this.
    unsafe { profile(cmd, c"prvm_childprofile <program name>\n", 1) }
}

/// Prints the last statements, and which functions wait for others. `stack_index` is how many
/// functions to go back for the statements.
///
/// # Safety
///
/// The program must be loaded.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_PrintState(prog: *mut Program, stack_index: c_int) {
    // SAFETY: the caller guarantees this. The places were stored by this file.
    unsafe {
        let mut function = (*prog).function;
        let mut statement = (*prog).statement;
        if stack_index > 0 && stack_index <= (*prog).depth {
            let frame = &(*prog).stack[((*prog).depth - stack_index) as usize];
            function = frame.function;
            statement = frame.statement;
        }
        if !(*prog).state.is_null() {
            let format = c"Caller-provided information: %s\n";
            engine::Con_Printf(format.as_ptr(), (*prog).state);
        }
        if !function.is_null() {
            for place in statement - 7..=statement {
                // A function of the engine starts at a negative number.
                if place >= (*function).first_statement.max(0) {
                    print_statement(prog, (*prog).statements.offset(place as isize));
                }
            }
        }
        PRVM_StackTrace(prog);
    }
}

/// After an error, prints where the program was, if one was running, and unloads it.
///
/// # Safety
///
/// Only the main thread may call this.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Crash() {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut count = 0;
        let programs = Bridge_Programs(&mut count);
        let is_running = |&i: &usize| {
            let program = programs.add(i);
            (*program).loaded && (*program).depth > 0
        };
        let Some(index) = (0..count as usize).find(is_running) else {
            return;
        };
        let program = programs.add(index);
        let format = c"QuakeC crash report for %s:\n";
        engine::Con_Printf(format.as_ptr(), (*program).name);
        PRVM_PrintState(program, 0);

        // The program doesn't get the chance to end by itself.
        let last_function = match index {
            0 => Some(Call::ServerShutdown),
            1 => Some(Call::ClientShutdown),
            _ => None,
        };
        if let Some(function) = last_function {
            (*program).function_places[function as usize] = 0;
            if setting!(prvm_errordump) != 0 {
                let mut name = [0; 1024];
                let format = c"crash-%s.dmp".as_ptr();
                engine::dpsnprintf(name.as_mut_ptr(), name.len(), format, (*program).name);
                SV_Savegame_to(program, name.as_ptr());
            }
        }
        PRVM_Prog_Reset(program);
    }
}

/// The place of a function in [`Program::function_places`], in the order of `prvm_offsets.h`.
#[derive(Clone, Copy)]
enum Call {
    ClientShutdown = 12,
    ServerShutdown = 33,
}

/// Which operands of an instruction are global variables. The others are limits, distances of
/// jumps, or not used.
fn variables(op: u32) -> [bool; 3] {
    match op {
        // `GADDRESS` has a name, but does nothing.
        op::GOTO | op::GADDRESS => [false; 3],
        op::DONE | op::RETURN | op::IF | op::IFNOT | op::BOUNDCHECK | op::CALL0..=op::CALL8 => {
            [true, false, false]
        }
        op::STATE
        | op::STORE_F
        | op::STORE_V
        | op::STORE_S
        | op::STORE_ENT
        | op::STORE_FLD
        | op::STORE_FNC
        | op::STORE_I
        | op::STORE_P
        | op::STOREP_I
        | op::GSTOREP_I
        | op::GSTOREP_F
        | op::GSTOREP_ENT
        | op::GSTOREP_FLD
        | op::GSTOREP_S
        | op::GSTOREP_FNC
        | op::GSTOREP_V => [true, true, false],
        op::NOT_F
        | op::NOT_V
        | op::NOT_S
        | op::NOT_ENT
        | op::NOT_FNC
        | op::NOT_I
        | op::CONV_ITOF
        | op::CONV_FTOI
        | op::GLOAD_I
        | op::GLOAD_F
        | op::GLOAD_FLD
        | op::GLOAD_ENT
        | op::GLOAD_S
        | op::GLOAD_FNC
        | op::GLOAD_V => [true, false, true],
        // The first one is where an array starts, which is checked with the place in it.
        op::GLOBALADDRESS
        | op::LOADA_F
        | op::LOADA_V
        | op::LOADA_S
        | op::LOADA_ENT
        | op::LOADA_FLD
        | op::LOADA_FNC
        | op::LOADA_I => [false, true, true],
        _ => [true; 3],
    }
}

/// Prepares a program that was loaded: no functions wait for others. Stops with an error if a
/// statement uses variables that the program doesn't have.
///
/// # Safety
///
/// The program must have its statements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_Init_Exec(prog: *mut Program) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*prog).depth = 0;
        (*prog).locals_used = 0;
        for i in 0..(*prog).statement_count {
            let Statement { op, operands } = *(*prog).statements.offset(i as isize);
            let is_known = |place: c_int| (0..(*prog).global_count).contains(&place);
            let mut used = variables(op).into_iter().zip(operands);
            if op::name(op).is_some() && used.any(|(is_used, place)| is_used && !is_known(place)) {
                let format = c"PRVM_Init_Exec: out of bounds global index (statement %d) in %s";
                fail!(prog, format, i, (*prog).name);
            }
        }
    }
}

/// Writes where a statement is, for messages about the coverage.
///
/// # Safety
///
/// The program must have the statement, in this function.
unsafe fn describe_place(
    buffer: &mut [c_char; 128],
    program: *mut Program,
    function: *const Function,
    statement: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let size = buffer.len();
        let buffer = buffer.as_mut_ptr();
        let file = text(program, (*function).file);
        let name = text(program, (*function).name);
        let place = statement.wrapping_sub((*function).first_statement);
        if !has_line(program, statement) {
            engine::dpsnprintf(buffer, size, c"%s(%s, %i)".as_ptr(), file, name, place);
            return;
        }
        let line = *(*program).lines.offset(statement as isize);
        if (*program).columns.is_null() {
            let format = c"%s:%i(%s, %i)";
            engine::dpsnprintf(buffer, size, format.as_ptr(), file, line, name, place);
        } else {
            let column = *(*program).columns.offset(statement as isize);
            let format = c"%s:%i:%i(%s, %i)".as_ptr();
            engine::dpsnprintf(buffer, size, format, file, line, column, name, place);
        }
    }
}

/// A function was called for the first time.
///
/// # Safety
///
/// The program must have this function.
#[cold]
unsafe fn cover_function(program: *mut Program, function: *const Function) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*program).functions_covered += 1;
        let format = c"prvm_coverage: %s just called %s for the first time. Coverage: %.2f%%.\n";
        engine::Con_Printf(
            format.as_ptr(),
            (*program).name,
            text(program, (*function).name),
            f64::from((*program).functions_covered) * 100.0 / f64::from((*program).function_count),
        );
    }
}

/// The program called `coverage()` at this place for the first time.
///
/// # Safety
///
/// The program must have the statement, in this function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn PRVM_ExplicitCoverageEvent(
    prog: *mut Program,
    func: *mut Function,
    statement: c_int,
) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut place = [0; 128];
        (*prog).explicit_covered += 1;
        describe_place(&mut place, prog, func, statement);
        let format = c"prvm_coverage: %s just executed a coverage() statement at %s for the first time. Coverage: %.2f%%.\n";
        engine::Con_Printf(
            format.as_ptr(),
            (*prog).name,
            place.as_ptr(),
            f64::from((*prog).explicit_covered) * 100.0 / f64::from((*prog).explicit_count),
        );
    }
}

/// A statement was run for the first time.
///
/// # Safety
///
/// The program must have the statement, in this function.
unsafe fn cover_statement(program: *mut Program, function: *const Function, statement: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let mut place = [0; 128];
        (*program).statements_covered += 1;
        describe_place(&mut place, program, function, statement);
        let format = c"prvm_coverage: %s just executed a statement at %s for the first time. Coverage: %.2f%%.\n";
        engine::Con_Printf(
            format.as_ptr(),
            (*program).name,
            place.as_ptr(),
            f64::from((*program).statements_covered) * 100.0
                / f64::from((*program).statement_count),
        );
    }
}

/// Counts each statement after `start`, up to and including `end`.
///
/// # Safety
///
/// The program must have these statements, in its current function.
#[cold]
unsafe fn count_each(program: *mut Program, start: *const Statement, end: *const Statement) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let has_coverage = setting!(prvm_coverage) & STATEMENTS != 0;
        for i in place_of(program, start) + 1..=place_of(program, end) {
            let count = (*program).statement_counts.offset(i as isize);
            let before = *count;
            *count += 1.0;
            if before == 0.0 && has_coverage {
                cover_statement(program, (*program).function, i);
            }
        }
    }
}

/// Adds the statements after `start` to what the current function has cost.
///
/// # Safety
///
/// As for [`count_each`].
#[inline(always)]
unsafe fn count_statements(program: *mut Program, start: *const Statement, end: *const Statement) {
    // SAFETY: the caller guarantees this.
    unsafe {
        (*(*program).function).statements += end.offset_from(start) as f64;
        if setting!(prvm_statementprofiling) != 0 || setting!(prvm_coverage) & STATEMENTS != 0 {
            count_each(program, start, end);
        }
    }
}

/// The time since `before`, which becomes the time now. 0 if the clock was changed.
fn time_since(before: &mut f64) -> f64 {
    // SAFETY: it only reads the clock.
    let now = unsafe { Sys_DirtyTime() };
    let time = now - core::mem::replace(before, now);
    if (0.0..1800.0).contains(&time) {
        time
    } else {
        0.0
    }
}

/// Starts a function of the program: stores the global variables that it uses for itself, and
/// copies the arguments there. Returns the place before its first statement.
///
/// # Safety
///
/// The program must have this function.
unsafe fn enter(program: *mut Program, function: *mut Function) -> c_int {
    // SAFETY: the caller guarantees this. The variables and all numbers are checked.
    unsafe {
        let p = &mut *program;
        let f = &mut *function;
        let frame = &mut p.stack[p.depth as usize];
        frame.statement = p.statement;
        frame.function = p.function;
        frame.statements = -f.statements;
        frame.time = -f.time + -f.builtin_time;
        frame.builtins = -f.builtins;
        p.depth += 1;
        if p.depth >= DEEPEST {
            fail!(program, c"stack overflow");
        }

        let used = p.locals_used;
        // Its variables have to be some of the program.
        let last = i64::from(f.first_local) + i64::from(f.locals);
        if i64::from(used) + i64::from(f.locals) > i64::from(LOCALS) {
            let format = c"PRVM_ExecuteProgram: locals stack overflow in %s";
            fail_in!(program, format);
        }
        if f.first_local < 0 || f.locals < 0 || last > i64::from(p.global_count) {
            let format = c"PRVM_ExecuteProgram: invalid locals in %s";
            fail_in!(program, format);
        }
        let globals = p.globals.cast::<c_int>();
        let locals = globals.add(f.first_local as usize);
        let stored = (&raw mut p.locals).cast::<c_int>().add(used as usize);
        for i in 0..f.locals as usize {
            *stored.add(i) = *locals.add(i);
        }
        p.locals_used = used + f.locals;

        let mut to = f.first_local as usize;
        let sizes = f.parameter_sizes.iter().enumerate();
        for (i, &size) in sizes.take(f.parameter_count.clamp(0, 8) as usize) {
            for j in 0..usize::from(size) {
                let from = ARGUMENTS + i * 3 + j;
                if to.max(from) >= p.global_count as usize {
                    break;
                }
                *globals.add(to) = *globals.add(from);
                to += 1;
            }
        }

        f.recursion += 1;
        p.function = function;
        f.first_statement - 1
    }
}

/// Ends a function of the program. Returns the statement that called it.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn leave(program: *mut Program) -> c_int {
    // SAFETY: the caller guarantees this. `enter` has checked the variables.
    unsafe {
        let p = &mut *program;
        if p.depth <= 0 {
            fail_in!(program, c"prog stack underflow in %s");
        }
        if p.function.is_null() {
            fail_in!(program, c"PR_LeaveFunction: NULL function in %s");
        }
        let f = &mut *p.function;
        p.locals_used -= f.locals;
        if p.locals_used < 0 {
            let format = c"PRVM_ExecuteProgram: locals stack underflow in %s";
            fail_in!(program, format);
        }
        let locals = p.globals.cast::<c_int>().add(f.first_local as usize);
        let stored = (&raw const p.locals)
            .cast::<c_int>()
            .add(p.locals_used as usize);
        for i in 0..f.locals as usize {
            *locals.add(i) = *stored.add(i);
        }

        p.depth -= 1;
        f.recursion -= 1;
        let depth = p.depth as usize;
        let frame = &mut p.stack[depth];
        p.function = frame.function;
        frame.statements += f.statements;
        frame.time += f.time + f.builtin_time;
        frame.builtins += f.builtins;
        let (statement, statements) = (frame.statement, frame.statements);
        let (time, builtins) = (frame.time, frame.builtins);
        if depth > 0 {
            let caller = &mut p.stack[depth - 1];
            caller.statements += statements;
            caller.time += time;
            caller.builtins += builtins;
        }
        // If it also waits further down, it would be counted more than once.
        if f.recursion == 0 {
            f.total_statements += statements;
            f.total_time += time;
            f.total_builtins += builtins;
        }
        statement
    }
}

/// Where the program is.
struct Run {
    program: *mut Program,
    /// The statement before the next one.
    statement: *const Statement,
    /// The program is finished when so few functions wait.
    exit_depth: c_int,
    /// How often it has jumped. Counting each statement would be slower.
    jumps: c_int,
    /// Since when time counts for the current function.
    since: f64,
}

/// What the fields of the entities are and how many there are. Functions of the engine can
/// change this.
#[derive(Clone, Copy)]
struct Fields {
    all: *mut f32,
    /// How many numbers there are for all entities.
    count: u32,
    entities: *mut Entity,
    entity_count: u32,
}

impl Fields {
    /// # Safety
    ///
    /// The program must be loaded.
    #[inline(always)]
    unsafe fn of(program: *const Program) -> Self {
        // SAFETY: the caller guarantees this.
        unsafe {
            Self {
                all: (*program).entity_fields,
                count: (*program).entity_area as u32,
                entities: (*program).entities,
                entity_count: (*program).max_entities as u32,
            }
        }
    }
}

/// Whether what QuakeC takes for a number isn't 0, which can also be negative. Texts,
/// entities and so on are never 0x80000000.
fn is_true(x: c_int) -> bool {
    x & 0x7fff_ffff != 0
}

/// Runs a program until it is finished, and returns true, or until `prog->trace` changes.
/// `DEBUG` is for breakpoints and such things, and `TIMED` measures the time.
///
/// # Safety
///
/// The program must be loaded, and be at this statement.
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
unsafe fn interpret<const DEBUG: bool, const TIMED: bool>(run: &mut Run) -> bool {
    // SAFETY: `PRVM_Init_Exec` checks that the global variables of all statements are in the
    // program, which has space for a vector at the last one. The loader checks that the targets
    // of jumps are in the program, and that it ends with a statement that doesn't go on. The
    // rest is checked here.
    unsafe {
        let program = run.program;
        let trace = (*program).trace;
        let statements = (*program).statements;
        let globals = (*program).globals;
        let global_count = (*program).global_count as u32;
        let entity_size = (*program).entity_size as u32;
        // The first entity is the world, which programs shouldn't change.
        let world = BASE.wrapping_add(global_count);
        let others = world.wrapping_add(entity_size);
        let mut fields = Fields::of(program);
        let mut s = run.statement;
        let mut start = s;
        let mut operands;

        // An operand of the statement, in the way of `prvm_eval_t`.
        macro_rules! float {
            ($n:literal) => {
                *globals.offset(operands[$n] as isize)
            };
        }
        macro_rules! int {
            ($n:literal) => {
                *globals.offset(operands[$n] as isize).cast::<c_int>()
            };
        }
        macro_rules! uint {
            ($n:literal) => {
                *globals.offset(operands[$n] as isize).cast::<u32>()
            };
        }
        macro_rules! vector {
            ($n:literal) => {
                *globals.offset(operands[$n] as isize).cast::<[f32; 3]>()
            };
        }
        // Calculates a vector. Each number is stored before the next one is read, because
        // vectors can overlap.
        macro_rules! each {
            ($x:expr) => {
                for i in 0..3 {
                    let result: f32 = $x(i);
                    *(&raw mut float!(2)).add(i) = result;
                }
            };
        }
        // Stores everything for messages. If the program goes on, `start` has to become `s`.
        macro_rules! stop {
            () => {
                count_statements(program, start, s);
                (*program).statement = s.offset_from(statements) as c_int;
                if TIMED {
                    (*(*program).function).time += time_since(&mut run.since);
                }
            };
        }
        macro_rules! error {
            ($format:expr $(, $argument:expr)*) => {{
                stop!();
                fail_in!(program, $format $(, $argument)*)
            }};
        }
        macro_rules! warn {
            ($format:expr $(, $argument:expr)*) => {
                stop!();
                start = s;
                VM_Warning(program, $format.as_ptr() $(, $argument)*);
            };
        }
        macro_rules! refresh {
            ($text:expr) => {
                if setting!(prvm_garbagecollection_enable) != 0 {
                    PRVM_GetString(program, $text);
                }
            };
        }
        // Goes on somewhere else. What is after this adds one.
        macro_rules! jump {
            ($n:literal, $least:expr) => {
                count_statements(program, start, s);
                s = s.offset(operands[$n] as isize - 1);
                start = s;
                run.jumps = run.jumps.wrapping_add(1);
                if run.jumps == LONGEST && prvm_runawaycheck {
                    (*program).statement = s.offset_from(statements) as c_int;
                    never_ends(program, $least);
                }
            };
        }
        // A field of an entity, for reading so many numbers.
        macro_rules! field {
            ($size:literal) => {{
                let (entity, field) = (uint!(0), uint!(1));
                if entity >= fields.entity_count {
                    error!(c"%s attempted to read an out of bounds edict number");
                }
                if field >= entity_size.saturating_sub($size - 1) {
                    let format = c"%s attempted to read an invalid field in an edict (%u)";
                    error!(format, field);
                }
                (*fields.entities.add(entity as usize))
                    .fields
                    .add(field as usize)
            }};
        }
        // A global variable or a field that the statement writes, from its address.
        macro_rules! target {
            ($size:literal) => {{
                let address = uint!(1).wrapping_add(uint!(2));
                let after = $size - 1;
                let field = address.wrapping_sub(others);
                let global = address.wrapping_sub(BASE + 1);
                let own = address.wrapping_sub(world);
                if field
                    < fields
                        .count
                        .saturating_sub(entity_size)
                        .saturating_sub(after)
                {
                    fields.all.add(entity_size as usize + field as usize)
                } else if global < global_count.saturating_sub(1 + after) {
                    globals.add(1 + global as usize)
                } else if own < entity_size.min(fields.count).saturating_sub(after) {
                    if !(*program).allows_world_writes {
                        stop!();
                        start = s;
                        warn_of_world(program, own, int!(1), int!(2));
                    }
                    fields.all.add(own as usize)
                } else {
                    let format = c"%s attempted to write to an out of bounds address %u+%i";
                    error!(format, uint!(1), int!(2));
                }
            }};
        }
        // The same for reading.
        macro_rules! source {
            ($size:literal) => {{
                let address = uint!(0).wrapping_add(uint!(1));
                let after = $size - 1;
                let field = address.wrapping_sub(world);
                let global = address.wrapping_sub(BASE);
                if field < fields.count.saturating_sub(after) {
                    fields.all.add(field as usize)
                } else if global < global_count.saturating_sub(after) {
                    globals.add(global as usize)
                } else {
                    let format = c"%s attempted to read from an out of bounds address %u+%i";
                    error!(format, uint!(0), int!(1));
                }
            }};
        }
        // A place in an array of global variables, for reading.
        macro_rules! element {
            ($size:literal) => {{
                let first = operands[0] as u32;
                let place = first.wrapping_add(uint!(1));
                if place >= global_count.saturating_sub($size - 1) {
                    let format = c"%s attempted to read from an out of bounds address %u+%i";
                    error!(format, first, int!(1));
                }
                globals.add(place as usize)
            }};
        }
        // A global variable with this number.
        macro_rules! indexed {
            ($n:literal, $least:literal, $size:literal, $what:expr) => {{
                let place = int!($n);
                let end = i64::from(place) + $size;
                if place < $least || end > i64::from((*program).global_count) {
                    error!($what);
                }
                globals.add(place as usize)
            }};
        }

        if DEBUG {
            let next = s.offset_from(statements) as c_int + 1;
            let texts = [
                c"Global watchpoint hit by engine",
                c"Entityfield watchpoint hit by engine",
            ];
            check_watched(program, next, 1, texts);
        }

        loop {
            s = s.add(1);
            if DEBUG {
                if (*program).trace != 0 {
                    print_statement(program, s);
                }
                let place = s.offset_from(statements) as c_int;
                if (*program).break_statement >= 0 && place == (*program).break_statement {
                    (*program).statement = place;
                    let level = (*program).break_level;
                    PRVM_Breakpoint(program, level, c"Breakpoint hit".as_ptr());
                }
            }

            let op;
            Statement { op, operands } = *s;
            match op {
                op::ADD_F => float!(2) = float!(0) + float!(1),
                op::ADD_V => {
                    each!(|i: usize| vector!(0)[i] + vector!(1)[i]);
                }
                op::SUB_F => float!(2) = float!(0) - float!(1),
                op::SUB_V => {
                    each!(|i: usize| vector!(0)[i] - vector!(1)[i]);
                }
                op::MUL_F => float!(2) = float!(0) * float!(1),
                op::MUL_V => {
                    let (a, b) = (vector!(0), vector!(1));
                    float!(2) = a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
                }
                op::MUL_FV => {
                    let factor = float!(0);
                    each!(|i: usize| factor * vector!(1)[i]);
                }
                op::MUL_VF => {
                    let factor = float!(1);
                    each!(|i: usize| factor * vector!(0)[i]);
                }
                op::DIV_F => {
                    let (a, b) = (float!(0), float!(1));
                    if b == 0.0 && {
                        warn!(c"Attempted division of %f by zero\n", f64::from(a));
                        setting!(prvm_gameplayfix_div0is0) != 0
                    } {
                        float!(2) = 0.0;
                    } else {
                        float!(2) = a / b;
                    }
                }
                op::BITAND_F => float!(2) = (whole(float!(0)) & whole(float!(1))) as f32,
                op::BITOR_F => float!(2) = (whole(float!(0)) | whole(float!(1))) as f32,
                op::GE_F => float!(2) = number(float!(0) >= float!(1)),
                op::LE_F => float!(2) = number(float!(0) <= float!(1)),
                op::GT_F => float!(2) = number(float!(0) > float!(1)),
                op::LT_F => float!(2) = number(float!(0) < float!(1)),
                op::AND_F => float!(2) = number(is_true(int!(0)) && is_true(int!(1))),
                op::OR_F => float!(2) = number(is_true(int!(0)) || is_true(int!(1))),
                op::NOT_F => float!(2) = number(!is_true(int!(0))),
                op::NOT_V => float!(2) = number(vector!(0) == [0.0; 3]),
                op::NOT_S => {
                    let text = int!(0);
                    float!(2) = number(text == 0 || *PRVM_GetString(program, text) == 0);
                }
                op::NOT_FNC | op::NOT_ENT => float!(2) = number(int!(0) == 0),
                op::EQ_F => float!(2) = number(float!(0) == float!(1)),
                op::EQ_V => float!(2) = number(vector!(0) == vector!(1)),
                op::EQ_S => float!(2) = number(compare(program, int!(0), int!(1)) == 0),
                op::EQ_E | op::EQ_FNC => float!(2) = number(int!(0) == int!(1)),
                op::NE_F => float!(2) = number(float!(0) != float!(1)),
                op::NE_V => float!(2) = number(vector!(0) != vector!(1)),
                // Any number that isn't 0.
                op::NE_S => float!(2) = compare(program, int!(0), int!(1)) as f32,
                op::NE_E | op::NE_FNC => float!(2) = number(int!(0) != int!(1)),

                op::STORE_F
                | op::STORE_ENT
                | op::STORE_FLD
                | op::STORE_FNC
                | op::STORE_I
                | op::STORE_P => int!(1) = int!(0),
                op::STORE_S => {
                    refresh!(int!(0));
                    int!(1) = int!(0);
                }
                op::STORE_V => copy_vector(&raw const int!(0), &raw mut int!(1)),
                op::STOREP_F | op::STOREP_ENT | op::STOREP_FLD | op::STOREP_FNC => {
                    let target = target!(1);
                    *target.cast::<c_int>() = int!(0);
                }
                op::STOREP_S => {
                    let target = target!(1);
                    refresh!(int!(0));
                    *target.cast::<c_int>() = int!(0);
                }
                op::STOREP_V => {
                    let target = target!(3);
                    copy_vector(&raw const int!(0), target.cast());
                }
                op::ADDRESS => {
                    let (entity, field) = (uint!(0), uint!(1));
                    if entity >= fields.entity_count {
                        error!(c"%s attempted to address an out of bounds edict number");
                    }
                    if field >= entity_size {
                        let format = c"%s attempted to address an invalid field (%u) in an edict";
                        error!(format, field);
                    }
                    let place = entity.wrapping_mul(entity_size).wrapping_add(field);
                    uint!(2) = world.wrapping_add(place);
                }
                op::LOAD_F
                | op::LOAD_FLD
                | op::LOAD_ENT
                | op::LOAD_FNC
                | op::LOAD_I
                | op::LOAD_P => int!(2) = *field!(1).cast::<c_int>(),
                op::LOAD_S => {
                    int!(2) = *field!(1).cast::<c_int>();
                    refresh!(int!(2));
                }
                op::LOAD_V => {
                    let source = field!(3);
                    copy_vector(source.cast(), &raw mut int!(2));
                }

                op::IFNOT => {
                    if !is_true(int!(0)) {
                        jump!(1, 1_000_000.0);
                    }
                }
                op::IF => {
                    if is_true(int!(0)) {
                        jump!(1, 0.01);
                    }
                }
                op::GOTO => {
                    jump!(0, 0.01);
                }
                call @ op::CALL0..=op::CALL8 => {
                    if TIMED {
                        (*(*program).function).time += time_since(&mut run.since);
                    }
                    count_statements(program, start, s);
                    start = s;
                    (*program).statement = s.offset_from(statements) as c_int;
                    (*program).argument_count = (call - op::CALL0) as c_int;
                    let number = int!(0);
                    if number == 0 {
                        fail_in!(program, c"NULL function in %s");
                    }
                    if number < 0 || number >= (*program).function_count {
                        error!(c"%s attempted CALL outside the program");
                    }
                    let function = (*program).functions.add(number as usize);
                    (*function).calls += 1.0;
                    if (*function).calls == 1.0 && setting!(prvm_coverage) & FUNCTIONS != 0 {
                        cover_function(program, function);
                    }

                    if (*function).first_statement < 0 {
                        // It belongs to the engine.
                        let caller = (*program).function;
                        (*caller).builtins += 1.0;
                        call_engine(program, (*function).first_statement.wrapping_neg());
                        if TIMED {
                            let time = time_since(&mut run.since);
                            (*function).time += time;
                            (*(*program).function).builtin_time += time;
                        }
                        fields = Fields::of(program);
                        if (*program).trace != trace {
                            run.statement = s;
                            return false;
                        }
                    } else {
                        s = statements.offset(enter(program, function) as isize);
                    }
                    start = s;
                }
                op::DONE | op::RETURN => {
                    if TIMED {
                        (*(*program).function).time += time_since(&mut run.since);
                    }
                    count_statements(program, start, s);
                    (*program).statement = s.offset_from(statements) as c_int;
                    copy_vector(&raw const int!(0), globals.add(RESULT).cast());
                    s = statements.offset(leave(program) as isize);
                    start = s;
                    if (*program).depth <= run.exit_depth {
                        return true;
                    }
                }
                op::STATE => {
                    if (*program).flag & HAS_STATES == 0 {
                        error!(c"OP_STATE not supported by %s");
                    }
                    set_state(program, float!(0), int!(1));
                }

                op::ADD_I | op::ADD_PIW => int!(2) = int!(0).wrapping_add(int!(1)),
                op::ADD_IF => float!(2) = int!(0) as f32 + float!(1),
                op::ADD_FI => float!(2) = float!(0) + int!(1) as f32,
                op::SUB_I => int!(2) = int!(0).wrapping_sub(int!(1)),
                op::SUB_IF => float!(2) = int!(0) as f32 - float!(1),
                op::SUB_FI => float!(2) = float!(0) - int!(1) as f32,
                op::MUL_I => int!(2) = int!(0).wrapping_mul(int!(1)),
                op::MUL_IF => float!(2) = int!(0) as f32 * float!(1),
                op::MUL_FI => float!(2) = float!(0) * int!(1) as f32,
                op::MUL_VI => {
                    each!(|i: usize| int!(1) as f32 * vector!(0)[i]);
                }
                op::DIV_VF => {
                    let b = float!(1);
                    if b == 0.0 && {
                        let format = c"Attempted division of '%f %f %f' by zero\n";
                        let [x, y, z] = vector!(0).map(f64::from);
                        warn!(format, x, y, z);
                        setting!(prvm_gameplayfix_div0is0) != 0
                    } {
                        each!(|_| 0.0);
                    } else {
                        each!(|i: usize| vector!(0)[i] / b);
                    }
                }
                op::DIV_I => {
                    let (a, b) = (int!(0), int!(1));
                    int!(2) = if let Some(result) = a.checked_div(b) {
                        result
                    } else {
                        warn!(c"Attempted division of %i by %i\n", a, b);
                        0
                    };
                }
                op::DIV_IF => {
                    let (a, b) = (int!(0), float!(1));
                    if b == 0.0 && {
                        warn!(c"Attempted division of %i by zero\n", a);
                        setting!(prvm_gameplayfix_div0is0) != 0
                    } {
                        float!(2) = 0.0;
                    } else {
                        float!(2) = a as f32 / b;
                    }
                }
                op::DIV_FI => {
                    let (a, b) = (float!(0), int!(1));
                    if b == 0 && {
                        warn!(c"Attempted division of %f by zero\n", f64::from(a));
                        setting!(prvm_gameplayfix_div0is0) != 0
                    } {
                        float!(2) = 0.0;
                    } else {
                        float!(2) = a / b as f32;
                    }
                }
                op::CONV_ITOF => float!(2) = int!(0) as f32,
                op::CONV_FTOI => int!(2) = whole(float!(0)),
                op::BITAND_I => int!(2) = int!(0) & int!(1),
                op::BITOR_I => int!(2) = int!(0) | int!(1),
                op::BITAND_IF => int!(2) = int!(0) & whole(float!(1)),
                op::BITOR_IF => int!(2) = int!(0) | whole(float!(1)),
                op::BITAND_FI => int!(2) = whole(float!(0)) & int!(1),
                op::BITOR_FI => int!(2) = whole(float!(0)) | int!(1),
                op::GE_I => int!(2) = c_int::from(int!(0) >= int!(1)),
                op::LE_I => int!(2) = c_int::from(int!(0) <= int!(1)),
                op::GT_I => int!(2) = c_int::from(int!(0) > int!(1)),
                op::LT_I => int!(2) = c_int::from(int!(0) < int!(1)),
                op::AND_I => int!(2) = c_int::from(int!(0) != 0 && int!(1) != 0),
                op::OR_I => int!(2) = c_int::from(int!(0) != 0 || int!(1) != 0),
                op::GE_IF => int!(2) = c_int::from(int!(0) as f32 >= float!(1)),
                op::LE_IF => int!(2) = c_int::from(int!(0) as f32 <= float!(1)),
                op::GT_IF => int!(2) = c_int::from(int!(0) as f32 > float!(1)),
                op::LT_IF => int!(2) = c_int::from((int!(0) as f32) < float!(1)),
                op::AND_IF => int!(2) = c_int::from(int!(0) != 0 && float!(1) != 0.0),
                op::OR_IF => int!(2) = c_int::from(int!(0) != 0 || float!(1) != 0.0),
                op::GE_FI => int!(2) = c_int::from(float!(0) >= int!(1) as f32),
                op::LE_FI => int!(2) = c_int::from(float!(0) <= int!(1) as f32),
                op::GT_FI => int!(2) = c_int::from(float!(0) > int!(1) as f32),
                op::LT_FI => int!(2) = c_int::from(float!(0) < int!(1) as f32),
                op::AND_FI => int!(2) = c_int::from(float!(0) != 0.0 && int!(1) != 0),
                op::OR_FI => int!(2) = c_int::from(float!(0) != 0.0 || int!(1) != 0),
                op::NOT_I => int!(2) = c_int::from(int!(0) == 0),
                op::EQ_I => int!(2) = c_int::from(int!(0) == int!(1)),
                op::EQ_IF => int!(2) = c_int::from(int!(0) as f32 == float!(1)),
                op::EQ_FI => int!(2) = c_int::from(float!(0) == int!(1) as f32),
                op::NE_I => int!(2) = c_int::from(int!(0) != int!(1)),
                op::NE_IF => int!(2) = c_int::from(int!(0) as f32 != float!(1)),
                op::NE_FI => int!(2) = c_int::from(float!(0) != int!(1) as f32),
                // As on x86, only the lowest five bits count.
                op::RSHIFT_I => int!(2) = int!(0).wrapping_shr(uint!(1)),
                op::LSHIFT_I => int!(2) = int!(0).wrapping_shl(uint!(1)),
                op::RSHIFT_U => uint!(2) = uint!(0).wrapping_shr(uint!(1)),
                op::LE_U => int!(2) = c_int::from(uint!(0) <= uint!(1)),
                op::LT_U => int!(2) = c_int::from(uint!(0) < uint!(1)),
                op::DIV_U => {
                    let (a, b) = (uint!(0), uint!(1));
                    uint!(2) = if let Some(result) = a.checked_div(b) {
                        result
                    } else {
                        warn!(c"Attempted division of %u by zero\n", a);
                        0
                    };
                }

                op::STOREP_I => {
                    // Not an address, but the place of a field among those of all entities.
                    let place = uint!(1);
                    if place >= fields.count {
                        error!(c"%s attempted to write to an out of bounds edict");
                    }
                    *fields.all.add(place as usize).cast::<c_int>() = int!(0);
                }
                op::GSTOREP_I
                | op::GSTOREP_F
                | op::GSTOREP_ENT
                | op::GSTOREP_FLD
                | op::GSTOREP_S
                | op::GSTOREP_FNC => {
                    let what = c"%s attempted to write to an invalid indexed global";
                    let target = indexed!(1, 1, 1, what);
                    *target.cast::<c_int>() = int!(0);
                }
                op::GSTOREP_V => {
                    let what = c"%s attempted to write to an invalid indexed global";
                    let target = indexed!(1, 1, 3, what);
                    copy_vector(&raw const int!(0), target.cast());
                }
                op::GLOAD_I
                | op::GLOAD_F
                | op::GLOAD_FLD
                | op::GLOAD_ENT
                | op::GLOAD_S
                | op::GLOAD_FNC => {
                    let what = c"%s attempted to read an invalid indexed global";
                    int!(2) = *indexed!(0, 0, 1, what).cast::<c_int>();
                }
                op::GLOAD_V => {
                    let what = c"%s attempted to read an invalid indexed global";
                    let source = indexed!(0, 0, 3, what);
                    copy_vector(source.cast(), &raw mut int!(2));
                }
                op::BOUNDCHECK => {
                    // The limits are in the statement, not in global variables.
                    let [_, end, first] = operands;
                    if !(first as u32..end as u32).contains(&uint!(0)) {
                        stop!();
                        out_of_bounds(program, first, end);
                    }
                }
                op::GLOBALADDRESS => {
                    let first = BASE.wrapping_add(operands[0] as u32);
                    uint!(2) = first.wrapping_add(uint!(1));
                }
                op::LOADA_F | op::LOADA_ENT | op::LOADA_FLD | op::LOADA_FNC | op::LOADA_I => {
                    int!(2) = *element!(1).cast::<c_int>();
                }
                op::LOADA_S => {
                    let source = element!(1).cast::<c_int>();
                    refresh!(*source);
                    int!(2) = *source;
                }
                op::LOADA_V => {
                    let source = element!(3);
                    copy_vector(source.cast(), &raw mut int!(2));
                }
                op::LOADP_F | op::LOADP_ENT | op::LOADP_FLD | op::LOADP_FNC | op::LOADP_I => {
                    int!(2) = *source!(1).cast::<c_int>();
                }
                op::LOADP_S => {
                    let source = source!(1).cast::<c_int>();
                    refresh!(*source);
                    int!(2) = *source;
                }
                op::LOADP_V => {
                    let source = source!(3);
                    copy_vector(source.cast(), &raw mut int!(2));
                }

                other => {
                    stop!();
                    let format = c"Bad opcode %i in %s. This program is corrupt or incompatible with DarkPlaces (or this version of it)";
                    fail!(program, format, other, (*program).name);
                }
            }

            if DEBUG {
                let texts = [c"Global watchpoint hit", c"Entityfield watchpoint hit"];
                let is_watching = (*program).watched_global_kind != NOTHING
                    || (*program).watched_field_kind != NOTHING;
                if is_watching {
                    check_watched(program, s.offset_from(statements) as c_int, 0, texts);
                }
            }
        }
    }
}

/// Copies three numbers, one after the other, because the places can overlap.
///
/// # Safety
///
/// The places must have three numbers.
#[inline(always)]
unsafe fn copy_vector(from: *const c_int, to: *mut c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        for i in 0..3 {
            *to.add(i) = *from.add(i);
        }
    }
}

/// 1 for true, as QuakeC wants it.
fn number(x: bool) -> f32 {
    f32::from(u8::from(x))
}

/// Compares two texts, in the way of `strcmp`.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn compare(program: *mut Program, a: c_int, b: c_int) -> c_int {
    // SAFETY: the caller guarantees this.
    unsafe { strcmp(PRVM_GetString(program, a), PRVM_GetString(program, b)) }
}

/// Calls a function of the engine.
///
/// # Safety
///
/// The program must be loaded.
#[inline(always)]
unsafe fn call_engine(program: *mut Program, number: c_int) {
    // SAFETY: the caller guarantees this. The number is checked.
    unsafe {
        if number > 0 && number < (*program).builtin_count {
            if let Some(function) = *(*program).builtins.add(number as usize) {
                function(program);
                return;
            }
        }
        let format = c"No such builtin #%i in %s. This program is corrupt or incompatible with DarkPlaces (or this version of it)";
        fail!(program, format, number, (*program).name);
    }
}

/// Stops a program that runs for too long, and prints its functions that cost at least so
/// much time.
///
/// # Safety
///
/// The program must be loaded.
#[cold]
unsafe fn never_ends(program: *mut Program, least: f64) -> ! {
    // SAFETY: the caller guarantees this.
    unsafe {
        PRVM_Profile(program, 1 << 30, least, 0);
        let format = c"%s runaway loop counter hit limit of %d jumps\ntip: read above for list of most-executed functions";
        fail_in!(program, format, LONGEST);
    }
}

/// Warns that the program changes the first entity. It happens anyway.
///
/// # Safety
///
/// The program must be loaded.
#[cold]
unsafe fn warn_of_world(program: *mut Program, field: u32, address: c_int, offset: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let definition = PRVM_ED_FieldAtOfs(program, field);
        // The second and third number of a vector have no names.
        let name = if definition.is_null() {
            c"".as_ptr()
        } else {
            PRVM_GetString(program, (*definition).name)
        };
        let format = c"Attempted assignment to world.%s (edictnum 0 field %i+%i)\n";
        VM_Warning(program, format.as_ptr(), name, address, offset);
    }
}

/// Stops a program that uses an array wrongly. The message has the values of global variables
/// instead of the limits.
///
/// # Safety
///
/// The program must be loaded.
#[cold]
unsafe fn out_of_bounds(program: *mut Program, first: c_int, end: c_int) -> ! {
    // SAFETY: the caller guarantees this. The variables are checked.
    unsafe {
        let value = |place: c_int| {
            if place >= 0 && place < (*program).global_count {
                *(*program).globals.add(place as usize).cast::<c_int>()
            } else {
                0
            }
        };
        let format = c"Progs boundcheck failed in %s, value is < %i or >= %i";
        fail_in!(program, format, value(first), value(end));
    }
}

/// What QuakeC's `[frame, function]` does: the current entity shows a frame, and does
/// something 0.1 seconds later.
///
/// # Safety
///
/// The program must be loaded.
unsafe fn set_state(program: *mut Program, frame: f32, think: c_int) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let globals = [Global::Current, Global::Time];
        let fields = [Field::NextThink, Field::Frame, Field::Think];
        let has_globals = globals.iter().all(|&global| {
            let place = (*program).global_places[global as usize];
            (0..(*program).global_count).contains(&place)
        });
        let has_fields = fields.iter().all(|&field| {
            let place = (*program).fields[field as usize];
            (0..(*program).entity_size).contains(&place)
        });
        if !has_globals || !has_fields {
            let format = c"%s has no variables and fields for OP_STATE";
            fail_in!(program, format);
        }
        let global = |global: Global| {
            let place = (*program).global_places[global as usize];
            (*program).globals.offset(place as isize)
        };
        let entity = *global(Global::Current).cast::<c_int>();
        if entity as u32 >= (*program).max_entities as u32 {
            let file = FILE.as_ptr();
            engine::PRVM_EDICT_NUM_ERROR(program.cast(), entity as u32, file, line!() as c_int);
            return;
        }
        let fields = (*(*program).entities.add(entity as usize)).fields;
        let field = |field: Field| fields.offset((*program).fields[field as usize] as isize);
        *field(Field::NextThink) = (f64::from(*global(Global::Time)) + 0.1) as f32;
        *field(Field::Frame) = frame;
        *field(Field::Think).cast::<c_int>() = think;
    }
}

/// Prints a message if a value has changed that the user wants to watch.
///
/// # Safety
///
/// The program must be loaded.
#[cold]
unsafe fn check_watched(
    program: *mut Program,
    statement: c_int,
    level: c_int,
    [global, field]: [&CStr; 2],
) {
    // SAFETY: the caller guarantees this. The commands for this check the places.
    unsafe {
        let kind = (*program).watched_global_kind;
        if kind != NOTHING {
            (*program).statement = statement;
            let now = (*program)
                .globals
                .offset((*program).watched_global as isize);
            let before = &raw mut (*program).watched_global_value;
            PRVM_Watchpoint(program, level, global.as_ptr(), kind, before, now.cast());
        }
        let kind = (*program).watched_field_kind;
        let entity = (*program).watched_entity;
        if kind != NOTHING && entity >= 0 && entity < (*program).max_entities {
            (*program).statement = statement;
            let fields = (*(*program).entities.add(entity as usize)).fields;
            let now = fields.offset((*program).watched_field as isize);
            let before = &raw mut (*program).watched_field_value;
            PRVM_Watchpoint(program, level, field.as_ptr(), kind, before, now.cast());
        }
    }
}

/// Runs a function of a program, for the engine. `title` is the name of this function for
/// messages, and `message` is for the error if there is no such function.
///
/// # Safety
///
/// The program must be loaded, and the message a string.
unsafe fn execute(program: *mut Program, number: c_uint, message: *const c_char, title: &CStr) {
    // SAFETY: the caller guarantees this.
    unsafe {
        let called = Sys_DirtyTime();
        if number == 0 || number >= (*program).function_count as c_uint {
            let place = (*program).global_places[Global::Current as usize];
            if (0..(*program).global_count).contains(&place) {
                let entity = *(*program).globals.add(place as usize).cast::<c_uint>();
                if entity != 0 {
                    if entity >= (*program).max_entities as c_uint {
                        let file = FILE.as_ptr();
                        let line = line!() as c_int;
                        engine::PRVM_EDICT_NUM_ERROR(program.cast(), entity, file, line);
                    }
                    let entity = (*program).entities.add(entity as usize);
                    PRVM_ED_Print(program, entity, ptr::null());
                }
            }
            fail!(program, c"%s: %s", title.as_ptr(), message);
        }
        let function = (*program).functions.add(number as usize);
        if (*function).first_statement < 0 {
            let name = text(program, (*function).name);
            fail!(program, c"%s: %s has no statements", title.as_ptr(), name);
        }

        // The texts that it makes are gone afterwards.
        let texts = (*program).temporary_strings.size;
        (*program).trace = setting!(prvm_traceqc);

        let exit_depth = (*program).depth;
        let first = enter(program, function);
        let mut run = Run {
            program,
            statement: (*program).statements.offset(first as isize),
            exit_depth,
            jumps: 0,
            since: called,
        };
        (*function).calls += 1.0;
        if (*function).calls == 1.0 && setting!(prvm_coverage) & FUNCTIONS != 0 {
            cover_function(program, function);
        }

        loop {
            let is_debugged = (*program).trace != 0
                || (*program).watched_global_kind != NOTHING
                || (*program).watched_field_kind != NOTHING
                || (*program).break_statement >= 0;
            let is_finished = match (is_debugged, setting!(prvm_timeprofiling) != 0) {
                (false, false) => interpret::<false, false>(&mut run),
                (false, true) => interpret::<false, true>(&mut run),
                (true, false) => interpret::<true, false>(&mut run),
                (true, true) => interpret::<true, true>(&mut run),
            };
            if is_finished {
                break;
            }
        }

        let strings = &mut (*program).temporary_strings;
        if setting!(developer_insane) != 0 && strings.size > texts {
            let used = strings.size - texts;
            let format = c"%s: %s used %i bytes of tempstrings\n".as_ptr();
            let name = text(program, (*function).name);
            engine::Con_DPrintf(format, title.as_ptr(), name, used);
        }
        (*program).temporary_strings.size = texts;

        let mut since = called;
        (*function).engine_time += time_since(&mut since);

        if program == Bridge_Programs(ptr::null_mut()) {
            SV_FlushBroadcastMessages();
        }
    }
}

/// Runs a function of the menu's program.
///
/// # Safety
///
/// The program must be loaded, and `errormessage` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn MVM_ExecuteProgram(
    prog: *mut Program,
    fnum: c_uint,
    errormessage: *const c_char,
) {
    // SAFETY: the caller guarantees this.
    unsafe { execute(prog, fnum, errormessage, c"MVM_ExecuteProgram") }
}

/// Runs a function of the client's program.
///
/// # Safety
///
/// The program must be loaded, and `errormessage` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn CLVM_ExecuteProgram(
    prog: *mut Program,
    fnum: c_uint,
    errormessage: *const c_char,
) {
    // SAFETY: the caller guarantees this.
    unsafe { execute(prog, fnum, errormessage, c"CLVM_ExecuteProgram") }
}

/// Runs a function of the server's program.
///
/// # Safety
///
/// The program must be loaded, and `errormessage` a string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn SVVM_ExecuteProgram(
    prog: *mut Program,
    fnum: c_uint,
    errormessage: *const c_char,
) {
    // SAFETY: the caller guarantees this.
    unsafe { execute(prog, fnum, errormessage, c"SVVM_ExecuteProgram") }
}
