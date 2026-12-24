//! `prvm_exec.c` against its Rust replacement: both run the same random programs, and
//! everything that they print and change is compared.

use dp_oracle::prvm_edict_strings::oracle_text_settings;
use std::ffi::{CStr, CString, c_char, c_int, c_uint};
use std::mem::offset_of;
use std::ptr;
use std::sync::Mutex;

use dp_ffi::program::{
    Buffer, Builtin, Entity, Field, Function, Global, Program, StackFrame, Statement,
};
use dp_oracle::cvar::oracle_setting_command;
use dp_oracle::{Rng, console, prvm_exec::*};

/// There is one list of programs, so the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

const BASE: u32 = 0x8000_0000;
const GLOBALS: usize = 160;
const ENTITIES: usize = 8;
const FIELDS: usize = 24;
const AREA: usize = ENTITIES * FIELDS;

// Which global variables have what, after those for arguments and results.
const NUMBERS: usize = 28;
const INTEGERS: usize = 60;
const TEXTS: usize = 80;
const PLACES: usize = 90;
const ADDRESSES: usize = 100;
const OFFSETS: usize = 108;
const CALLS: usize = 116;
const LOCALS: usize = 130;
/// How often a program jumps back, one, when it does it, and whether it does it now.
const COUNTER: [c_int; 4] = [24, 25, 26, 27];
/// The current entity and the time.
const CURRENT: usize = 158;
const TIME: usize = 159;

const STRINGS: &[u8] = b"\0start\0next\0loop\0last\0text\0Text\0\xff\0file.qc\0";

#[test]
fn layout_matches() {
    let mut c = [0; 128];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_program_layout(c.as_mut_ptr()) };
    macro_rules! offsets {
        ($type:ty: $($field:ident)*) => {
            [$(offset_of!($type, $field)),*]
        };
    }
    let mut rust = vec![size_of::<Program>()];
    rust.extend(
        offsets!(Program: profile_time functions functions_covered strings strings_size
        statements entity_size entity_area statement_count function_count global_count lines
        columns statement_counts statements_covered explicit_covered explicit_count globals
        builtins builtin_count argument_count trace break_statement break_level watched_global
        watched_global_kind watched_global_value watched_entity watched_field watched_field_kind
        watched_field_value function statement stack depth locals locals_used temporary_strings
        max_entities entities entity_fields fields global_places function_places
        allows_world_writes name flag loaded state error execute),
    );
    rust.push(size_of::<Statement>());
    rust.push(offset_of!(Statement, operands));
    rust.push(size_of::<Function>());
    rust.extend(
        offsets!(Function: first_local locals time builtin_time statements builtins calls
        engine_time total_time total_statements total_builtins recursion name file
        parameter_count parameter_sizes),
    );
    rust.push(size_of::<StackFrame>());
    rust.extend(offsets!(StackFrame: function time statements builtins));
    rust.extend(offsets!(Buffer: capacity size));
    let places = [
        Field::NextThink as usize,
        Field::Frame as usize,
        Field::Think as usize,
        Global::Current as usize,
        Global::Time as usize,
        33,
        12,
    ];
    rust.extend(places.map(|place| place * size_of::<c_int>()));
    assert_eq!(rust, c[..count]);
}

/// A program and what it works on.
#[derive(Clone)]
struct Setup {
    /// Whether it is the program of the server, the client or the menu.
    index: usize,
    statements: Vec<Statement>,
    functions: Vec<Function>,
    globals: Vec<u32>,
    fields: Vec<u32>,
    settings: [c_int; 8],
    has_lines: bool,
    has_columns: bool,
    /// Where to stop for a message, and what to watch.
    break_statement: c_int,
    watched_global: [c_int; 2],
    watched_field: [c_int; 3],
    allows_world_writes: bool,
    has_states: bool,
}

/// What is left after a program has run.
#[derive(Debug, PartialEq)]
struct Outcome {
    printed: String,
    failed: bool,
    globals: Vec<u32>,
    fields: Vec<u32>,
    functions: String,
    counts: Vec<f64>,
    state: String,
}

/// What the functions of the engine can use.
struct Extra {
    execute: Execute,
    /// The fields get another place each time.
    fields: [Vec<u32>; 2],
    entities: Vec<Entity>,
    calls: u32,
}

static mut EXTRA: Option<Extra> = None;

/// # Safety
///
/// Only the test whose turn it is may use this, while it runs a program.
unsafe fn extra() -> &'static mut Extra {
    let extra = &raw mut EXTRA;
    // SAFETY: the caller guarantees this.
    unsafe { (*extra).as_mut().unwrap() }
}

/// Prints the arguments, and returns their sum.
unsafe extern "C" fn print_arguments(program: *mut Program) {
    // SAFETY: the test has set up everything.
    unsafe {
        let globals = (*program).globals.cast::<u32>();
        let count = (*program).argument_count as usize;
        let mut sum = 0_u32;
        for i in 0..count {
            let value = *globals.add(4 + 3 * i);
            sum = sum.wrapping_add(value);
            print(&format!("argument {i}: {value:x}\n"));
        }
        for i in 1..4 {
            *globals.add(i) = sum;
        }
    }
}

fn print(text: &str) {
    unsafe extern "C" {
        fn Con_Print(text: *const c_char);
    }
    let text = CString::new(text).unwrap();
    // SAFETY: a string.
    unsafe { Con_Print(text.as_ptr()) };
}

/// Runs another function of the program, like many functions of the engine.
unsafe extern "C" fn run_another(program: *mut Program) {
    // SAFETY: as above. Nothing else uses this.
    unsafe {
        let extra = extra();
        extra.calls += 1;
        if extra.calls % 4 != 0 && extra.calls < 8 {
            let statement = (*program).statement;
            let function = (*program).function;
            (extra.execute)(program, 1 + extra.calls % 3, c"another".as_ptr());
            // As engine code does it.
            (*program).statement = statement;
            (*program).function = function;
        }
    }
}

/// Makes the other interpreter go on.
unsafe extern "C" fn change_trace(program: *mut Program) {
    // SAFETY: as above.
    unsafe { (*program).trace ^= 1 };
}

/// Moves the fields of the entities, as when there are more entities than space.
unsafe extern "C" fn move_fields(program: *mut Program) {
    // SAFETY: as above.
    unsafe {
        let extra = extra();
        extra.fields.swap(0, 1);
        let [now, before] = &mut extra.fields;
        now.copy_from_slice(before);
        before.fill(0xdead_beef);
        (*program).entity_fields = now.as_mut_ptr().cast();
        for (i, entity) in extra.entities.iter_mut().enumerate() {
            entity.fields = now.as_mut_ptr().add(i * FIELDS).cast();
        }
    }
}

/// Changes how many entities there are.
unsafe extern "C" fn change_entities(program: *mut Program) {
    // SAFETY: as above.
    unsafe {
        let count = ENTITIES as c_int * 3 / 2 - (*program).max_entities;
        (*program).max_entities = count;
        (*program).entity_area = count * FIELDS as c_int;
    }
}

/// Uses some memory for texts.
unsafe extern "C" fn make_text(program: *mut Program) {
    // SAFETY: as above.
    unsafe {
        let texts = &raw mut (*program).temporary_strings;
        (*texts).size = ((*texts).size + 7).min((*texts).capacity);
    }
}

fn text<'a>(place: usize) -> &'a str {
    ["start", "next", "loop", "last"][place]
}

impl Setup {
    /// Runs its function with this number in one of the versions.
    fn run(&self, f: &Functions, number: c_uint) -> Outcome {
        self.with(f, |program| {
            let execute = [
                f.SVVM_ExecuteProgram,
                f.CLVM_ExecuteProgram,
                f.MVM_ExecuteProgram,
            ][self.index];
            // SAFETY: a complete program.
            let failed =
                unsafe { oracle_run_program(execute, program, number, c"nothing".as_ptr()) };
            if failed {
                // SAFETY: as above.
                unsafe { (f.PRVM_Crash)() };
            }
            failed
        })
    }

    /// Does something with the program, and tells what has changed.
    fn with(&self, f: &Functions, act: impl FnOnce(*mut Program) -> bool) -> Outcome {
        let mut strings = STRINGS.to_vec();
        let mut statements = self.statements.clone();
        let mut functions = self.functions.clone();
        let mut globals = self.globals.clone();
        // The last variable can be used as a vector.
        globals.extend([0; 2]);
        let mut counts = vec![0.0; statements.len()];
        let mut lines: Vec<c_int> = (0..statements.len() as c_int).map(|i| 10 + i / 2).collect();
        let mut columns: Vec<c_int> = (0..statements.len() as c_int).map(|i| i % 7).collect();
        let builtins: [Option<Builtin>; 8] = [
            None,
            Some(print_arguments),
            Some(run_another),
            Some(change_trace),
            Some(move_fields),
            Some(make_text),
            Some(change_entities),
            None,
        ];
        let mut temporary = vec![b'a'; 1 << 16];
        temporary[1] = 0;
        temporary[(1 << 16) - 1] = 0;
        console();
        // SAFETY: nothing else uses these, and they stay where they are until the end.
        unsafe {
            for i in 0..3 {
                (*oracle_fresh_program(i)).loaded = i as usize == self.index;
            }
            let program = oracle_fresh_program(self.index as c_int);
            EXTRA = Some(Extra {
                execute: [
                    f.SVVM_ExecuteProgram,
                    f.CLVM_ExecuteProgram,
                    f.MVM_ExecuteProgram,
                ][self.index],
                fields: [self.fields.clone(), self.fields.clone()],
                entities: (0..ENTITIES).map(|_| std::mem::zeroed()).collect(),
                calls: 0,
            });
            let extra = extra();
            extra.fields.swap(0, 1);
            let p = &mut *program;
            p.max_entities = ENTITIES as c_int;
            p.entity_count = ENTITIES as c_int;
            p.entities = extra.entities.as_mut_ptr();
            p.entity_size = FIELDS as c_int;
            p.entity_area = AREA as c_int;
            move_fields(program);
            p.strings = strings.as_mut_ptr().cast();
            p.strings_size = strings.len() as c_int;
            p.statements = statements.as_mut_ptr();
            p.statement_count = statements.len() as c_int;
            p.functions = functions.as_mut_ptr();
            p.function_count = functions.len() as c_int;
            p.globals = globals.as_mut_ptr().cast();
            p.global_count = GLOBALS as c_int;
            p.statement_counts = counts.as_mut_ptr();
            p.explicit_count = 5;
            p.builtins = builtins.as_ptr().cast_mut();
            p.builtin_count = builtins.len() as c_int;
            if self.has_lines {
                p.lines = lines.as_mut_ptr();
                if self.has_columns {
                    p.columns = columns.as_mut_ptr();
                }
            }
            p.break_statement = self.break_statement;
            p.break_level = 2;
            [p.watched_global, p.watched_global_kind] = self.watched_global;
            [p.watched_entity, p.watched_field, p.watched_field_kind] = self.watched_field;
            p.allows_world_writes = self.allows_world_writes;
            p.flag = c_uint::from(self.has_states);
            p.global_places[Global::Current as usize] = CURRENT as c_int;
            p.global_places[Global::Time as usize] = TIME as c_int;
            p.fields[Field::NextThink as usize] = 3;
            p.fields[Field::Frame as usize] = 4;
            p.fields[Field::Think as usize] = 5;
            // What the program does at its end.
            p.function_places[33] = CALLS as c_int + 1;
            p.function_places[12] = CALLS as c_int + 2;
            p.state = if self.has_columns {
                c"testing".as_ptr()
            } else {
                ptr::null()
            };
            p.temporary_strings.data = temporary.as_mut_ptr();
            p.temporary_strings.capacity = temporary.len() as c_int;
            p.temporary_strings.size = 3;
            oracle_program_settings(self.settings.as_ptr());
            oracle_text_settings(true, self.settings[6] != 0);

            let failed = act(program);
            let p = &*program;
            let place = |function: *mut Function| {
                if function.is_null() {
                    -1
                } else {
                    function.offset_from(p.functions)
                }
            };
            let stack: Vec<_> = p.stack[..12]
                .iter()
                .map(|frame| {
                    let costs = (frame.time, frame.statements, frame.builtins);
                    (frame.statement, place(frame.function), costs)
                })
                .collect();
            let state = format!(
                "{stack:?} {:?} {:?}",
                (p.depth, p.locals_used, p.statement, place(p.function)),
                (
                    p.argument_count,
                    p.trace,
                    p.temporary_strings.size,
                    p.functions_covered,
                    p.statements_covered,
                    p.explicit_covered,
                    p.profile_time,
                    p.loaded,
                    &p.locals[..64],
                    &p.function_places[..40],
                ),
            );
            let left = &raw mut EXTRA;
            let extra = (*left).take().unwrap();
            // Messages of the copying functions name the C function and its line.
            let printed = String::from_utf8_lossy(&console()).replace("c_PRVM_", "PRVM_");
            let printed = printed.split_inclusive('\n');
            let (mut wrong, printed): (Vec<&str>, Vec<&str>) = printed
                .filter(|line| !line.contains("src string unterminated"))
                .partition(|line| line.contains("PRVM_GetString: "));
            wrong.sort_unstable();
            Outcome {
                printed: printed.concat() + &wrong.concat(),
                failed,
                globals: globals[..GLOBALS].to_vec(),
                fields: extra.fields[0].clone(),
                functions: format!("{functions:?}"),
                counts,
                state,
            }
        }
    }
}

/// Whether the versions have different NaNs somewhere, which isn't a mistake: if something is
/// calculated with two of them, the compiler decides which one is the result.
fn has_other_nan(c: &Outcome, rust: &Outcome) -> bool {
    let is_other =
        |(a, b): (u32, u32)| a != b && f32::from_bits(a).is_nan() && f32::from_bits(b).is_nan();
    let values = |outcome: &Outcome| {
        let printed = outcome.printed.replace(['(', ')'], " ");
        let printed: Vec<u32> = printed
            .split(' ')
            .map(|word| u32::from_str_radix(word, 16).unwrap_or(0))
            .collect();
        [outcome.globals.clone(), outcome.fields.clone(), printed].concat()
    };
    values(c).into_iter().zip(values(rust)).any(is_other)
}

/// Compares the versions, and tells what the C one did. The other result is whether they
/// had other NaNs.
fn compare(setup: &Setup, number: c_uint) -> (Outcome, bool) {
    let c = setup.run(&C, number);
    let rust = setup.run(&RUST, number);
    if c != rust && has_other_nan(&c, &rust) {
        return (c, true);
    }
    if c != rust {
        let first = c
            .printed
            .lines()
            .zip(rust.printed.lines())
            .find(|(a, b)| a != b);
        let global = (0..GLOBALS).find(|&i| c.globals[i] != rust.globals[i]);
        let statements = &setup.statements;
        assert_eq!(first, None, "{statements:?}");
        let values = global.map(|i| (i, c.globals[i], rust.globals[i]));
        assert_eq!(values, None, "{statements:?} {:?}", setup.globals);
        assert_eq!(rust, c);
    }
    (c, false)
}

/// Numbers of all kinds.
fn number(rng: &mut Rng) -> f32 {
    match rng.below(8) {
        0 => 0.0,
        1 => -0.0,
        2 => f32::from_bits(rng.bits() as u32),
        3 => (rng.signed() * 1e10) as f32,
        4 | 5 => rng.below(40) as f32 - 20.0,
        _ => (rng.signed() * 100.0) as f32,
    }
}

fn integer(rng: &mut Rng) -> c_int {
    match rng.below(8) {
        0 => 0,
        1 => i32::MIN,
        2 => -1,
        3 => rng.bits() as i32,
        // Also places of global variables, but not of those in `COUNTER`.
        _ => [rng.below(54) as c_int - 30, 28 + rng.below(20) as c_int][rng.below(2)],
    }
}

const TEXT_PLACES: [u32; 9] = [0, 1, 7, 12, 17, 22, 27, 32, 34];

/// What a program starts with. Everything that shouldn't be a number is valid.
fn setup(rng: &mut Rng) -> Setup {
    let mut globals = vec![0; GLOBALS];
    for value in &mut globals[..INTEGERS] {
        *value = number(rng).to_bits();
    }
    for value in &mut globals[INTEGERS..TEXTS] {
        *value = integer(rng) as u32;
    }
    for value in &mut globals[TEXTS..PLACES] {
        *value = TEXT_PLACES[rng.below(9)];
    }
    for value in &mut globals[PLACES..ADDRESSES] {
        *value = rng.below(ENTITIES) as u32;
    }
    for value in &mut globals[ADDRESSES..OFFSETS] {
        // Of a global variable or of a field, and sometimes of neither.
        *value = BASE + (28 + rng.below(GLOBALS - 28 + AREA + 2)) as u32;
    }
    for value in &mut globals[OFFSETS..CALLS] {
        *value = rng.below(4) as u32;
    }
    for value in &mut globals[CALLS..LOCALS] {
        *value = 1 + rng.below(12) as u32;
    }
    for value in &mut globals[LOCALS..] {
        *value = number(rng).to_bits();
    }
    globals[CURRENT] = rng.below(ENTITIES) as u32;
    let fields = (0..AREA).map(|_| number(rng).to_bits()).collect();
    let chance = |rng: &mut Rng, n| c_int::from(rng.below(n) == 0);
    Setup {
        index: rng.below(3),
        statements: Vec::new(),
        functions: vec![EMPTY; 1],
        globals,
        fields,
        settings: [
            chance(rng, 3) * rng.below(8) as c_int,
            chance(rng, 4),
            chance(rng, 4),
            chance(rng, 12),
            chance(rng, 2),
            chance(rng, 2),
            chance(rng, 3),
            1,
        ],
        has_lines: rng.below(2) == 0,
        has_columns: rng.below(2) == 0,
        break_statement: -1,
        watched_global: [0; 2],
        watched_field: [0; 3],
        allows_world_writes: rng.below(2) == 0,
        has_states: rng.below(4) != 0,
    }
}

const EMPTY: Function = Function {
    first_statement: 0,
    first_local: 0,
    locals: 0,
    time: 0.0,
    builtin_time: 0.0,
    statements: 0.0,
    builtins: 0.0,
    calls: 0.0,
    engine_time: 0.0,
    total_time: 0.0,
    total_statements: 0.0,
    total_builtins: 0.0,
    recursion: 0,
    name: 0,
    file: 34,
    parameter_count: 0,
    parameter_sizes: [0; 8],
};

/// The functions that programs can call after these: those of the engine, one that doesn't
/// exist, and one number too many.
fn add_functions(rng: &mut Rng, setup: &mut Setup, starts: &[usize]) {
    for (i, &start) in starts.iter().enumerate() {
        let locals = rng.below(12);
        let mut parameter_sizes = [0; 8];
        let parameter_count = rng.below(4);
        let mut left = locals;
        for size in &mut parameter_sizes[..parameter_count] {
            *size = if rng.below(3) == 0 { 3 } else { 1 }.min(left) as u8;
            left -= usize::from(*size);
        }
        setup.functions.push(Function {
            first_statement: start as c_int,
            first_local: (LOCALS + rng.below(12)) as c_int,
            locals: locals as c_int,
            name: [1, 7, 12, 17][i % 4],
            parameter_count: parameter_count as c_int,
            parameter_sizes,
            ..EMPTY
        });
    }
    for number in 1..=8 {
        setup.functions.push(Function {
            first_statement: -number,
            name: 22,
            ..EMPTY
        });
    }
}

const SUB_F: u32 = 8;
const STORE_F: u32 = 31;
const NOT_F: u32 = 44;
const EQ_F: u32 = 10;
const RETURN: u32 = 43;
const IF: u32 = 49;
const IFNOT: u32 = 50;
const CALL0: u32 = 51;
const CALL8: u32 = 59;
const GOTO: u32 = 61;
const STOREP_I: u32 = 127;
const LOAD_I: u32 = 126;

/// All instructions, from the C header.
fn instructions() -> Vec<(u32, String)> {
    let header = std::fs::read_to_string("../../pr_comp.h").unwrap();
    let mut found = Vec::new();
    for line in header.lines() {
        let Some((name, rest)) = line.trim().split_once(" = ") else {
            continue;
        };
        let number = rest.split(',').next().unwrap().trim();
        if let (Some(name), Ok(number)) = (name.strip_prefix("OP_"), number.parse()) {
            if name != "NUMREALOPS" {
                found.push((number, name.to_owned()));
            }
        }
    }
    assert_eq!(found.len(), 155);
    found
}

/// Global variables that make sense for an instruction with this name.
fn operands(rng: &mut Rng, name: &str) -> [c_int; 3] {
    let pick = |rng: &mut Rng, from: usize, to: usize| (from + rng.below(to - from)) as c_int;
    let of = |rng: &mut Rng, kind: &str| match kind {
        "F" => pick(rng, NUMBERS, INTEGERS),
        "V" => pick(rng, NUMBERS, INTEGERS - 2),
        "S" => pick(rng, TEXTS, PLACES),
        "ENT" | "E" => pick(rng, PLACES, ADDRESSES),
        "FLD" | "OFFSET" => pick(rng, OFFSETS, CALLS),
        "FNC" => pick(rng, CALLS, LOCALS),
        "P" => pick(rng, ADDRESSES, OFFSETS),
        _ => pick(rng, INTEGERS, TEXTS),
    };
    let (what, kind) = name.split_once('_').unwrap_or((name, ""));
    let letter = |n: usize| match &kind[..kind.len().min(2)] {
        "FV" | "VF" | "IF" | "FI" | "VI" => &kind[n..=n],
        _ => kind,
    };
    let mut found = match what {
        "LOAD" => [of(rng, "ENT"), of(rng, "FLD"), of(rng, kind)],
        "ADDRESS" => [of(rng, "ENT"), of(rng, "FLD"), of(rng, "P")],
        "STOREP" => [of(rng, kind), of(rng, "P"), of(rng, "OFFSET")],
        "LOADP" => [of(rng, "P"), of(rng, "OFFSET"), of(rng, kind)],
        "LOADA" => [of(rng, kind), of(rng, "OFFSET"), of(rng, kind)],
        "GSTOREP" => [of(rng, kind), of(rng, "I"), 0],
        "GLOAD" => [of(rng, "I"), 0, of(rng, kind)],
        "STORE" => [of(rng, kind), of(rng, kind), -1],
        "GLOBALADDRESS" => [of(rng, "F"), of(rng, "OFFSET"), of(rng, "P")],
        "BOUNDCHECK" => [
            of(rng, "I"),
            1 + rng.below(40) as c_int,
            rng.below(5) as c_int,
        ],
        "STATE" => [of(rng, "F"), of(rng, "FNC"), -1],
        "NOT" => [of(rng, kind), -1, of(rng, "F")],
        "CONV" => [of(rng, &kind[..1]), 0, of(rng, &kind[3..])],
        _ => [of(rng, letter(0)), of(rng, letter(1)), of(rng, "V")],
    };
    // Something else, also for what is written.
    if rng.below(10) == 0 {
        let place = rng.below(3);
        if found[place] >= 0 && !matches!(name, "BOUNDCHECK" | "GLOAD_V") {
            found[place] = pick(rng, NUMBERS, GLOBALS);
        }
    }
    found
}

/// Programs that only have one instruction and end.
#[test]
fn instructions_match() {
    let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
    let mut rng = Rng(1);
    let (mut errors, mut warnings, mut unclear) = (0, 0, 0);
    for (op, name) in instructions() {
        for i in 0..600 {
            let mut setup = setup(&mut rng);
            let mut operands = operands(&mut rng, &name);
            // The newest ones are for the interpreter that can also stop.
            if op > 203 || i % 3 == 0 {
                setup.break_statement = 1000;
            }
            match op {
                0 | RETURN => operands[0] = operands[0].max(0),
                IF | IFNOT | GOTO => operands = [operands[0], 2, -1],
                CALL0..=CALL8 => operands = [(CALLS + rng.below(14)) as c_int, -1, -1],
                STOREP_I => {
                    operands[1] = OFFSETS as c_int;
                    setup.globals[OFFSETS] = rng.below(AREA) as u32;
                }
                LOAD_I => {
                    operands[..2].copy_from_slice(&[PLACES as c_int, OFFSETS as c_int]);
                    setup.globals[OFFSETS] = rng.below(FIELDS) as u32;
                }
                _ => {}
            }
            if op == GOTO {
                operands = [2, -1, -1];
            }
            let end = Statement {
                op: RETURN,
                operands: [rng.below(GLOBALS) as c_int, -1, -1],
            };
            setup.statements = vec![end; 5];
            setup.statements[1] = Statement { op, operands };
            add_functions(&mut rng, &mut setup, &[1, 2, 3, 4]);
            let (outcome, is_unclear) = compare(&setup, 1);
            let is_calculation = ["ADD_", "SUB_", "MUL_", "DIV_"]
                .iter()
                .any(|what| name.starts_with(what));
            assert!(is_calculation || !is_unclear, "{name}");
            unclear += usize::from(is_unclear);
            errors += usize::from(outcome.failed);
            warnings += usize::from(outcome.printed.contains(" at 1: "));
        }
    }
    assert!(errors > 6000 && warnings > 700, "{errors} {warnings}");
    assert!(unclear < 300, "{unclear}");
}

/// Longer ones that jump and call functions.
#[test]
fn programs_match() {
    let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
    let mut rng = Rng(2);
    let all = instructions();
    let (mut finished, mut unclear) = (0, 0);
    for _ in 0..30_000 {
        let mut setup = setup(&mut rng);
        let is_slow = rng.below(3) == 0;
        let length = 20 + rng.below(100);
        for (value, i) in setup.globals[CALLS..CALLS + 12].iter_mut().zip(1..) {
            *value = i;
        }
        let counts = [2 + rng.below(3), 1, 2, 0];
        for (place, count) in COUNTER.into_iter().zip(counts) {
            setup.globals[place as usize] = (count as f32).to_bits();
        }
        let mut starts = Vec::new();
        let mut places = Vec::new();
        for i in 0..length {
            if i == starts.len() * length / 4 {
                starts.push(setup.statements.len());
            }
            places.push(setup.statements.len() as c_int);
            // Also backwards, but only a few times.
            if i % 20 == 15 {
                let [counter, one, last, goes_on] = COUNTER;
                let loops = [
                    (SUB_F, [counter, one, counter]),
                    (EQ_F, [counter, last, goes_on]),
                    (IF, [goes_on, -2 - rng.below(i) as c_int, -1]),
                ];
                setup
                    .statements
                    .extend(loops.map(|(op, operands)| Statement { op, operands }));
            }
            let (op, operands) = match rng.below(12) {
                _ if i + 1 == length => (RETURN, [NUMBERS as c_int, -1, -1]),
                0 => {
                    let op = CALL0 + rng.below(9) as u32;
                    // Only functions that start later, so that it ends.
                    let place = if rng.below(200) == 0 {
                        NUMBERS + rng.below(INTEGERS - NUMBERS)
                    } else {
                        let first = starts.len();
                        CALLS + first + rng.below(12 - first)
                    };
                    (op, [place as c_int, -1, -1])
                }
                1 => {
                    let by = 1 + rng.below((length - i - 1).min(9)) as c_int;
                    let place = (NUMBERS + rng.below(TEXTS - NUMBERS)) as c_int;
                    match rng.below(3) {
                        0 => (GOTO, [by, -1, -1]),
                        1 => (IF, [place, by, -1]),
                        _ => (IFNOT, [place, by, -1]),
                    }
                }
                2 if rng.below(3) == 0 => (RETURN, [rng.below(GLOBALS) as c_int, -1, -1]),
                _ => loop {
                    let (op, name) = &all[rng.below(all.len())];
                    if matches!(*op, 0 | RETURN | IF..=CALL8 | GOTO | STOREP_I | LOAD_I)
                        || *op > 203 && !is_slow
                    {
                        continue;
                    }
                    break (*op, operands(&mut rng, name));
                },
            };
            setup.statements.push(Statement { op, operands });
        }
        // Those before a jump backwards belong to it, so nothing goes in between.
        for (i, &place) in places.iter().enumerate() {
            let place = place as usize + if i % 20 == 15 { 3 } else { 0 };
            let statement = &mut setup.statements[place];
            let by = match statement.op {
                GOTO => 0,
                IF | IFNOT => 1,
                _ => continue,
            };
            let target = places[i + statement.operands[by] as usize];
            statement.operands[by] = target - place as c_int;
        }
        if is_slow {
            setup.break_statement = rng.below(200) as c_int;
            if rng.below(2) == 0 {
                setup.watched_global = [rng.below(GLOBALS) as c_int, 2 + rng.below(2) as c_int];
            }
            if rng.below(2) == 0 {
                let entity = rng.below(ENTITIES + 2) as c_int;
                setup.watched_field = [entity, rng.below(FIELDS - 2) as c_int, 3];
            }
        }
        add_functions(&mut rng, &mut setup, &starts);
        let (outcome, is_unclear) = compare(&setup, 1 + rng.below(4) as c_uint);
        unclear += usize::from(is_unclear);
        finished += usize::from(!outcome.failed);
    }
    assert!(finished > 9000, "{finished}");
    assert!(unclear < 300, "{unclear}");
}

/// Functions of the engine that can't be called, too many calls, and a program that doesn't end.
#[test]
fn errors_match() {
    let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
    let mut rng = Rng(3);
    let call = Statement {
        op: CALL0,
        operands: [CALLS as c_int, -1, -1],
    };
    let mut seen = String::new();
    for i in 0..60 {
        let mut setup = setup(&mut rng);
        setup.settings[3] = 0;
        // It calls itself.
        setup.statements = vec![call, call];
        setup.globals[CALLS] = 1;
        add_functions(&mut rng, &mut setup, &[0]);
        setup.functions[1].first_local = 120;
        // With 32, there is space for the variables of exactly 512 calls.
        setup.functions[1].locals = [0, 32, 12, 3][i % 4];
        match i % 5 {
            0 => {
                // The second one goes on for ever.
                setup.statements[0].op = NOT_F;
                setup.statements[0].operands = [NUMBERS as c_int, -1, NUMBERS as c_int + 1];
                setup.statements[1].op = GOTO;
                setup.statements[1].operands = [0, -1, -1];
            }
            1 => setup.globals[CURRENT] = 0,
            _ => {}
        }
        let number = [1, 1, 0, 1, 9999][i % 5];
        seen += &compare(&setup, number).0.printed;
    }
    let expected = [
        "error: stack overflow",
        "locals stack overflow in",
        "runaway loop counter hit limit",
        "_ExecuteProgram: nothing",
        "entity ",
        "QuakeC crash report",
    ];
    for text in expected {
        assert!(seen.contains(text), "{text}");
    }
}

/// Programs that jump about 10 million times, which is the limit.
#[test]
fn long_loops_match() {
    let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
    let mut rng = Rng(6);
    let mut seen = [0; 2];
    for i in 0..12 {
        let mut setup = setup(&mut rng);
        setup.settings = [0, 0, 0, 0, 0, 0, 0, c_int::from(i % 4 != 0)];
        // The second function changes the interpreter twice, and the third one is only called
        // once, so that messages leave it out if it has to cost more.
        let [counter, one, ..] = COUNTER;
        let small = NUMBERS as c_int;
        let call = |number: usize| (CALL0, [(CALLS + number) as c_int, -1, -1]);
        let code = [
            call(2),
            call(1),
            (SUB_F, [counter, one, counter]),
            // `small` is 0 when `counter` isn't.
            (NOT_F, [counter, -1, small]),
            match i % 3 {
                0 => (IF, [counter, -2, -1]),
                1 => (IFNOT, [small, -2, -1]),
                _ => (IF, [small, 2, -1]),
            },
            (GOTO, [if i % 3 == 2 { -3 } else { 1 }, -1, -1]),
            (RETURN, [counter, -1, -1]),
            call(7),
            call(7),
            (RETURN, [counter, -1, -1]),
            (RETURN, [counter, -1, -1]),
        ];
        let code = code.map(|(op, operands)| Statement { op, operands });
        setup.statements = code.into();
        add_functions(&mut rng, &mut setup, &[0, 7, 10, 10]);
        for function in &mut setup.functions[1..5] {
            (function.locals, function.parameter_count) = (0, 0);
        }
        // More than the 100,000 that make the list show it.
        setup.functions[2].statements = 1e6;
        for (value, i) in setup.globals[CALLS..CALLS + 12].iter_mut().zip(1..) {
            *value = i;
        }
        let rounds = [9_999_990, 10_000_003][i / 4 % 2];
        setup.globals[counter as usize] = (rounds as f32).to_bits();
        setup.globals[one as usize] = 1_f32.to_bits();
        let (outcome, _) = compare(&setup, 1);
        seen[usize::from(outcome.failed)] += 1;
    }
    assert!(seen[0] > 3 && seen[1] > 2, "{seen:?}");

    // The interpreter changes in the middle, and still counts all.
    for op in [IF, IFNOT] {
        let mut setup = setup(&mut rng);
        setup.settings = [0, 0, 0, 0, 0, 0, 0, 1];
        let [counter, one, ..] = COUNTER;
        let small = NUMBERS as c_int;
        let mut code = Vec::new();
        for _ in 0..2 {
            let rounds = INTEGERS as c_int - 1;
            let jump = match op {
                IF => (IF, [counter, -2, -1]),
                _ => (IFNOT, [small, -2, -1]),
            };
            code.extend([
                (STORE_F, [rounds, counter, -1]),
                (SUB_F, [counter, one, counter]),
                (NOT_F, [counter, -1, small]),
                jump,
                (CALL0, [CALLS as c_int, -1, -1]),
                (CALL0, [CALLS as c_int, -1, -1]),
            ]);
        }
        code.push((RETURN, [counter, -1, -1]));
        let code = code.into_iter();
        setup.statements = code
            .map(|(op, operands)| Statement { op, operands })
            .collect();
        add_functions(&mut rng, &mut setup, &[0, 0, 0, 0]);
        setup.functions[1].locals = 0;
        setup.functions[1].parameter_count = 0;
        setup.functions[2].statements = 1e6;
        setup.globals[CALLS] = 7;
        setup.globals[one as usize] = 1_f32.to_bits();
        setup.globals[INTEGERS - 1] = 6e6_f32.to_bits();
        let (outcome, _) = compare(&setup, 1);
        assert!(outcome.failed && outcome.printed.contains("runaway"));
    }
}

/// The commands and other functions that print something about programs.
#[test]
fn messages_match() {
    let _turn = TURN.lock().unwrap_or_else(|error| error.into_inner());
    let mut rng = Rng(4);
    let all = instructions();
    for i in 0..4000 {
        let mut setup = setup(&mut rng);
        for _ in 0..40 {
            let (op, name) = &all[rng.below(all.len())];
            let operands = match *op {
                GOTO => [3, -1, -1],
                IF | IFNOT => [30, -3, -1],
                CALL0..=CALL8 | RETURN | 0 => [40, -1, -1],
                _ => operands(&mut rng, name),
            };
            setup.statements.push(Statement { op: *op, operands });
        }
        // Some without a name.
        setup.statements[20].op = [112, 204, 212, 229, 5000][rng.below(5)];
        add_functions(&mut rng, &mut setup, &[0, 10, 20, 30]);
        for function in &mut setup.functions {
            if rng.below(4) != 0 {
                let mut cost = || (rng.signed().max(0.0) * 1000.0).floor() / 16.0;
                function.time = cost() / 100.0;
                function.builtin_time = cost() / 100.0;
                function.statements = cost() * 16.0;
                function.builtins = cost() * 16.0;
                function.calls = cost() * 16.0;
                function.engine_time = cost() / 100.0;
                function.total_time = cost() / 100.0;
                function.total_statements = cost() * 16.0;
                function.total_builtins = cost() * 16.0;
            }
        }
        let depth = rng.below(8);
        let frames: Vec<[c_int; 2]> = (0..9)
            .map(|_| [rng.below(40) as c_int, rng.below(6) as c_int - 1])
            .collect();
        let size = 1 + rng.below(300);
        let words: Vec<CString> = [
            "command",
            ["server", "client", "menu", "nothing"][rng.below(4)],
            [text(rng.below(4)), "text", "3", "none"][rng.below(4)],
            "more",
        ]
        .map(|word| CString::new(word).unwrap())
        .into();
        let count = 1 + rng.below(4);
        let level = rng.below(6) as c_int;
        let least = [0.0, 0.001, 0.00001][rng.below(3)];
        let [c, rust] = [&C, &RUST].map(|f| {
            setup.with(f, |program| {
                let words: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
                // SAFETY: a complete program.
                unsafe {
                    let functions = (*program).functions;
                    let function = |number: c_int| {
                        if number < 0 {
                            ptr::null_mut()
                        } else {
                            functions.offset(number as isize)
                        }
                    };
                    for (frame, [statement, number]) in (*program).stack.iter_mut().zip(&frames) {
                        (frame.statement, frame.function) = (*statement, function(*number));
                    }
                    (*program).depth = depth as c_int;
                    (*program).statement = frames[8][0];
                    (*program).function = function(frames[8][1].max(1));
                    let command =
                        oracle_setting_command(ptr::null_mut(), 0, count as c_int, words.as_ptr());
                    let command = command.cast();
                    match i % 10 {
                        0 => (f.PRVM_PrintFunction_f)(command),
                        1 => (f.PRVM_StackTrace)(program),
                        2 => {
                            let mut buffer = [1; 301];
                            (f.PRVM_ShortStackTrace)(program, buffer.as_mut_ptr(), size);
                            let written = CStr::from_ptr(buffer.as_ptr());
                            print(&format!("{written:?} {:?}", &buffer[size..]));
                            (f.PRVM_ShortStackTrace)(ptr::null_mut(), buffer.as_mut_ptr(), size);
                            print(&format!("{:?}", CStr::from_ptr(buffer.as_ptr())));
                        }
                        3 => (f.PRVM_Profile)(program, level, least, 0),
                        4 => (f.PRVM_Profile)(program, level, least, 1),
                        5 => (f.PRVM_CallProfile_f)(command),
                        6 => (f.PRVM_Profile_f)(command),
                        7 => (f.PRVM_ChildProfile_f)(command),
                        8 => {
                            if !setup.has_lines {
                                (*program).function = function(frames[8][1]);
                            }
                            (f.PRVM_PrintState)(program, level);
                        }
                        _ => {
                            let function = (*program).function;
                            (f.PRVM_ExplicitCoverageEvent)(program, function, frames[0][0]);
                            (f.PRVM_Crash)();
                            (f.PRVM_Init_Exec)(program);
                            (f.PRVM_Crash)();
                        }
                    }
                }
                false
            })
        });
        assert_eq!(rust.printed, c.printed, "{i}");
        assert_eq!(rust, c, "{i}");
    }
}
