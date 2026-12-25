//! The functions of `prvm_edict.c` that load QuakeC programs, and find what they have forgotten,
//! against their Rust replacement.

use std::ffi::{CStr, CString, c_int, c_uint, c_void};
use std::fmt::Write as _;
use std::ptr::{null, null_mut};
use std::slice::from_raw_parts;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use dp_ffi::cvar::Cvar_Get;
use dp_ffi::prvm_edict::*;
use dp_oracle::cvar::oracle_setting_command;
use dp_oracle::files::{oracle_set_arguments, with_files};
use dp_oracle::prvm_edict_entities::{
    c_PRVM_Breakpoint_f, c_PRVM_EdictWatchpoint_f, c_PRVM_GlobalWatchpoint_f,
};
use dp_oracle::prvm_edict_loader::*;
use dp_oracle::prvm_edict_strings::oracle_error;
use dp_oracle::scripts::*;
use dp_oracle::sv_save::oracle_written;
use dp_oracle::{Rng, console};

/// The programs and settings are the same for all threads, so only one test runs at a time.
fn lock() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let lock = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    // The values that all settings have at first.
    static DEFAULTS: OnceLock<[String; 2]> = OnceLock::new();
    let [c, rust] = DEFAULTS.get_or_init(|| {
        [0, 1].map(|version| {
            // SAFETY: nothing else uses them now.
            unsafe { oracle_print_machine_settings(version) };
            String::from_utf8(console()).unwrap()
        })
    });
    assert_eq!(c, rust);
    for (name, value) in [
        ("prvm_language", c""),
        ("prvm_leaktest", c"0"),
        ("prvm_leaktest_follow_targetname", c"0"),
        ("prvm_leaktest_ignore_classnames", c""),
        ("prvm_garbagecollection_enable", c"1"),
        ("prvm_garbagecollection_notify", c"0"),
        ("prvm_garbagecollection_scan_limit", c"50000"),
        ("prvm_garbagecollection_strings", c"1"),
    ] {
        // SAFETY: nothing else uses them now.
        unsafe { set(name, value) };
    }
    lock
}

/// What the last error said.
fn last_error() -> String {
    // SAFETY: a string that stays until the next error.
    let text = unsafe { CStr::from_ptr(oracle_error()) };
    text.to_string_lossy().into_owned()
}

/// What to do with a program.
#[derive(Clone, Default)]
struct Case {
    file: Vec<u8>,
    /// Whether the engine has it in memory already.
    in_memory: bool,
    options: Options,
    /// Other files.
    files: Vec<(CString, Vec<u8>)>,
    /// Settings that exist already.
    settings: Vec<(CString, CString, c_uint)>,
    /// What the function that checks the program does.
    flag: c_int,
    is_refused: bool,
    /// How often it gets more entities.
    growth: usize,
    /// How it is filled, if at all, and for how many frames unused texts are searched.
    fill: Option<(c_uint, bool)>,
    frames: usize,
    frame_time: f32,
    /// The function and the global variable, and the number and the field of an entity, that the
    /// user watches, or nothing.
    watched: [CString; 4],
    /// Whether the memory is different, because the translations are.
    has_translations: bool,
}

impl Case {
    fn new(script: &Script) -> Self {
        Self {
            file: script.file(None),
            frame_time: 0.05,
            ..Self::default()
        }
    }

    /// Does everything, and tells what happened.
    fn run(&self, version: Version) -> String {
        let mut out = String::new();
        let mut files: Vec<_> = (self.files.iter())
            .map(|(name, data)| (name.as_c_str(), Some(data.as_slice())))
            .collect();
        if !self.in_memory {
            files.push((&self.options.name, Some(&self.file)));
        }
        with_files(&files, || {
            // SAFETY: only the holder of the lock uses the programs.
            unsafe { self.run_with_files(version, &mut out) }
        });
        // C code has the first message where Rust uses a function of `engine.c` with the second.
        let missing = ["error PRVM_EDICT_NUM: ", "error bad entity "];
        let mut lines = Vec::new();
        for line in out.lines() {
            let line = line.replace("c_PRVM_", "PRVM_");
            if missing.iter().any(|x| line.starts_with(x)) {
                lines.push("error, missing entity".to_owned());
            } else if let Some(place) = line.find("Invalid fieldoffset at") {
                lines.push(line[..place].to_owned() + "Invalid fieldoffset");
            } else if !(self.has_translations && line.starts_with("free ")) {
                lines.push(line);
            }
        }
        lines.join("\n")
    }

    unsafe fn run_with_files(&self, version: Version, out: &mut String) {
        let number = version as c_int;
        let program = version.program(self.options.number);
        let tell = |out: &mut String, title: &str| {
            writeln!(out, "[{title}]\n{}", String::from_utf8_lossy(&console())).unwrap();
        };
        // SAFETY: the caller guarantees that only one thread is here.
        unsafe {
            oracle_loader_start(12.5, self.frame_time);
            oracle_loader_check(self.flag, self.is_refused);
            let settings = oracle_loader_settings(number);
            for (name, value, flags) in &self.settings {
                Cvar_Get(settings, name.as_ptr(), value.as_ptr(), *flags, null());
            }
            watch(version, self.options.number, &self.watched);
            tell(out, "settings");
            let mut length = 0;
            oracle_written(&mut length);

            let has_failed = version.load(&self.options, self.in_memory.then_some(&self.file));
            tell(out, "load");
            if has_failed {
                writeln!(out, "error {}", last_error()).unwrap();
            }
            let mut bytes = 0;
            let blocks = oracle_program_memory(number, &mut bytes, false);
            if !self.has_translations {
                writeln!(out, "{blocks} blocks, {bytes} bytes").unwrap();
            }
            // What else there is after an error doesn't matter.
            if !has_failed {
                oracle_print_program(program);
            }
            oracle_print_loader_settings(number);
            tell(out, "program");
            let written = oracle_written(&mut length);
            if length != 0 {
                let written = from_raw_parts(written, length);
                writeln!(out, "written: {:?}", String::from_utf8_lossy(written)).unwrap();
            }

            if !has_failed {
                for _ in 0..self.growth {
                    match version {
                        Version::C => c_PRVM_MEM_IncreaseEdicts(program),
                        Version::Rust => PRVM_MEM_IncreaseEdicts(program),
                    }
                }
                if let Some((seed, is_wild)) = self.fill {
                    oracle_fill_program(program, seed, is_wild);
                    oracle_print_program(program);
                    tell(out, "filled");
                    for _ in 0..self.frames {
                        version.clean(program);
                        oracle_print_program(program);
                        tell(out, "cleaned");
                    }
                }
                if version.reset(program) {
                    writeln!(out, "error {}", last_error()).unwrap();
                }
                oracle_print_program(program);
                tell(out, "reset");
            }
            oracle_program_memory(number, &mut bytes, true);
            program.write_bytes(0, 1);
        }
    }

    /// Compares both versions, and returns what C did.
    fn compare(&self) -> String {
        let [c, rust] = [Version::C, Version::Rust].map(|version| self.run(version));
        if c != rust {
            let differs = |(c, rust): &(&str, &str)| c != rust;
            let first = c.lines().zip(rust.lines()).find(differs);
            let place = c
                .lines()
                .zip(rust.lines())
                .take_while(|x| !differs(x))
                .count();
            let before = c.lines().take(place).collect::<Vec<_>>();
            let before = before[before.len().saturating_sub(12)..].join("\n");
            panic!("line {place}: {first:?}, after\n{before}");
        }
        c
    }

    fn with_settings(mut self, settings: &[(&str, &str, c_uint)]) -> Self {
        let text = |x: &str| CString::new(x).unwrap();
        let settings = settings.iter().map(|x| (text(x.0), text(x.1), x.2));
        self.settings.extend(settings);
        self
    }

    fn with_file(mut self, name: &str, data: impl Into<Vec<u8>>) -> Self {
        self.files.push((CString::new(name).unwrap(), data.into()));
        self
    }
}

/// A function for a command of the console.
type Command = unsafe extern "C" fn(*mut c_void);

/// Runs the commands that tell a version what to watch. It remembers that until the next time, but
/// it is only looked for when a program is loaded.
///
/// # Safety
///
/// Only one thread may do this at a time.
unsafe fn watch(version: Version, program: usize, watched: &[CString; 4]) {
    let program = [c"server", c"client", c"menu"][program];
    let [function, global, entity, field] = watched.each_ref().map(|x| x.as_c_str());
    let commands: [Command; 3] = match version {
        Version::C => [
            c_PRVM_Breakpoint_f,
            c_PRVM_GlobalWatchpoint_f,
            c_PRVM_EdictWatchpoint_f,
        ],
        Version::Rust => [
            PRVM_Breakpoint_f,
            PRVM_GlobalWatchpoint_f,
            PRVM_EdictWatchpoint_f,
        ],
    };
    let words: [&[&CStr]; 3] = [&[function], &[global], &[entity, field]];
    for (command, words) in commands.into_iter().zip(words) {
        let mut list = vec![c"command".as_ptr(), program.as_ptr()];
        list.extend(words.iter().map(|x| x.as_ptr()));
        // SAFETY: the caller guarantees this, and the words are strings.
        unsafe {
            command(oracle_setting_command(
                null_mut(),
                0,
                list.len() as c_int,
                list.as_ptr(),
            ));
        }
    }
}

/// Checks that something was printed, so that a test really does what it says.
#[track_caller]
fn expect(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part:?} is missing in\n{text}");
    }
}

const FORMATS: [Format; 3] = [Format::Usual, Format::Short, Format::Long];

/// All names that the engine knows, as `prvm_offsets.h` has them: fields, global variables and
/// functions.
fn known_names() -> [Vec<(u32, &'static str)>; 3] {
    let mut names = [Vec::new(), Vec::new(), Vec::new()];
    for line in include_str!("../../../prvm_offsets.h").lines() {
        let Some(line) = line.strip_prefix("PRVM_DECLARE_") else {
            continue;
        };
        let (what, name) = line
            .trim_end()
            .trim_end_matches(')')
            .split_once('(')
            .unwrap();
        let (list, kind) = match what {
            "field" => (0, 0),
            "global" => (1, 0),
            "function" => (2, 0),
            _ => {
                let kinds = [
                    ("string", STRING),
                    ("float", FLOAT),
                    ("vector", VECTOR),
                    ("edict", ENTITY),
                    ("function", FUNCTION),
                ];
                let kind = kinds.iter().find(|x| what.ends_with(x.0)).unwrap().1;
                let list = usize::from(!what.contains("field"));
                (list, kind)
            }
        };
        names[list].push((kind, name));
    }
    names
}

/// A program with random names and statements that nothing is wrong with.
fn random_script(rng: &mut Rng, format: Format) -> Script {
    const NAMES: [&str; 24] = [
        "self",
        "other",
        "world",
        "time",
        "main",
        "health",
        "origin",
        "classname",
        "target",
        "targetname",
        "solid",
        "modelindex",
        "effects",
        "nextthink",
        "think",
        "takedamage",
        "entnum",
        "enemy",
        "owner",
        "message",
        "netname",
        "noise",
        "",
        "strange name",
    ];
    let mut script = Script::new(format);
    script.checksum = rng.bits() as i32;
    let texts: Vec<_> = (0..12).map(|i| script.text(&format!("text {i}"))).collect();
    let name = |rng: &mut Rng, i: usize| match rng.below(3) {
        0 => format!("name{i}"),
        1 => NAMES[rng.below(24)].to_owned(),
        _ => format!(
            "autocvar_{}",
            ["speed", "size", "name", "color", "x", "color_x", "other_z"][rng.below(7)]
        ),
    };
    for i in 0..4 + rng.below(40) {
        let kind = rng.below(8) as u32;
        let name = name(rng, i);
        let values = [0; 3].map(|_| match kind {
            STRING => texts[rng.below(12)],
            ENTITY | FUNCTION => 0,
            _ => [
                0.0,
                1.0,
                -7.0,
                0.1,
                1.0e9,
                123_456.79,
                -0.000_12,
                rng.signed() as f32,
            ][rng.below(8)]
            .to_bits() as i32,
        });
        let kind_and_flag = kind | if rng.below(2) == 0 { SAVED } else { 0 };
        script.global(
            kind_and_flag,
            &name,
            &values[..if kind == VECTOR { 3 } else { 1 }],
        );
    }
    for i in 0..rng.below(30) {
        let name = name(rng, i);
        script.field(rng.below(8) as u32, &name);
    }
    let count = 1 + rng.below(60);
    let globals = script.values.len();
    script.statements = (0..count)
        .map(|i| random_statement(rng, i, count, globals))
        .collect();
    let end = [
        [43, 1, 0, 0],
        [0; 4],
        [61, -(rng.below(count) as i32), 0, 0],
    ];
    script.statements.push(end[rng.below(3)]);
    for i in 0..rng.below(20) {
        let statement = [
            rng.below(count) as i32,
            -(rng.below(700) as i32),
            -642,
            -643,
        ][rng.below(4)];
        let name = name(rng, i);
        let function = script.function(statement, &name);
        let numbers = [0; 3].map(|_| rng.below(20) as i32);
        let (function, sizes) = &mut script.functions[function];
        (function[1], function[2], function[6]) = (28 + numbers[0], numbers[1], numbers[2] % 9);
        *sizes = [0; 8].map(|_| rng.below(4) as u8);
    }
    // Some calls get to functions like `coverage()`.
    for statement in script.statements.clone() {
        if (51..60).contains(&statement[0]) && rng.below(2) == 0 {
            let place = statement[1] as usize;
            if script
                .globals
                .iter()
                .all(|x| x.1 as usize != place && x.1 as usize + 2 < place)
            {
                script.values[place] = rng.below(script.functions.len() + 2) as i32 - 1;
            }
        }
    }
    script
}

/// Random fields and global variables that the engine needs.
fn random_options(rng: &mut Rng, options: &mut Options) {
    let mut list = |count| {
        let one = |i| {
            let name = format!("{}{i}", ["needed", "autocvar_needed"][rng.below(2)]);
            (rng.below(8) as c_int, CString::new(name).unwrap())
        };
        (0..count).map(one).collect()
    };
    options.fields = list(3);
    options.globals = list(4);
}

#[test]
fn random_programs() {
    let _lock = lock();
    let mut rng = Rng(1);
    let mut all = String::new();
    for i in 0..300 {
        let mut case = Case::new(&random_script(&mut rng, FORMATS[i % 3]));
        case.options.number = rng.below(3);
        case.flag = rng.below(4) as c_int;
        case.in_memory = rng.below(2) == 0;
        case.growth = rng.below(3);
        if rng.below(2) == 0 {
            random_options(&mut rng, &mut case.options);
        }
        // More names than there are, so that some don't exist.
        let mut name = |prefix: &str| match rng.below(3) {
            0 => CString::default(),
            _ => CString::new(format!("{prefix}{}", rng.below(12))).unwrap(),
        };
        case.watched = [name("name"), name("name"), c"99".into(), name("name")];
        if rng.below(4) == 0 {
            case.watched[0] = c"17".into();
        }
        all += &case.compare();
    }
    expect(
        &all,
        &[
            "program loaded (crc",
            "EXT_CSQC",
            "CSQC_SIMPLE",
            "unknown opcode",
            "unexpected offset on binary",
            "unexpected offset on unary",
            "unexpected offset on call",
            "deprecated OP_G*",
            "support is incomplete",
            "no cvar for autocvar",
            "invalid type of autocvar",
            "event of server: 1 ",
            "no function or statement named name",
            "breakpoint is at statement 17",
            "no global named 'name",
            "global watchpoint is at global index",
            "no field named 'name",
            "edict field watchpoint is at edict 99 field index",
        ],
    );
    assert!(!all.contains("error"), "{all}");
}

#[test]
fn known_names_are_found() {
    let _lock = lock();
    let [fields, globals, functions] = known_names();
    assert!(
        [fields.len(), globals.len(), functions.len()]
            .iter()
            .all(|&x| x > 40)
    );
    for is_reversed in [false, true] {
        let mut script = Script::new(Format::Usual);
        let mut seen = Vec::new();
        let mut add =
            |list: &[(u32, &'static str)], script: &mut Script, add: fn(&mut Script, u32, &str)| {
                let mut list = list.to_vec();
                if is_reversed {
                    list.reverse();
                }
                seen.clear();
                for (kind, name) in list {
                    if !seen.contains(&name) {
                        add(script, kind, name);
                        seen.push(name);
                    }
                }
            };
        add(&fields, &mut script, Script::field);
        add(&globals, &mut script, |script, kind, name| {
            script.global(kind, name, &[0; 3]);
        });
        add(&functions, &mut script, |script, _, name| {
            script.function(0, name);
        });
        let text = Case::new(&script).compare();
        let places = text.lines().find(|x| x.starts_with("places:")).unwrap();
        assert_eq!(places.matches(" -1").count(), 0, "{places}");
    }
}

#[test]
fn wrong_programs() {
    let _lock = lock();
    let compare = |change: &dyn Fn(&mut Case), script: &Script, message: &str| {
        for in_memory in [false, true] {
            let mut case = Case::new(script);
            case.in_memory = in_memory;
            change(&mut case);
            let text = case.compare();
            expect(&text, &["error", message]);
        }
    };
    let nothing: &dyn Fn(&mut Case) = &|_| {};
    for format in FORMATS {
        let usual = || Script::new(format);
        let with = |statement: [i32; 4]| {
            let mut script = usual();
            script.statements.insert(0, [1, 1, 2, 3]);
            script.statements.insert(1, statement);
            script
        };
        for (statement, message) in [
            ([49, 40, 1, 0], "out of bounds IF/IFNOT (statement 1)"),
            ([50, 1, 2, 0], "out of bounds IF/IFNOT (statement 1)"),
            ([49, 1, -2, 0], "out of bounds IF/IFNOT (statement 1)"),
            ([61, 2, 0, 0], "out of bounds GOTO (statement 1)"),
            ([61, -2, 0, 0], "out of bounds GOTO (statement 1)"),
            ([1, 40, 1, 1], "out of bounds global index (statement 1)\n"),
            ([1, 1, 40, 1], "out of bounds global index (statement 1)\n"),
            ([1, 1, 1, 40], "out of bounds global index (statement 1)\n"),
            (
                [44, 40, 0, 1],
                "out of bounds global index (statement 1) in",
            ),
            (
                [44, 1, 0, 40],
                "out of bounds global index (statement 1) in",
            ),
            (
                [31, 40, 1, 0],
                "out of bounds global index (statement 1) in",
            ),
            (
                [31, 1, 40, 0],
                "out of bounds global index (statement 1) in",
            ),
            (
                [51, 40, 0, 0],
                "out of bounds global index (statement 1) in",
            ),
        ] {
            compare(nothing, &with(statement), message);
        }
        // These are the last ones that are right.
        for statement in [
            [49, 39, 1, 0],
            [49, 1, -1, 0],
            [61, 1, 0, 0],
            [61, -1, 0, 0],
            [1, 39, 39, 39],
        ] {
            assert!(!Case::new(&with(statement)).compare().contains("error"));
        }

        let mut script = usual();
        script.statements = vec![[0; 4], [1, 1, 2, 3]];
        compare(nothing, &script, "program may fall off the edge");
        script.statements.clear();
        script.functions.clear();
        compare(nothing, &script, "empty program");
        let mut script = usual();
        script.function(1, "late");
        compare(
            nothing,
            &script,
            "out of bounds function statement (function 1)",
        );
        let mut script = usual();
        script.field(FLOAT, "one");
        script.field(FLOAT | SAVED, "two");
        compare(nothing, &script, "prog->fielddefs[i].type & DEF_SAVEGLOBAL");
        let mut script = usual();
        script.version = 5;
        compare(nothing, &script, "has wrong version number (5 should be 6)");
        let mut script = usual();
        script.counts = vec![(11, 1000)];
        compare(nothing, &script, "strings go past end of file");
        if format != Format::Usual {
            let mut script = usual();
            script.compiler = 1;
            compare(nothing, &script, "targets unknown engine");
            for place in [3, 5, 6] {
                let mut script = usual();
                script.extras[place] = 1;
                compare(nothing, &script, "uses unsupported features");
            }
        }
    }
    let script = Script::new(Format::Usual);
    compare(&|case| case.is_refused = true, &script, "is refused");
    compare(&|case| case.file.truncate(59), &script, "couldn't load");
    let mut case = Case::new(&script);
    case.options.name = c"none.dat".into();
    case.in_memory = true;
    case.file.clear();
    expect(&case.compare(), &["error", "couldn't load"]);
}

#[test]
fn loaded_twice() {
    let _lock = lock();
    let file = Script::new(Format::Usual).file(None);
    for version in [Version::C, Version::Rust] {
        let program = version.program(0);
        // SAFETY: only the holder of the lock uses the programs. The functions leave at once.
        let error = unsafe {
            oracle_loader_start(1.0, 0.1);
            assert!(!version.load(&Options::default(), Some(&file)));
            let mut file = file.clone();
            let data = file.as_mut_ptr();
            let load = match version {
                Version::C => c_PRVM_Prog_Load as LoadFunction,
                Version::Rust => PRVM_Prog_Load as LoadFunction,
            };
            let name = c"progs.dat".as_ptr();
            let check: Check = oracle_check_program;
            assert!(attempt(|| load(
                program,
                name,
                data,
                60,
                check,
                0,
                null(),
                0,
                null()
            )));
            let error = CStr::from_ptr(oracle_error()).to_str().unwrap();
            version.reset(program);
            error.to_owned()
        };
        assert_eq!(
            error.replace("c_", ""),
            "PRVM_Prog_Load: there is already a server program loaded!"
        );
        console();
    }
}

#[test]
fn lines_and_columns() {
    let _lock = lock();
    let mut script = Script::new(Format::Usual);
    script.statements = vec![[1, 1, 2, 3], [44, 1, 0, 2], [0; 4]];
    script.global(FLOAT, "one", &[0]);
    script.field(FLOAT, "two");
    script.field(VECTOR, "three");
    let run = |name: &str, lines: Vec<u8>| {
        let mut case = Case::new(&script).with_file(name, lines);
        let text = case.compare();
        case.options.number = 1;
        case.compare();
        let start = text.find("statement 1: ").unwrap();
        text[start..].lines().next().unwrap().to_owned()
    };
    assert_eq!(
        run("progs.lno", script.lines(false, 0)),
        "statement 1: 1 2 3, 0 0, 10 -1"
    );
    assert_eq!(
        run("progs.lno", script.lines(true, 1)),
        "statement 1: 1 2 3, 0 0, 10 1"
    );
    // C wants more than there has to be.
    assert_eq!(
        run("progs.lno", script.lines(true, 0)),
        "statement 1: 1 2 3, 0 0, 10 -1"
    );
    let nothing = "statement 1: 1 2 3, 0 0, -1 -1";
    assert_eq!(run("other.lno", script.lines(true, 1)), nothing);
    let mut lines = script.lines(false, 0);
    lines.pop();
    assert_eq!(run("progs.lno", lines), nothing);
    for place in 0..6 {
        let mut lines = script.lines(true, 1);
        lines[place * 4] ^= 1;
        assert_eq!(run("progs.lno", lines), nothing, "{place}");
    }
}

/// A program with some texts to translate.
fn texts(prefix: &str) -> Script {
    let mut script = Script::new(Format::Usual);
    let texts = [
        "Hello",
        "World",
        "two\nlines",
        "Hello",
        "a \"quoted\" word",
        "back\\slash",
        "",
        "tab\there",
        "unknown",
        "\r return",
        "\x07bell \x08 \x01\x1f",
    ];
    for (i, text) in texts.into_iter().enumerate() {
        let text = script.text(text);
        script.global(STRING, &format!("{prefix}{i}"), &[text]);
    }
    let text = script.text("Hello");
    script.global(STRING | SAVED, "dotranslate_saved", &[text]);
    script.global(STRING, "notranslate_hello", &[text]);
    script.global(STRING, "usual", &[text]);
    script.global(FLOAT, "dotranslate_number", &[text]);
    script
}

#[test]
fn translations() {
    const OWN: &str = "# a comment\n\nmsgid \"\"\nmsgstr \"\"\n\"Content-Type: text\\n\"\n\n\
        #: place\nmsgid \"Hello\"\nmsgstr \"Hallo\"\n\n\
        msgid \"two\\nlines\"\nmsgstr \"zwei\\n\"\n\"Zeilen\"\n\n\
        msgid \"a \\\"quoted\\\" word\"\nmsgstr \"\\\"Wort\\\"\"\n\n\
        msgid \"back\\\\slash\"\nmsgstr \"\\\\\\t\\r\"\n\n\
        msgid \"\"\n\"tab\\t\"\n\"here\"\nmsgstr \"Tabulator\"\n\n\
        msgid \"World\"\nmsgstr \"\"\nmsgstr \"second\"\n";
    const COMMON: &str = "msgid \"World\"\r\nmsgstr \"Welt\"\r\n\r\nmsgid \"Hello\"\r\nmsgstr \"Moin\"\r\n\
        msgid \"\\r return\"\nmsgstr \"zuerst\"\nmsgid \"\\r return\"\nmsgstr \"danach\"\n";
    let _lock = lock();
    // SAFETY: only the holder of the lock uses the settings.
    let language = |value| unsafe { set("prvm_language", value) };
    let mut all = String::new();
    for number in 0..3 {
        for prefix in ["dotranslate_", "notranslate_", "x"] {
            let mut case = Case::new(&texts(prefix));
            case.options.number = number;
            case.has_translations = true;
            language(c"de");
            all += &case.compare();
            // That of the client has a setting for its name.
            for (own, common) in [(OWN, ""), ("", COMMON), (OWN, COMMON), (COMMON, OWN)] {
                let mut case = case.clone().with_file("common.de.po", common);
                for name in ["progs.dat.de.po", "csprogs.dat.de.po"] {
                    case = case.with_file(name, own);
                }
                all += &case.compare();
            }
            language(c"dump");
            all += &case.compare();
            case.options.name = c"locked.dat".into();
            all += &case.compare();
        }
    }
    expect(
        &all,
        &[
            "Hallo",
            "Moin",
            "Welt",
            "Tabulator",
            "Dumping to progs.dat.pot",
            "Dumping to locked.dat.pot",
            "msgid \\\"Hello\\\"",
            "zwei\nZeilen",
            "second",
            "\\\\001\\\\037",
        ],
    );
}

#[test]
fn random_translations() {
    let _lock = lock();
    let mut rng = Rng(2);
    // SAFETY: only the holder of the lock uses the settings.
    // SAFETY: the setting exists in both versions, and only this test runs.
    unsafe { set("prvm_language", c"xx") };
    // How they are in the file, and what they stand for.
    let words = [
        ("Hello", "Hello"),
        ("World", "World"),
        ("\\n", "\n"),
        ("\\\"", "\""),
        ("\\\\", "\\"),
        ("\\t", "\t"),
        (" ", " "),
        ("x", "x"),
        ("\\r", "\r"),
        ("\\q", "q"),
        ("ä", "ä"),
        ("\\a", "\x07"),
        ("\\b", "\x08"),
        ("\\1", "\x01"),
        ("\\101", "A"),
        ("\\0", ""),
        ("\\0378", "\x1f8"),
    ];
    for _ in 0..200 {
        let mut file = String::new();
        let text = |rng: &mut Rng| {
            let count = [1, 1, 1, 2, 3, 4][rng.below(6)];
            let words = (0..count).map(|_| words[rng.below(words.len())].0);
            words.collect::<String>()
        };
        for _ in 0..rng.below(8) {
            match rng.below(9) {
                0 => file += "# something\n",
                1 => file += "\n",
                2 => file += "msgctxt\n",
                3 => file += "msgstr \"alone\"\n",
                _ => {
                    for start in ["msgid", "msgstr"] {
                        writeln!(file, "{start} \"{}\"", text(&mut rng)).unwrap();
                        for _ in 0..rng.below(4).saturating_sub(1) {
                            writeln!(file, "\"{}\"", text(&mut rng)).unwrap();
                        }
                    }
                }
            }
        }
        let mut script = texts("dotranslate_");
        for (i, (_, text)) in words.into_iter().enumerate() {
            let text = script.text(text);
            script.global(STRING, &format!("dotranslate_word{i}"), &[text]);
        }
        let mut case = Case::new(&script).with_file("progs.dat.xx.po", file);
        case.has_translations = true;
        case.compare();
    }
}

#[test]
fn settings_of_programs() {
    let _lock = lock();
    let float = |x: f32| x.to_bits() as i32;
    let script = |first: usize| {
        let mut script = Script::new(Format::Usual);
        for i in 0..first {
            script.global(FLOAT, &format!("first{i}"), &[0]);
        }
        let texts = [script.text("a text"), script.text("")];
        script.global(FLOAT, "autocvar_float", &[float(0.1)]);
        script.global(FLOAT | SAVED, "autocvar_whole", &[float(-12.0)]);
        script.global(STRING, "autocvar_text", &[texts[0]]);
        script.global(STRING, "autocvar_empty", &[texts[1]]);
        script.global(
            VECTOR,
            "autocvar_vector",
            &[float(1.0), float(0.333_333_34), float(-1.0e-7)],
        );
        script.global(FLOAT, "autocvar_vector_x", &[float(1.0)]);
        script.global(ENTITY, "autocvar_entity", &[0]);
        script.global(FUNCTION, "autocvar_function", &[0]);
        script.global(FLOAT, "autocvar_1.5e3", &[float(1500.25)]);
        script.global(STRING, "text", &[texts[0]]);
        script
    };
    let mut all = String::new();
    for number in 0..3 {
        for first in [0, 1, 4, 7] {
            let mut case = Case::new(&script(first));
            case.options.number = number;
            all += &case.compare();
            let settings = [
                ("float", "2.5", BOTH),
                ("whole", "0x10", BOTH),
                ("text", "other", BOTH),
                ("empty", "not", BOTH),
                ("vector", "'4 5.5 -6'", BOTH),
                ("entity", "1", BOTH),
                ("function", "2", BOTH),
                ("unused", "1", BOTH),
            ];
            all += &case.clone().with_settings(&settings).compare();
            for vector in [
                "1",
                "1 2",
                "",
                " 3  4\t5 6",
                "a b c",
                "\"1 2\" 3 4",
                "1,2,3",
            ] {
                case.clone()
                    .with_settings(&[("vector", vector, BOTH)])
                    .compare();
            }
            for flags in [PRIVATE | BOTH, 1, 2, PRIVATE | 1] {
                let settings = settings.map(|(name, value, _)| (name, value, flags));
                all += &case.clone().with_settings(&settings).compare();
            }
        }
    }
    let mut script = Script::new(Format::Usual);
    script.global(FLOAT, "autocvar_", &[0]);
    let case = Case::new(&script);
    all += &case.compare();
    expect(
        &all,
        &[
            "private cvar for autocvar global",
            "could not create cvar",
            "invalid type of autocvar global",
        ],
    );
}

#[test]
fn numbers_of_settings() {
    let _lock = lock();
    let mut rng = Rng(3);
    for _ in 0..30 {
        let mut script = Script::new(Format::Usual);
        for i in 0..100 {
            let digits = rng.below(9) as i32;
            let number = (rng.signed() * 2_f64.powi(rng.below(60) as i32 - 30)) as f32;
            let number = match rng.below(3) {
                0 => number,
                1 => (f64::from(number) * 10_f64.powi(digits)).round() as f32 / 10_f32.powi(digits),
                _ => number.trunc(),
            };
            // More isn't defined in C.
            let number = number.clamp(-2.0e9, 2.0e9).to_bits() as i32;
            script.global(FLOAT, &format!("autocvar_{i}"), &[number]);
        }
        Case::new(&script).compare();
    }
}

#[test]
fn limits_for_entities() {
    let _lock = lock();
    let mut all = String::new();
    for entities in [
        [1, 10, 1000, 4],
        [0, 0, 5, 4],
        [20, 10, 600, 1],
        [900, 900, 700, 300],
        [3, 256, 512, 0],
    ] {
        for (private_size, growth) in [(64, 4), (0, 1), (24, 0)] {
            let mut case = Case::new(&Script::new(Format::Long));
            case.options.entities = entities;
            case.options.private_size = private_size.max(16);
            if private_size == 0 {
                case.options.private_size = 0;
            }
            case.growth = growth;
            all += &case.compare();
        }
    }
    // So many fields that the engine has to have fewer entities.
    let mut script = Script::new(Format::Long);
    script.entity_size = 1 << 22;
    let mut case = Case::new(&script);
    case.options.entities = [1, 1, 600, 0];
    all += &case.compare();
    expect(
        &all,
        &["reducing maximum entity count to 511", "event of server"],
    );
}

#[test]
fn forgotten_texts_and_entities() {
    let _lock = lock();
    let mut rng = Rng(4);
    let mut all = String::new();
    for i in 0..400 {
        // SAFETY: only the holder of the lock uses the settings.
        unsafe {
            set("prvm_leaktest", if rng.below(8) == 0 { c"0" } else { c"1" });
            set(
                "prvm_leaktest_follow_targetname",
                [c"0", c"1"][rng.below(2)],
            );
            let classes = [c"", c"monster", c"door light", c"mon", c"target"];
            set("prvm_leaktest_ignore_classnames", classes[rng.below(5)]);
        }
        let mut script = random_script(&mut rng, FORMATS[i % 3]);
        for (kind, name) in [
            (STRING, "classname"),
            (FLOAT, "solid"),
            (FLOAT, "nextthink"),
            (FUNCTION, "think"),
            (STRING, "target"),
            (STRING, "targetname"),
            (ENTITY, "enemy"),
            (ENTITY, "goalentity"),
            (FLOAT, "takedamage"),
            (FLOAT, "entnum"),
            (FLOAT, "effects"),
            (FLOAT, "modelindex"),
        ] {
            if rng.below(8) != 0 {
                script.field(kind, name);
            }
        }
        let mut case = Case::new(&script);
        case.options.number = rng.below(3);
        case.options.entities = [1, 60, 100, 3];
        case.fill = Some((rng.bits() as c_uint, rng.below(4) == 0));
        all += &case.compare();
    }
    expect(
        &all,
        &[
            "Unreferenced string",
            "Unreferenced edict",
            "Open string buffer",
            "error, missing entity",
            "Invalid entity reference from global",
        ],
    );
}

#[test]
fn unused_texts() {
    let _lock = lock();
    let mut rng = Rng(5);
    let mut all = String::new();
    for i in 0..250 {
        // SAFETY: only the holder of the lock uses the settings.
        unsafe {
            set(
                "prvm_garbagecollection_enable",
                if rng.below(20) == 0 { c"0" } else { c"1" },
            );
            set("prvm_garbagecollection_notify", [c"0", c"1"][rng.below(2)]);
            let limits = [c"50000", c"1000", c"333", c"20", c"0", c"-7", c"100"];
            set("prvm_garbagecollection_scan_limit", limits[rng.below(7)]);
            set(
                "prvm_garbagecollection_strings",
                if rng.below(5) == 0 { c"0" } else { c"1" },
            );
        }
        let script = random_script(&mut rng, FORMATS[i % 3]);
        let mut case = Case::new(&script);
        case.options.number = rng.below(3);
        case.options.entities = [1, 40, 100, 3];
        case.fill = Some((rng.bits() as c_uint, false));
        case.frames = 14;
        case.frame_time = [0.05, 0.013, 0.1][rng.below(3)];
        all += &case.compare();
    }
    expect(
        &all,
        &[
            "Found bogus strzone reference in global",
            "Found bogus strzone reference in edict",
            "freeing unreferenced string",
        ],
    );
}

#[test]
fn start_of_the_engine() {
    let _lock = lock();
    for arguments in [&[c"engine"][..], &[c"engine", c"-norunaway"]] {
        let mut list: Vec<_> = arguments.iter().map(|x| x.as_ptr()).collect();
        list.push(null());
        let run = |version: Version| {
            // SAFETY: only the holder of the lock does this, and the arguments stay until the end.
            unsafe {
                oracle_set_arguments(arguments.len() as c_int, list.as_ptr());
                oracle_loader_start(1.0, 0.1);
                let check = match version {
                    Version::C => {
                        c_PRVM_Init();
                        &raw const c_prvm_runawaycheck
                    }
                    Version::Rust => {
                        PRVM_Init();
                        (&raw const prvm_runawaycheck).cast::<bool>()
                    }
                };
                oracle_run_commands();
                oracle_print_machine_settings(version as c_int);
                format!("{} {}", check.read(), String::from_utf8_lossy(&console()))
            }
        };
        let [c, rust] = [Version::C, Version::Rust].map(run);
        assert_eq!(c, rust);
        assert!(c.starts_with(if arguments.len() == 1 {
            "true"
        } else {
            "false"
        }));
        expect(
            &c,
            &[
                "prvm_edict: prvm_edict <program name> <edict number>",
                "sv_cmd: server: program is not loaded",
                "prvm_edictwatchpoint: prvm_edictwatchpoint <program name>",
                "QuakeC extensions for menu:",
                "prvm_language = , 0 0, flags",
            ],
        );
    }
    // SAFETY: the arguments of other tests are gone, too.
    unsafe { oracle_set_arguments(0, [null()].as_ptr()) };
}

#[test]
fn numbers_of_missing_entities() {
    let _lock = lock();
    let run = |version: Version, number: c_uint| {
        let program = version.program(1);
        // SAFETY: only the holder of the lock uses the programs. Nothing has to be freed.
        unsafe {
            oracle_loader_start(1.0, 0.1);
            assert!(!version.load(
                &Options {
                    number: 1,
                    ..Options::default()
                },
                Some(&Script::new(Format::Usual).file(None))
            ));
            let file = c"some.c".as_ptr();
            assert!(attempt(|| {
                match version {
                    Version::C => c_PRVM_EDICT_NUM_ERROR(program, number, file, 77),
                    Version::Rust => PRVM_EDICT_NUM_ERROR(program, number, file, 77),
                };
            }));
            let error = CStr::from_ptr(oracle_error()).to_str().unwrap().to_owned();
            version.reset(program);
            console();
            error
        }
    };
    for number in [10, 1 << 31, c_uint::MAX] {
        let [c, rust] = [Version::C, Version::Rust].map(|version| run(version, number));
        assert_eq!(c, rust);
        expect(&c, &["client: bad number", "some.c:77"]);
    }
}

#[test]
fn constants_match() {
    let _lock = lock();
    // SAFETY: nothing changes them.
    unsafe {
        let sizes = (&raw const prvm_type_size).cast::<[c_int; 8]>();
        assert_eq!(c_prvm_type_size, *sizes);
        let numbers = (&raw const prvm_badvalue).cast::<[f32; 3]>();
        assert_eq!(c_prvm_badvalue, *numbers);
    }
}

/// Each number of an operation, with places at the limits.
#[test]
fn all_operations_match() {
    let _lock = lock();
    for format in FORMATS {
        for op in (-5..340).chain([32767, -32768, 1000]) {
            for operands in [
                [1, 2, 3],
                [39, 39, 39],
                [1, 0, 0],
                [40, 1, 1],
                [1, 40, 1],
                [1, 1, 40],
                [1, 1, 0],
                [1, -1, 0],
                [-1, 0, 0],
            ] {
                if operands.contains(&-1) && ![49, 50, 61].contains(&op) {
                    continue;
                }
                if operands[0] == -1 && op != 61 {
                    continue;
                }
                let mut script = Script::new(format);
                script
                    .statements
                    .insert(0, [op, operands[0], operands[1], operands[2]]);
                script.statements.insert(0, [1, 1, 2, 3]);
                script.statements.push([0; 4]);
                Case::new(&script).compare();
            }
        }
    }
}

/// Translations with odd lines, escapes and ends.
#[test]
fn odd_translations_match() {
    let _lock = lock();
    let mut rng = Rng(77);
    // SAFETY: the setting exists in both versions, and only this test runs.
    unsafe { set("prvm_language", c"xx") };
    let words = [
        "Hello", "x", " ", "\\n", "\\\"", "\"", "\\\\", "\\400", "\\777", "\\08", "\\1234", "\\0",
        "\\x41", "ä", "#", "msgstr ", "\\\r", "\t", "\\8", "\x01",
    ];
    let ends = [
        "\"\n", "\"\r\n", "\" \n", "\n", "\"\n\n", "\"\r\r\n", "\"\n\t",
    ];
    let mut found = 0;
    for _ in 0..600 {
        let mut file = String::from("msgid \"Hello\"\nmsgstr \"first\"\n");
        // An original text always starts with a complete line.
        let line = |rng: &mut Rng, is_complete: bool| {
            let mut s = String::from("\"");
            for _ in 0..1 + rng.below(4) {
                s += words[rng.below(words.len())];
            }
            let mut end = [0, 0, 0, 0, 1, 1, 2, 3, 4, 5, 6][rng.below(11)];
            if is_complete && [2, 3, 5].contains(&end) {
                end = 0;
            }
            s + "z" + ends[end]
        };
        for _ in 0..rng.below(12) {
            let start = [
                "msgid ",
                "msgid ",
                "msgid ",
                "msgstr ",
                "msgstr ",
                "msgstr ",
                "msgid  ",
                " msgid ",
                "#",
                "\"stray\"\n",
                "msgid\t",
                "msgstr[0] ",
            ][rng.below(12)];
            file += start;
            for i in 0..1 + rng.below(3) {
                file += &line(&mut rng, i == 0 && start == "msgid ");
            }
            if rng.below(6) == 0 {
                file += "msgid \"Hello\"\n";
            }
        }
        if rng.below(4) == 0 {
            file.pop();
        }
        let mut script = texts("dotranslate_");
        for (i, text) in [
            "Helloz", "xz", "x xz", "\nz", "xHelloz", "Hello", "z", " z", "\"z", "#z",
        ]
        .into_iter()
        .enumerate()
        {
            let t = script.text(text);
            script.global(STRING, &format!("dotranslate_word{i}"), &[t]);
        }
        let mut case = Case::new(&script).with_file("progs.dat.xx.po", file);
        case.has_translations = true;
        case.in_memory = rng.below(2) == 0;
        found += usize::from(!case.compare().contains("first"));
    }
    assert!(found > 50, "only {found} translations");
}

/// Several names for the same place, and settings with odd values.
#[test]
fn unusual_definitions_match() {
    let _lock = lock();
    let mut rng = Rng(99);
    let mut all = String::new();
    for i in 0..600 {
        let mut script = Script::new(FORMATS[i % 3]);
        let t = script.text("a text");
        for k in 0..4 + rng.below(12) {
            let names = [
                "autocvar_a",
                "autocvar_b",
                "autocvar__x",
                "autocvar_xx",
                "autocvar_c_y",
                "",
                "autocvar_a",
                "autocvar_ sp",
                "IMMEDIATE",
                "autocvar_d_w",
            ];
            let mut kind = rng.below(8) as u32 | if rng.below(2) == 0 { SAVED } else { 0 };
            if kind & 7 == 7 {
                kind = 3;
            }
            let v = [
                0x8000_0000_u32 as i32,
                1,
                0x3f80_0000,
                0x7f80_0000,
                0x7fc0_0000,
                0x0080_0000,
                0x3dcc_cccd,
                -5,
            ][rng.below(8)];
            let v = if kind & !SAVED == STRING { t } else { v };
            let place = script.global(
                kind,
                names[rng.below(10)],
                &[v, v, v][..if kind & 7 == 3 { 3 } else { 1 }],
            );
            // Several names for the same place, and an alias that goes on into the next one.
            if rng.below(3) == 0 {
                let n = script.text(["autocvar_alias", "other"][k % 2]);
                script
                    .globals
                    .push((VECTOR, (place - rng.below(3)) as u32, n));
            }
        }
        let n = script.text("last");
        script
            .globals
            .push((FLOAT, script.values.len() as u32 - 1, n));
        let mut case = Case::new(&script);
        case.options.number = rng.below(3);
        if rng.below(2) == 0 {
            random_options(&mut rng, &mut case.options);
        }
        if rng.below(2) == 0 {
            case = case.with_settings(&[
                (
                    "a",
                    ["1e3", " -0x1F ", "\n 1 2", "+.5e-3", "nan", ""][rng.below(6)],
                    BOTH,
                ),
                ("b", "\t7\x0b8 9", BOTH),
            ]);
        }
        all += &case.compare();
    }
    expect(&all, &["invalid type of autocvar"]);
}
