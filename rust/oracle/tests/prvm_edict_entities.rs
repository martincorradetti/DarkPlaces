//! The functions of `prvm_edict.c` for entities and global variables against their Rust
//! replacement.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fmt::Write as _;

use std::mem::offset_of;
use std::ptr::{null, null_mut};
use std::slice::from_raw_parts;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::program::{
    Definition, Entity, Field, Function, Global, Known, Private, Program, Value,
};
use dp_oracle::prvm_edict_entities::*;
use dp_oracle::prvm_edict_strings::oracle_text_settings;
use dp_oracle::{Rng, console};

/// The programs and settings are the same for all threads, so only one test runs at a time.
fn lock() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The flag for variables that saved games have.
const SAVED: u32 = 1 << 15;
/// The first global variable that has a name. The program's functions get their arguments in the
/// first ones, and `self` and `time` are at 28 and 29.
const NAMED: usize = 30;
const GLOBALS: usize = 64;
const ENTITY_LIMIT: usize = 300;

const FIELD_NAMES: &[&str] = &[
    "classname",
    "angles",
    "light_lev",
    "message",
    "origin",
    "origin_x",
    "origin_y",
    "target",
    "enemy",
    "think",
    "touch",
    "size",
    "size_x",
    "size_z",
    "_hidden",
    "a",
    "x",
    "ab",
    "health",
    "netname",
    "movedir",
    "owner",
    "flags",
    "wait",
    "light",
    "angle",
    "nothing_",
    "spawnflags",
    "frame_1",
    "view_w",
    "_c",
];
const GLOBAL_NAMES: &[&str] = &[
    "serverflags",
    "world",
    "mapname",
    "v_forward",
    "v_forward_x",
    "v_forward_z",
    "__fullspawndata",
    "_secret",
    "b",
    "y",
    "msg_entity",
    "activator",
    "force_retouch",
    "main",
    "newmis",
    "coop",
    "classname",
    "skill",
    "trace_plane_normal",
    "a_function",
    "a_field",
];
const FUNCTION_NAMES: &[&str] = &[
    "",
    "worldspawn",
    "spawnfunc_worldspawn",
    "info_player_start",
    "spawnfunc_light",
    "monster",
    "spawnfunc_monster",
    "SUB_Null",
    "door_use",
    "T_Damage",
    "spawnfunc_func_wall",
    "0start",
    "func_wall",
];
const CLASSES: &[&str] = &[
    "worldspawn",
    "info_player_start",
    "light",
    "monster",
    "func_wall",
    "unknown_class",
    "SUB_Null",
    "door_use",
    "",
];

fn c_text(text: impl Into<Vec<u8>>) -> CString {
    let mut text = text.into();
    text.retain(|&byte| byte != 0);
    CString::new(text).unwrap()
}

/// A program that is the same for both versions.
#[derive(Clone)]
struct Setup {
    number: c_int,
    strings: Vec<u8>,
    fields: Vec<Definition>,
    globals: Vec<Definition>,
    functions: Vec<Function>,
    entity_size: usize,
    entities: [c_int; 4],
    class_name: c_int,
    prefix: c_int,
    known: [c_int; 4],
    depth: c_int,
    seed: c_uint,
    leaks: bool,
    errors: bool,
    world: bool,
}

impl Setup {
    fn text(&mut self, text: &str) -> c_int {
        let place = self.strings.len() as c_int;
        self.strings.extend(text.as_bytes());
        self.strings.push(0);
        place
    }

    fn name(&self, place: c_int) -> &str {
        let rest = &self.strings[place as usize..];
        let name = CStr::from_bytes_until_nul(rest).unwrap();
        name.to_str().unwrap()
    }

    fn random(rng: &mut Rng) -> Self {
        let used = 1 + rng.below(12) as c_int;
        let mut setup = Self {
            number: rng.below(3) as c_int,
            strings: vec![0],
            fields: Vec::new(),
            globals: Vec::new(),
            functions: Vec::new(),
            entity_size: 0,
            entities: [
                used,
                used + rng.below(6) as c_int,
                [20, ENTITY_LIMIT as c_int][rng.below(2)],
                rng.below(used as usize) as c_int,
            ],
            class_name: 1,
            prefix: 40,
            known: [0; 4],
            depth: rng.below(5) as c_int,
            seed: rng.bits() as c_uint,
            leaks: rng.below(3) == 0,
            errors: rng.below(3) == 0,
            world: rng.below(2) == 0,
        };
        // Nothing, the class, and random ones.
        setup.entity_size = 2;
        let long = "long_name".repeat(40);
        for index in 0..4 + rng.below(28) {
            let name = match (index, rng.below(30)) {
                (0, _) => "",
                (1, _) => "classname",
                (_, 0) => &long,
                (_, 1) => &long[..255],
                (_, 2) => &long[..253],
                _ => FIELD_NAMES[rng.below(FIELD_NAMES.len())],
            };
            let kind = match index {
                0 => 0,
                1 => 1,
                _ => kind_for(name, rng),
            };
            let place = match index {
                0 => 0,
                1 => 1,
                // It shares its place with others.
                _ if rng.below(6) == 0 => rng.below(setup.entity_size),
                _ => setup.entity_size,
            };
            setup.entity_size = setup.entity_size.max(place + size(kind));
            let name = setup.text(name);
            // Sometimes the end of a text is a name, too.
            let name = match rng.below(12) {
                back @ 0..2 if index > 1 && setup.name(name).len() > 2 => {
                    setup.strings.len() as c_int - 1 - back as c_int
                }
                _ => name,
            };
            let kind = if rng.below(3) == 0 {
                kind | SAVED
            } else {
                kind
            };
            setup.fields.push(Definition {
                kind,
                place: place as u32,
                name,
            });
        }
        for index in 0..4 + rng.below(20) {
            let name = match (index, rng.below(30)) {
                (0, _) => "",
                (_, 0) => &long,
                _ => GLOBAL_NAMES[rng.below(GLOBAL_NAMES.len())],
            };
            let kind = if index == 0 { 0 } else { kind_for(name, rng) };
            let place = NAMED + rng.below(GLOBALS - NAMED - 2);
            let name = setup.text(name);
            let kind = if rng.below(2) == 0 {
                kind | SAVED
            } else {
                kind
            };
            setup.globals.push(Definition {
                kind,
                place: place as u32,
                name,
            });
        }
        let count = 6 + rng.below(FUNCTION_NAMES.len());
        for index in 0..count {
            let name = match index {
                0 => "",
                _ => FUNCTION_NAMES[rng.below(FUNCTION_NAMES.len())],
            };
            let name = setup.text(name);
            // SAFETY: all of it is numbers.
            let mut function: Function = unsafe { std::mem::zeroed() };
            function.name = name;
            function.first_statement = rng.below(36) as c_int - 4;
            setup.functions.push(function);
        }
        setup.known = [0; 4].map(|_| match rng.below(3) {
            0 => 0,
            _ => rng.below(count) as c_int,
        });
        setup
    }

    /// What a definition contains.
    fn kind(list: &[Definition], names: &Self, name: &[u8]) -> Option<u32> {
        let found = list.iter().find(|d| names.name(d.name).as_bytes() == name);
        found.map(|definition| definition.kind & !SAVED)
    }
}

fn kind_for(name: &str, rng: &mut Rng) -> u32 {
    match name {
        "origin" | "angles" | "size" | "v_forward" | "movedir" if rng.below(8) > 0 => 3,
        "message" | "netname" | "target" | "__fullspawndata" if rng.below(8) > 0 => 1,
        // Few entities can be read if they have fields that can't.
        _ => [0, 1, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4, 5, 5, 6, 6, 7][rng.below(17)],
    }
}

fn size(kind: u32) -> usize {
    match kind {
        3 => 3,
        // An address.
        7 => 2,
        _ => 1,
    }
}

enum Action {
    Command(usize, Vec<CString>, Option<CString>),
    FindField(CString),
    FindGlobal(CString),
    FindFunction(CString),
    FindProgram(CString, bool),
    FieldAt(u32),
    /// The type, and the size of the line.
    Value(u32, Value, usize),
    GlobalText(c_int, usize, bool),
    Print(usize, Option<CString>),
    PrintNumber(c_int, Option<CString>),
    Write(usize),
    WriteGlobals,
    ParseGlobals(CString),
    /// The field or variable, the entity, and the text.
    Parse(usize, Option<usize>, CString, bool),
    ParseEntity(CString, usize, bool),
    Load(CString),
    Make,
    Free(usize),
    CanMake(usize),
    Clear(usize),
    Prepare(usize),
    /// With a text and where it ends.
    Spawn(usize, Option<(CString, usize)>),
    Finish(usize),
    Origin,
    Stop(c_int, CString),
    /// What it was, what it is, and whether the message is long.
    Watch(u32, Value, Value, CString),
    Update,
    SetGlobal(usize, u32),
    SetField(usize, usize, u32),
    State(bool),
    Settings(Settings),
}

#[derive(Clone, Copy)]
struct Settings {
    real: f64,
    time: f64,
    developer: c_int,
    parsing: c_int,
    dump: bool,
    startup: f32,
    never: bool,
    noescapes: &'static CStr,
}

const DEFAULT: Settings = Settings {
    real: 10.0,
    time: 5.0,
    developer: 0,
    parsing: 0,
    dump: false,
    startup: 2.0,
    never: false,
    noescapes: c"",
};

fn apply(s: &Settings) {
    let text = s.noescapes.as_ptr();
    // SAFETY: only changes settings. The text is always there.
    unsafe {
        oracle_entity_settings(
            s.real,
            s.time,
            s.developer,
            s.parsing,
            s.dump,
            s.startup,
            s.never,
            text,
        );
    }
}

/// The commands and their names, and how many words they want.
type Command = unsafe extern "C" fn(*mut c_void);
const COMMANDS: [fn(&Functions) -> Command; 15] = [
    |f| f.PRVM_ED_PrintEdicts_f,
    |f| f.PRVM_ED_PrintEdict_f,
    |f| f.PRVM_ED_Count_f,
    |f| f.PRVM_GameCommand_Server_f,
    |f| f.PRVM_GameCommand_Client_f,
    |f| f.PRVM_GameCommand_Menu_f,
    |f| f.PRVM_ED_EdictGet_f,
    |f| f.PRVM_ED_GlobalGet_f,
    |f| f.PRVM_ED_EdictSet_f,
    |f| f.PRVM_Fields_f,
    |f| f.PRVM_Globals_f,
    |f| f.PRVM_Global_f,
    |f| f.PRVM_GlobalSet_f,
    |f| f.PRVM_Breakpoint_f,
    |f| f.PRVM_GlobalWatchpoint_f,
];

struct Step {
    functions: &'static Functions,
    program: *mut Program,
    action: *const Action,
    result: i64,
    line: *mut c_char,
}

static mut STEP: *mut Step = null_mut();

fn pointer(text: &Option<CString>) -> *const c_char {
    text.as_ref().map_or(null(), |text| text.as_ptr())
}

extern "C" fn perform() {
    // SAFETY: the holder of the lock has set it. Nothing here has to be freed if this leaves with
    // an error.
    unsafe {
        let step = STEP;
        let (f, p, line) = ((*step).functions, (*step).program, (*step).line);
        let entity = |number: usize| (*p).entities.add(number);
        let field = |d: *mut Definition| d.offset_from((*p).field_definitions) as i64;
        let global = |d: *mut Definition| d.offset_from((*p).global_definitions) as i64;
        let result = match &*(*step).action {
            Action::Command(number, words, args) => {
                let mut list = [null(); 16];
                for (place, word) in list.iter_mut().zip(words) {
                    *place = word.as_ptr();
                }
                let count = words.len() as c_int;
                let command = oracle_entity_command(count, list.as_ptr(), pointer(args));
                let run = match COMMANDS.get(*number) {
                    Some(command) => command(f),
                    None => f.PRVM_EdictWatchpoint_f,
                };
                run(command);
                0
            }
            Action::FindField(name) => {
                let found = (f.PRVM_ED_FindField)(p, name.as_ptr());
                let found = if found.is_null() { -1 } else { field(found) };
                found * 1000 + i64::from((f.PRVM_ED_FindFieldOffset)(p, name.as_ptr()))
            }
            Action::FindGlobal(name) => {
                let found = (f.PRVM_ED_FindGlobal)(p, name.as_ptr());
                let found = if found.is_null() { -1 } else { global(found) };
                let value = (f.PRVM_ED_FindGlobalEval)(p, name.as_ptr());
                let value = match value.is_null() {
                    true => -1,
                    false => value.cast::<f32>().offset_from((*p).globals) as i64,
                };
                let place = i64::from((f.PRVM_ED_FindGlobalOffset)(p, name.as_ptr()));
                found * 1_000_000 + value * 1000 + place
            }
            Action::FindFunction(name) => {
                let found = (f.PRVM_ED_FindFunction)(p, name.as_ptr());
                let found = match found.is_null() {
                    true => -1,
                    false => found.offset_from((*p).functions) as i64,
                };
                found * 1000 + i64::from((f.PRVM_ED_FindFunctionOffset)(p, name.as_ptr()))
            }
            Action::FindProgram(name, friendly) => {
                let found = match friendly {
                    true => (f.PRVM_FriendlyProgFromString)(name.as_ptr()),
                    false => (f.PRVM_ProgFromString)(name.as_ptr()),
                };
                if found.is_null() {
                    -1
                } else {
                    i64::from(found == p)
                }
            }
            Action::FieldAt(place) => {
                let found = (f.PRVM_ED_FieldAtOfs)(p, *place);
                if found.is_null() { -1 } else { field(found) }
            }
            Action::Value(kind, value, length) => {
                let mut value = *value;
                (f.PRVM_UglyValueString)(p, *kind, &mut value, line, *length) as i64 - line as i64
            }
            Action::GlobalText(place, length, contents) => {
                let run = match contents {
                    true => f.PRVM_GlobalString,
                    false => f.PRVM_GlobalStringNoContents,
                };
                run(p, *place, line, *length) as i64 - line as i64
            }
            Action::Print(number, wildcard) => {
                (f.PRVM_ED_Print)(p, entity(*number), pointer(wildcard));
                0
            }
            Action::PrintNumber(number, wildcard) => {
                (f.PRVM_ED_PrintNum)(p, *number, pointer(wildcard));
                0
            }
            Action::Write(number) => {
                (f.PRVM_ED_Write)(p, null_mut(), entity(*number));
                0
            }
            Action::WriteGlobals => {
                (f.PRVM_ED_WriteGlobals)(p, null_mut());
                0
            }
            Action::ParseGlobals(text) => {
                (f.PRVM_ED_ParseGlobals)(p, text.as_ptr());
                0
            }
            Action::Parse(definition, number, text, escapes) => {
                let (entity, key) = match number {
                    Some(number) => (entity(*number), (*p).field_definitions),
                    None => (null_mut(), (*p).global_definitions),
                };
                let key = key.add(*definition);
                (f.PRVM_ED_ParseEpair)(p, entity, key, text.as_ptr(), *escapes).into()
            }
            Action::ParseEntity(text, number, saved) => {
                let text = text.as_ptr();
                (f.PRVM_ED_ParseEdict)(p, text, entity(*number), *saved).offset_from(text) as i64
            }
            Action::Load(text) => {
                (f.PRVM_ED_LoadFromFile)(p, text.as_ptr());
                0
            }
            Action::Make => (f.PRVM_ED_Alloc)(p).offset_from((*p).entities) as i64,
            Action::Free(number) => {
                (f.PRVM_ED_Free)(p, entity(*number));
                0
            }
            Action::CanMake(number) => (f.PRVM_ED_CanAlloc)(p, entity(*number)).into(),
            Action::Clear(number) => {
                (f.PRVM_ED_ClearEdict)(p, entity(*number));
                0
            }
            Action::Prepare(number) => {
                (f.PRVM_ED_CallPrespawnFunction)(p, entity(*number));
                0
            }
            Action::Spawn(number, text) => {
                let (end, start) = match text {
                    None => (null(), null()),
                    Some((text, end)) => (text.as_ptr().add(*end), text.as_ptr()),
                };
                (f.PRVM_ED_CallSpawnFunction)(p, entity(*number), end, start).into()
            }
            Action::Finish(number) => {
                (f.PRVM_ED_CallPostspawnFunction)(p, entity(*number));
                0
            }
            Action::Origin => {
                let origin = (f.PRVM_AllocationOrigin)(p);
                let length = if origin.is_null() {
                    0
                } else {
                    CStr::from_ptr(origin).count_bytes()
                };
                line.copy_from(origin, length);
                length as i64
            }
            Action::Stop(place, text) => {
                (f.PRVM_Breakpoint)(p, *place, text.as_ptr());
                0
            }
            Action::Watch(kind, old, new, text) => {
                let (mut old, mut new) = (*old, *new);
                (f.PRVM_Watchpoint)(p, 0, text.as_ptr(), *kind, &mut old, &mut new);
                old.0
                    .iter()
                    .fold(0, |sum, v| sum * 3 + i64::from(v.to_bits()))
            }
            Action::Update => {
                (f.PRVM_UpdateBreakpoints)(p);
                0
            }
            Action::SetGlobal(place, bits) => {
                (*p).globals.add(*place).cast::<u32>().write(*bits);
                0
            }
            Action::SetField(number, place, bits) => {
                (*entity(*number))
                    .fields
                    .add(*place)
                    .cast::<u32>()
                    .write(*bits);
                0
            }
            Action::State(active) => {
                (*p).state = if *active { c"testing".as_ptr() } else { null() };
                0
            }
            Action::Settings(settings) => {
                apply(settings);
                0
            }
        };
        (*step).result = result;
    }
}

const LINE: usize = 20000;

/// Prepares a program for one of the versions.
fn begin(setup: &mut Setup, functions: &'static Functions) -> *mut Program {
    apply(&DEFAULT);
    let game = Game {
        strings: setup.strings.as_ptr().cast(),
        strings_size: setup.strings.len() as c_int,
        fields: setup.fields.as_mut_ptr(),
        field_count: setup.fields.len() as c_int,
        globals: setup.globals.as_mut_ptr(),
        global_count: setup.globals.len() as c_int,
        functions: setup.functions.as_mut_ptr(),
        function_count: setup.functions.len() as c_int,
        entity_size: setup.entity_size as c_int,
        globals_size: GLOBALS as c_int,
        entities: setup.entities,
        class_name: setup.class_name,
        prefix: setup.prefix,
        known: setup.known,
        depth: setup.depth,
        seed: setup.seed,
        leaks: setup.leaks,
        errors: setup.errors,
        world: setup.world,
        make: functions.PRVM_ED_Alloc,
        remove: functions.PRVM_ED_Free,
    };
    // SAFETY: the caller has the lock, and `setup` outlives the use of the program.
    unsafe {
        // Messages about wrong numbers of texts say what the engine is doing.
        oracle_text_settings(setup.seed % 2 == 0, false);
        let program = oracle_entity_game(setup.number, &game);
        oracle_entity_command(0, null(), null());
        // Both versions remember what to watch in a list of their own.
        let word = [c"".as_ptr(), (*program).name];
        // This one comes first, because a wrong entity is an error each time.
        (functions.PRVM_EdictWatchpoint_f)(oracle_entity_command(2, word.as_ptr(), null()));
        for command in [13, 14] {
            let command = COMMANDS[command](functions);
            command(oracle_entity_command(2, word.as_ptr(), null()));
        }
        console();
        let mut length = 0;
        oracle_written(&mut length);
        program
    }
}

/// Performs an action and describes everything that has happened.
fn run(functions: &'static Functions, program: *mut Program, action: &Action) -> String {
    let mut line = vec![0x55_u8; LINE + 8];
    let mut step = Step {
        functions,
        program,
        action,
        result: 0,
        line: line.as_mut_ptr().cast(),
    };
    let mut out = String::new();
    // SAFETY: the caller has the lock, and all of this exists until the call returns.
    let failed = unsafe {
        STEP = &raw mut step;
        oracle_catch_call(perform)
    };
    let printed = console();
    out += &without_lines(&String::from_utf8_lossy(&printed));
    let used = line
        .iter()
        .rposition(|&byte| byte != 0x55)
        .map_or(0, |last| last + 1);
    let _ = writeln!(
        out,
        "= {} {:?}",
        step.result,
        String::from_utf8_lossy(&line[..used])
    );
    // SAFETY: the functions return texts that are there until the next action.
    unsafe {
        if failed {
            let _ = writeln!(
                out,
                "left: {}",
                without_lines(&CStr::from_ptr(oracle_error()).to_string_lossy()).trim_end()
            );
        }
        let mut length = 0;
        let written = oracle_written(&mut length);
        if length > 0 {
            let written = from_raw_parts(written, length);
            let _ = writeln!(out, "written: {}", String::from_utf8_lossy(written));
        }
        oracle_print_entities(program);
    }
    out += &String::from_utf8_lossy(&console());
    out
}

/// Removes the numbers of lines in the source code from warnings about texts that are too long,
/// such as `^3PRVM_ED_ParseEdict:1500: src string unterminated or truncated to 255 bytes`. The error
/// for a wrong entity gets the text of the one in `engine.c`, which Rust uses here.
fn without_lines(text: &str) -> String {
    let text = text.replace("^3c_PRVM", "^3PRVM");
    let mut parts = text.split("^3PRVM");
    let mut out = parts.next().unwrap().to_owned();
    for part in parts {
        let (name, rest) = part.split_once(':').unwrap();
        out += "^3PRVM";
        out += name;
        out += rest.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let error = |line: &str| {
        let (start, rest) = line.split_once("PRVM_EDICT_NUM: ")?;
        let (_, number) = rest.split_once(": bad number ")?;
        let number: i32 = number.split(' ').next()?.parse().ok()?;
        Some(format!("{start}bad entity {}\n", number as u32))
    };
    let lines = out.split_inclusive('\n');
    lines
        .map(|line| error(line).unwrap_or_else(|| line.to_owned()))
        .collect()
}

/// Performs the same actions with both versions. Returns what has happened.
fn compare(setup: &Setup, actions: &[Action], what: u64) -> String {
    let [mut first, mut second] = [setup.clone(), setup.clone()];
    let program = begin(&mut first, &C);
    let expected: Vec<String> = actions.iter().map(|a| run(&C, program, a)).collect();
    let program = begin(&mut second, &RUST);
    for (index, (action, expected)) in actions.iter().zip(&expected).enumerate() {
        let result = run(&RUST, program, action);
        if result != *expected {
            let old = expected.lines().zip(result.lines()).find(|(a, b)| a != b);
            panic!("{what}, action {index}: {old:#?}\n--- C\n{expected}\n--- Rust\n{result}");
        }
    }
    expected.concat()
}

fn some_bits(rng: &mut Rng, setup: &Setup) -> u32 {
    match rng.below(8) {
        0 => 0,
        1 => rng.bits() as u32,
        2 => rng.below(30) as u32,
        3 => rng.below(setup.strings.len()) as u32,
        4 => ((rng.signed() * 1000.0) as f32).to_bits(),
        5 => (rng.below(20) as f32).to_bits(),
        6 => 0x4000_0000 + rng.below(4) as u32,
        _ => (rng.below(6) as u32).wrapping_neg(),
    }
}

fn some_value(rng: &mut Rng, setup: &Setup) -> Value {
    Value([0; 3].map(|_| f32::from_bits(some_bits(rng, setup))))
}

fn some_number(rng: &mut Rng) -> String {
    match rng.below(14) {
        0 => String::new(),
        1 => "abc".into(),
        2 => format!("{}", rng.signed() * 1e3),
        3 => format!("{:e}", rng.signed() * 1e30),
        4 => format!("{:e}", rng.signed() * 1e-40),
        5 => "0x1F".into(),
        6 => "1e400".into(),
        7 => "nan".into(),
        8 => "-inf".into(),
        9 => format!("+{}.", rng.below(100)),
        10 => format!("{}x", rng.below(100)),
        11 => ".5".into(),
        _ => format!("{}", rng.below(2000) as i64 - 1000),
    }
}

/// A text for a value of this type, or sometimes of another one.
fn some_text(rng: &mut Rng, setup: &Setup, kind: Option<u32>) -> String {
    let space = |rng: &mut Rng| ["", "", "", " ", "\t", "  "][rng.below(6)];
    let kind = match rng.below(12) {
        0 if kind != Some(4) => rng.below(8) as u32,
        _ => kind.unwrap_or(1),
    };
    match kind {
        2 => format!("{}{}{}", space(rng), some_number(rng), space(rng)),
        3 => {
            let mut text = space(rng).to_owned();
            for _ in 0..[3, 3, 3, 0, 1, 2, 4][rng.below(7)] {
                text += &some_number(rng);
                text += [" ", " ", "  ", "\t"][rng.below(4)];
            }
            text.truncate(text.trim_end().len() + rng.below(2));
            text
        }
        4 => {
            let limit = setup.entities[2] as usize;
            let number = match rng.below(24) {
                0 => -1 - rng.below(4) as i64,
                1 => limit as i64 - 1,
                2 => rng.below(limit) as i64,
                _ => rng.below(14) as i64,
            };
            format!(
                "{}{number}{}",
                space(rng),
                ["", "", "x", " 7"][rng.below(4)]
            )
        }
        5 => {
            let dot = if rng.below(12) == 0 { "" } else { "." };
            let field = &setup.fields[rng.below(setup.fields.len())];
            let other = rng.below(12) == 0;
            format!(
                "{dot}{}",
                if other {
                    "missing"
                } else {
                    setup.name(field.name)
                }
            )
        }
        6 => match rng.below(12) {
            0 => "missing".into(),
            _ => setup
                .name(setup.functions[rng.below(setup.functions.len())].name)
                .into(),
        },
        _ => {
            let mut text = String::new();
            for _ in 0..rng.below(5) {
                text += [
                    "some words",
                    "\\n",
                    "\\r",
                    "\\\\",
                    "\\",
                    "\\\"",
                    "// no comment",
                    "{",
                    "}",
                    "\n",
                    "/* no */",
                    "caf\u{e9}",
                    "\\x",
                    "%s%n",
                    "'",
                    "\t",
                    "\r",
                    "_",
                ][rng.below(18)];
            }
            if rng.below(60) == 0 {
                text += &"many ".repeat([60, 1000, 3276, 3277, 3300][rng.below(5)]);
            }
            text
        }
    }
}

/// The name of something that the list has, or of nothing.
fn some_name(rng: &mut Rng, setup: &Setup, list: &[Definition]) -> String {
    match rng.below(16) {
        0 => "missing".into(),
        1 => String::new(),
        2 => "l".repeat(300),
        3 => "_comment".into(),
        _ => setup.name(list[rng.below(list.len())].name).into(),
    }
}

/// The name of a field as the engine reads it from a map.
fn read_name(name: &str) -> &str {
    match name {
        "angle" => "angles",
        "light" => "light_lev",
        name => name.get(..255).unwrap_or(name).trim_end_matches(' '),
    }
}

fn quoted(text: &str, rng: &mut Rng) -> String {
    let word = !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if word && rng.below(10) == 0 {
        return format!("{text} ");
    }
    // Otherwise the rest of the text would be something else.
    let text = text.replace("\\\"", "").replace('"', "");
    let odd = text.len() - text.trim_end_matches('\\').len();
    let end = if odd % 2 == 1 { "\\" } else { "" };
    format!("\"{text}{end}\"")
}

/// Lines with names and values, and sometimes with mistakes.
fn some_pairs(rng: &mut Rng, setup: &Setup, fields: bool, count: usize) -> String {
    let list = if fields {
        &setup.fields
    } else {
        &setup.globals
    };
    let mut text = String::new();
    for _ in 0..count {
        let mut name = match rng.below(14) {
            0 if fields => "angle".into(),
            1 if fields => "light".into(),
            2 | 3 if fields => "classname".into(),
            _ => some_name(rng, setup, list),
        };
        if fields && rng.below(12) == 0 {
            name += [" ", "   "][rng.below(2)];
        }
        let kind = Setup::kind(list, setup, read_name(&name).as_bytes());
        let value = match name.as_str() {
            "classname" if kind == Some(1) => CLASSES[rng.below(CLASSES.len())].to_owned(),
            "angle" if kind != Some(4) => some_number(rng),
            _ => some_text(rng, setup, kind),
        };
        text += &quoted(&name, rng);
        text += [" ", " ", "\t", "\n"][rng.below(4)];
        match rng.below(500) {
            0 => return text,
            1 => text += "}",
            _ => text += &quoted(&value, rng),
        }
        text += [
            "\n",
            "\n",
            "\n",
            "\r\n",
            " ",
            " // a comment\n",
            " /* one\nmore */ ",
        ][rng.below(7)];
    }
    text
}

/// The entities of a map, with a space at the start.
fn some_map(rng: &mut Rng, setup: &Setup) -> String {
    let mut text = String::new();
    for _ in 0..rng.below(8) {
        text += "{\n";
        if rng.below(8) > 0 {
            let class = CLASSES[rng.below(CLASSES.len())];
            let _ = writeln!(text, "\"classname\" \"{class}\"");
        }
        let count = rng.below(7);
        text += &some_pairs(rng, setup, true, count);
        match rng.below(80) {
            0 => return text,
            1 => text += "} word\n",
            _ => text += "}\n",
        }
    }
    text
}

fn some_entity(rng: &mut Rng, setup: &Setup) -> usize {
    rng.below(setup.entities[1] as usize)
}

fn some_action(rng: &mut Rng, setup: &Setup) -> Action {
    let wildcard = |rng: &mut Rng, setup: &Setup| match rng.below(4) {
        0 => {
            let texts = ["*", "o*", "*_x", "?", "class*", "none"];
            Some(c_text(texts[rng.below(6)]))
        }
        1 => Some(c_text(some_name(rng, setup, &setup.fields))),
        _ => None,
    };
    let entity = some_entity(rng, setup);
    match rng.below(64) {
        0 => Action::FindField(c_text(some_name(rng, setup, &setup.fields))),
        1 => Action::FindGlobal(c_text(some_name(rng, setup, &setup.globals))),
        2 => {
            let names = FUNCTION_NAMES[rng.below(FUNCTION_NAMES.len())];
            Action::FindFunction(c_text(names))
        }
        3 => {
            let names = ["server", "client", "menu", "", "SERVER", "prog"];
            Action::FindProgram(c_text(names[rng.below(6)]), rng.below(2) == 0)
        }
        4 => Action::FieldAt(rng.below(setup.entity_size + 2) as u32),
        5..=8 => {
            let kind = rng.below(11) as u32 | if rng.below(4) == 0 { SAVED } else { 0 };
            let length = [128, 16384, 16384, 1, 2, 5, 12][rng.below(7)];
            Action::Value(kind, some_value(rng, setup), length)
        }
        9 | 10 => {
            let place = rng.below(GLOBALS) as c_int;
            Action::GlobalText(place, [128, 128, 20, 1000][rng.below(4)], rng.below(3) > 0)
        }
        11 | 12 => Action::Print(entity, wildcard(rng, setup)),
        13 => {
            let number = rng.below(entity + 3) as c_int - 1;
            Action::PrintNumber(number, wildcard(rng, setup))
        }
        14 | 15 => Action::Write(entity),
        16 => Action::WriteGlobals,
        17 | 18 => {
            let count = rng.below(6);
            let mut text = some_pairs(rng, setup, false, count);
            if rng.below(10) > 0 {
                text += "}";
            }
            Action::ParseGlobals(c_text(text))
        }
        19..=22 => {
            let fields = rng.below(3) > 0;
            let list = if fields {
                &setup.fields
            } else {
                &setup.globals
            };
            let number = rng.below(list.len());
            let text = some_text(rng, setup, Some(list[number].kind & !SAVED));
            Action::Parse(
                number,
                fields.then_some(entity),
                c_text(text),
                rng.below(2) == 0,
            )
        }
        23 | 24 => {
            let count = rng.below(7);
            let mut text = some_pairs(rng, setup, true, count);
            if rng.below(10) > 0 {
                text += "} rest";
            }
            Action::ParseEntity(c_text(text), entity, rng.below(2) == 0)
        }
        25..=27 => Action::Load(c_text(some_map(rng, setup))),
        28..=30 => Action::Make,
        31..=33 => Action::Free(entity),
        34 => Action::CanMake(entity),
        35 => Action::Clear(entity),
        36 => Action::Prepare(entity),
        37 | 38 => {
            let text = (rng.below(3) > 0).then(|| {
                let text = c_text(some_pairs(rng, setup, true, 2));
                let end = rng.below(text.count_bytes() + 1);
                (text, end)
            });
            Action::Spawn(entity, text)
        }
        39 => Action::Finish(entity),
        40 => Action::Origin,
        41 => {
            let text = "x".repeat([5, 2000][rng.below(2)]);
            Action::Stop(rng.below(2) as c_int, c_text(text))
        }
        42 | 43 => {
            let old = some_value(rng, setup);
            let new = if rng.below(4) == 0 {
                old
            } else {
                some_value(rng, setup)
            };
            let text = "watched".repeat([1, 200][rng.below(2)]);
            let kind = rng.below(9) as u32 | if rng.below(4) == 0 { SAVED } else { 0 };
            Action::Watch(kind, old, new, c_text(text))
        }
        44 => Action::Update,
        45..=47 => Action::SetGlobal(20 + rng.below(GLOBALS - 20), some_bits(rng, setup)),
        48..=50 => {
            let place = rng.below(setup.entity_size);
            Action::SetField(entity, place, some_bits(rng, setup))
        }
        51 => Action::State(rng.below(2) == 0),
        52 | 53 => Action::Settings(Settings {
            real: [1.1, 2.0, 2.9, 3.4, 10.0, 10.2, 10.6, 12.0][rng.below(8)],
            time: rng.below(100) as f64 / 7.0,
            developer: rng.below(3) as c_int,
            parsing: rng.below(2) as c_int,
            dump: rng.below(5) == 0,
            startup: [0.0, 1.0, 2.0][rng.below(3)],
            never: rng.below(2) == 0,
            noescapes: [
                c"",
                c"wad message",
                c"target netname",
                c"\"message\" target",
            ][rng.below(4)],
        }),
        _ => some_command(rng, setup, entity),
    }
}

fn some_command(rng: &mut Rng, setup: &Setup, entity: usize) -> Action {
    let command = rng.below(16);
    let programs = ["server", "client", "menu", "", "engine"];
    let program = match rng.below(16) {
        0 => programs[rng.below(5)],
        _ => programs[setup.number as usize],
    };
    let number = match rng.below(20) {
        0 => -1,
        1 => setup.entities[2],
        _ => entity as c_int,
    }
    .to_string();
    let mut words = vec!["command".to_owned(), program.to_owned()];
    let field = some_name(rng, setup, &setup.fields);
    let global = some_name(rng, setup, &setup.globals);
    let field_kind = Setup::kind(&setup.fields, setup, field.as_bytes());
    let global_kind = Setup::kind(&setup.globals, setup, global.as_bytes());
    let mut args = None;
    let setting = ["r_one", "r_two", "", "3x", "r_one", "fixed"][rng.below(6)].to_owned();
    match command {
        0 => words.push(field),
        1 => words.extend([number, field]),
        3..=5 => {
            args = (rng.below(5) > 0).then(|| c_text(some_text(rng, setup, Some(1))));
        }
        6 => words.extend([number, field, setting]),
        7 => words.extend([global, setting]),
        8 => words.extend([number, field, some_text(rng, setup, field_kind)]),
        10 => words.push(["*", "v*", "world"][rng.below(3)].into()),
        11 | 14 => words.push(global),
        12 => words.extend([global, some_text(rng, setup, global_kind)]),
        13 => words.push(match rng.below(4) {
            0 => rng.below(40).to_string(),
            1 => "missing".into(),
            _ => setup
                .name(setup.functions[rng.below(setup.functions.len())].name)
                .into(),
        }),
        15 => words.extend([number, field]),
        _ => {}
    }
    match rng.below(10) {
        0 => words.push("more".into()),
        1 => words.truncate(rng.below(words.len() + 1)),
        2 | 3 if [1, 6, 7].contains(&command) => words.truncate(words.len() - 1),
        _ => {}
    }
    Action::Command(command, words.into_iter().map(c_text).collect(), args)
}

/// How often one of the texts must be there, so that the test is worth something.
fn expect(counts: &[(&str, usize)], outputs: &str) {
    let mut missing = String::new();
    for &(text, count) in counts {
        let found = outputs.matches(text).count();
        if found < count {
            let _ = writeln!(missing, "{text:?} only {found} times instead of {count}");
        }
    }
    assert!(missing.is_empty(), "{missing}");
}

#[test]
fn random_programs_match() {
    let _guard = lock();
    let mut outputs = String::new();
    for seed in 0..1800 {
        let mut rng = Rng(seed);
        let setup = Setup::random(&mut rng);
        let count = 40;
        let actions: Vec<Action> = (0..count).map(|_| some_action(&mut rng, &setup)).collect();
        outputs += &compare(&setup, &actions, seed);
    }
    expect(MESSAGES, &outputs);
}

const MESSAGES: &[(&str, usize)] = &[
    ("unknown program name", 50),
    ("program is not loaded", 50),
    ("no free edicts", 15),
    ("space for ", 50),
    (" FREE\n", 50),
    ("EDICT ", 50),
    ("(invalid!)", 50),
    ("bad type ", 50),
    ("bad function ", 50),
    ("GLOBAL5", 50),
    ("(='", 15),
    ("...", 50),
    ("PRVM_ED_Write: at entity", 50),
    ("PRVM_ED_WriteGlobals: at global", 50),
    ("prvm_edicts <", 50),
    ("prvm_edict <", 50),
    ("Bad edict number", 50),
    ("prvm_count <", 50),
    ("count server", 50),
    ("left: PRVM_ED_ParseGlobals: EOF without", 50),
    ("left: PRVM_ED_ParseGlobals: closing brace", 50),
    ("left: PRVM_ED_ParseGlobals: parse error", 50),
    ("is not a global on", 50),
    ("Key: ", 50),
    ("PRVM_ED_ParseEpair: Bogus field name", 50),
    ("Can't find field", 50),
    ("Can't find function", 50),
    ("Unknown key->type", 50),
    ("sv_cmd text...", 10),
    ("menu_cmd text", 10),
    ("do not support GameCommand", 50),
    ("QC function GameCommand is missing", 50),
    ("prvm_edictget <", 50),
    ("not found !", 50),
    ("prvm_globalget <", 50),
    ("No global '", 50),
    ("prvm_edictset <", 50),
    ("not found!\n", 50),
    ("left: PRVM_ED_ParseEdict: EOF without", 50),
    ("left: PRVM_ED_ParseEdict: closing brace", 50),
    ("left: PRVM_ED_ParseEdict: parse error", 50),
    ("is not a field", 50),
    ("No classname for:", 50),
    ("No spawn function for:", 50),
    ("SV_OnEntityNoSpawnFunction is missing", 50),
    ("SV_OnEntityPostSpawnFunction is missing", 50),
    ("SV_OnEntityPreSpawnFunction is missing", 50),
    ("link ", 50),
    ("when expecting {", 40),
    ("new entities parsed", 50),
    ("prvm_fields <", 50),
    ("entity fields (", 50),
    ("prvm_globals <", 50),
    ("global variables, ", 50),
    ("prvm_global <", 50),
    ("prvm_globalset <", 50),
    ("PRVM_Breakpoint: ", 50),
    ("Saving game to breakpoint", 50),
    ("to break on!", 50),
    ("breakpoint is at statement", 50),
    ("to watch!", 50),
    ("global watchpoint is at", 50),
    ("edict field watchpoint is at", 50),
    ("prvm_breakpoint <", 50),
    ("prvm_globalwatchpoint <", 50),
    ("prvm_edictwatchpoint <", 50),
    ("truncated", 50),
    ("left: the program has failed", 50),
    ("left: ", 50),
    ("setting r_one", 50),
    ("setting r_two", 50),
    ("read-only", 50),
    ("\\n", 50),
    ("text 9", 50),
    ("(server) ", 50),
    ("wants ", 50),
    ("(PRVM_ED_Write, ent=", 8),
    ("(PRVM_ED_WriteGlobals, name=", 8),
];

/// Which free entities can be used again, at all kinds of times.
#[test]
fn reuse_matches() {
    let _guard = lock();
    let mut rng = Rng(1);
    let times = [
        0.0, 1.0, 1.05, 1.2, 1.5, 1.6, 2.0, 2.1, 2.6, 2.99, 3.0, 3.01, 3.2, 3.5, 3.6, 10.0,
    ];
    let mut outputs = String::new();
    for round in 0..3000 {
        let setup = Setup {
            entities: [4, 6, 8, 1],
            ..Setup::random(&mut rng)
        };
        let mut actions = Vec::new();
        let settings = |rng: &mut Rng, real: f64| {
            let startup = [0.0, 0.5, 1.0, 2.0][rng.below(4)];
            Action::Settings(Settings {
                real,
                startup,
                never: rng.below(2) == 0,
                ..DEFAULT
            })
        };
        for _ in 0..4 {
            let mut chosen = [0; 3].map(|_| times[rng.below(times.len())]);
            if rng.below(3) > 0 {
                chosen.sort_by(f64::total_cmp);
            }
            if rng.below(4) == 0 {
                let time = chosen[rng.below(3)];
                actions.push(settings(&mut rng, time));
                // It remembers when it was called.
                actions.push(Action::Load(c_text(["", "word"][rng.below(2)])));
            }
            actions.push(settings(&mut rng, chosen[0]));
            actions.push(Action::Free(2 + rng.below(2)));
            actions.push(settings(&mut rng, chosen[1]));
            actions.push(Action::CanMake(2));
            actions.push(Action::CanMake(3));
            actions.push(Action::Make);
            actions.push(settings(&mut rng, chosen[2]));
            actions.push(Action::Make);
        }
        outputs += &compare(&setup, &actions, round);
    }
    // An old one, the first one after the others, and no space.
    expect(
        &[
            ("= 3 ", 1000),
            ("= 4 ", 1000),
            ("left: ", 1000),
            ("= 1 ", 1000),
        ],
        &outputs,
    );
}

/// Lists that are longer than the buffer for them.
#[test]
fn many_fields_match() {
    let _guard = lock();
    let mut outputs = String::new();
    for seed in 0..20 {
        let mut rng = Rng(seed);
        let mut setup = Setup::random(&mut rng);
        for index in 0..300 + rng.below(900) {
            let length = [3, 10, 20, 24, 25, 26, 100, 250, 252, 253, 300][rng.below(11)];
            let name = format!("{index}_{}", "z".repeat(length));
            let name = setup.text(&name[..name.len() - rng.below(2)]);
            let kind = [1, 2, 2, 2, 3, 4, 5, 6][rng.below(8)];
            let place = setup.entity_size as u32;
            setup.entity_size += size(kind);
            setup.fields.push(Definition { kind, place, name });
        }
        setup.entities = [4, 5, 5, 1];
        let words = |list: &[&str]| -> Vec<CString> { list.iter().map(|&w| c_text(w)).collect() };
        let program = ["server", "client", "menu"][setup.number as usize];
        let mut actions = Vec::new();
        for _ in 0..3000 {
            let place = rng.below(setup.entity_size);
            actions.push(Action::SetField(
                rng.below(4),
                place,
                some_bits(&mut rng, &setup),
            ));
        }
        let changes = actions.len();
        actions.push(Action::Command(9, words(&["prvm_fields", program]), None));
        actions.push(Action::Command(0, words(&["prvm_edicts", program]), None));
        actions.push(Action::Command(
            0,
            words(&["prvm_edicts", program, "*z"]),
            None,
        ));
        actions.push(Action::Command(
            1,
            words(&["prvm_edict", program, "2"]),
            None,
        ));
        actions.push(Action::Write(1));
        // What each change does is known already, and printing it takes long.
        let [mut first, mut second] = [setup.clone(), setup.clone()];
        let mut results = [Vec::new(), Vec::new()];
        for (result, (setup, functions)) in results
            .iter_mut()
            .zip([(&mut first, &C), (&mut second, &RUST)])
        {
            let program = begin(setup, functions);
            for action in &actions[..changes] {
                if let Action::SetField(entity, place, bits) = action {
                    // SAFETY: the program has this entity and field.
                    unsafe {
                        let entity = (*program).entities.add(*entity);
                        (*entity).fields.add(*place).cast::<u32>().write(*bits);
                    }
                }
            }
            result.extend(
                actions[changes..]
                    .iter()
                    .map(|a| run(functions, program, a)),
            );
        }
        assert!(results[0] == results[1], "{seed}");
        outputs += &results[0].concat();
    }
    expect(
        &[
            ("float    ", 1000),
            ("vector   ", 500),
            ("...", 1000),
            ("EDICT ", 100),
        ],
        &outputs,
    );
}

#[test]
fn layout_matches() {
    macro_rules! places {
        ($($field:ident)*) => { vec![$(offset_of!(Program, $field)),*] };
    }
    let mut layout = places!(
        load_time field_definitions global_definitions global_definition_count
        field_definition_count entity_count entity_limit reserved_entities loads_into_world
        tests_leaks prepare_entity free_entity count_entities wants_entity
    );
    let known = [
        Known::GameCommand,
        Known::NoSpawnFunction,
        Known::PostSpawnFunction,
        Known::PreSpawnFunction,
    ];
    layout.extend(known.map(|k| offset_of!(Program, function_places) + k as usize * 4));
    let globals = [Global::RequireSpawnPrefix, Global::Current, Global::Time];
    layout.extend(globals.map(|g| offset_of!(Program, global_places) + g as usize * 4));
    layout.push(offset_of!(Program, fields) + Field::ClassName as usize * 4);
    layout.extend([size_of::<Definition>(), offset_of!(Definition, place)]);
    layout.extend([offset_of!(Definition, name), size_of::<Entity>()]);
    layout.extend([offset_of!(Entity, free_time), offset_of!(Entity, private)]);
    layout.extend([offset_of!(Entity, fields), offset_of!(Private, origin)]);
    let mut expected = [0; 64];
    // SAFETY: there is space for all of them.
    let count = unsafe { oracle_definition_layout(expected.as_mut_ptr()) };
    assert_eq!(layout, expected[..count]);
}

/// Maps with odd spaces, names, numbers and long texts, also read as entities of saved games.
#[test]
fn odd_maps_match() {
    let _lock = lock();
    let mut rng = Rng(4242);
    let mut all = String::new();
    let long = "k".repeat(300);
    let big = "v".repeat(16500);
    for what in 0..1500 {
        let mut setup = Setup::random(&mut rng);
        setup.errors = false;
        let limit = setup.entities[2];
        let mut keys: Vec<String> = [
            "angle",
            "angle ",
            "angles",
            "light",
            "light ",
            "_x",
            "",
            "   ",
            "classname",
            "classname  ",
            "origin",
            "origin_x",
            "enemy",
            "owner",
            "think",
            "wad",
            "message",
            "target",
            "health",
            "size",
            "a",
            "movedir",
            "_",
        ]
        .iter()
        .map(|x| x.to_string())
        .collect();
        keys.push(long.clone());
        keys.push(format!("{}   ", &long[..254]));
        keys.push(format!("health{}", " ".repeat(300)));
        for f in &setup.fields {
            keys.push(setup.name(f.name).to_owned());
        }
        let mut text = String::new();
        for _ in 0..1 + rng.below(6) {
            text += ["{\n", "{", "// c\n{ ", "\r\n{\r\n", "/* x */ {"][rng.below(5)];
            for _ in 0..rng.below(7) {
                let key = keys[rng.below(keys.len())].clone();
                let kind = Setup::kind(&setup.fields, &setup, key.trim_end().as_bytes());
                let value = match kind {
                    Some(4) => [
                        format!("{}", rng.below(limit as usize)),
                        " 1".into(),
                        "+2x".into(),
                        "".into(),
                        "x".into(),
                        "\n3".into(),
                        "0x5".into(),
                    ][rng.below(7)]
                    .clone(),
                    Some(5) => format!(
                        ".{}",
                        ["classname", "health", "origin", "", "a"][rng.below(5)]
                    ),
                    Some(6) => ["worldspawn", "", "SUB_Null", "monster"][rng.below(4)].to_owned(),
                    Some(0) | Some(7) if rng.below(10) != 0 => continue,
                    _ => [
                        "1 2 3",
                        "",
                        " ",
                        "1 2",
                        "'1 2 3'",
                        "0x10 1e40 nan",
                        "-0",
                        "1,2,3",
                        "\t4\r\n5\x0b6 7",
                        "a\\nb\\\\c\\",
                        "\\\"q\\\"",
                        "monster",
                        "light",
                        "func_wall",
                        "gfx/a.wad;c:\\new\\r.wad",
                        "{x",
                        "ä\u{ff}\u{1}",
                        "0.23456789012345678901234567890123456",
                        &big,
                        "1e-46 3.4028236e38 -1e39",
                        "16777217 .1 5.",
                    ][rng.below(21)]
                    .to_owned(),
                };
                if rng.below(8) == 0 && !key.contains(' ') && !key.is_empty() && !value.is_empty() {
                    text += &format!("{key} \"{value}\"\n");
                } else {
                    text += &format!(
                        "\"{key}\" \"{value}\"{}",
                        ["\n", "\r\n", " ", "", " // z\n"][rng.below(5)]
                    );
                }
            }
            text += ["}\n", "}", "\"}\"\n"][rng.below(3)];
        }
        let mut settings = DEFAULT;
        settings.developer = rng.below(2) as c_int;
        settings.parsing = c_int::from(rng.below(4) == 0);
        settings.noescapes = [
            c"",
            c"wad",
            c"wad message",
            c"\"angles\" light_lev",
            c"classname,wad  ",
        ][rng.below(5)];
        let mut actions = vec![
            Action::Settings(settings),
            Action::Load(c_text(text.clone())),
        ];
        for i in 0..setup.entities[0] {
            actions.push(Action::Write(i as usize));
            actions.push(Action::PrintNumber(i, None));
        }
        actions.push(Action::ParseEntity(
            c_text(text.trim_start_matches(|c| c != '{').get(1..).unwrap_or("")),
            0,
            true,
        ));
        if setup.globals.iter().all(|g| g.kind & !SAVED != 4) {
            actions.push(Action::ParseGlobals(c_text(
                text.trim_start_matches(|c| c != '{').get(1..).unwrap_or(""),
            )));
        }
        actions.push(Action::WriteGlobals);
        actions.push(Action::Write(0));
        actions.push(Action::Make);
        all += &compare(&setup, &actions, what);
    }
    expect(
        &[
            ("No spawn function", 50),
            ("new entities parsed", 200),
            ("is not a field", 100),
        ],
        &all,
    );
}

/// The last entity that there is space for, and the error after it.
#[test]
fn full_programs_match() {
    let _guard = lock();
    let mut rng = Rng(3);
    let mut outputs = String::new();
    for limit in 6..14 {
        let setup = Setup {
            entities: [4, 6, limit, 1],
            ..Setup::random(&mut rng)
        };
        let actions: Vec<_> = (0..limit).map(|_| Action::Make).collect();
        outputs += &compare(&setup, &actions, limit as u64);
    }
    expect(&[("no free edicts", 8)], &outputs);
}
