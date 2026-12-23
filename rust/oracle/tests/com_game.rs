//! `com_game.c` against its Rust replacement: all variables, console messages, and what
//! other functions see when they are called.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int, c_uint};
use std::ptr::null;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::com_game::*;
use dp_oracle::meshqueue::oracle_catch_call;
use dp_oracle::{Rng, com_game::*, console, files::oracle_set_arguments};

/// The words of a line of the table in the original file.
struct Row {
    keyword: &'static str,
    option: &'static str,
    /// One or two.
    directories: Vec<&'static str>,
}

fn table() -> Vec<Row> {
    let lines = include_str!("../../../com_game.c").lines();
    let rows = lines.filter(|line| line.starts_with("{ GAME_"));
    let rows = rows.map(|line| {
        let words: Vec<_> = line.split('"').skip(1).step_by(2).collect();
        Row {
            keyword: words[0],
            option: words[1],
            directories: words[4..words.len() - 2].to_vec(),
        }
    });
    let rows: Vec<_> = rows.collect();
    assert_eq!(rows.len(), 38);
    rows
}

/// The variables and arguments are the same for all threads.
static ENGINE: Mutex<bool> = Mutex::new(false);

/// Checks the initial values the first time.
fn engine() -> MutexGuard<'static, bool> {
    let mut checked = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    if !*checked {
        *checked = true;
        let [c, rust] = [0, 2].map(|version| {
            // SAFETY: this thread has the lock.
            unsafe {
                oracle_game_version(version, 1, false);
                oracle_print_game();
            }
            console()
        });
        assert_eq!(text(&rust), text(&c));
        assert!(text(&c).contains("name nothing") && text(&c).ends_with(", 0 used\n"));
    }
    checked
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Without the line of the warning about long names, which isn't the same.
fn without_line(printed: &str) -> String {
    let mut parts = printed.split("COM_SetGameType:");
    let mut result = parts.next().unwrap().to_owned();
    for part in parts {
        result += part.split_once(':').unwrap().1;
    }
    result
}

type Init = unsafe extern "C" fn();
type Change = unsafe extern "C" fn(c_uint, *const *const c_char, bool, bool) -> c_int;

/// Which functions run: the originals, those of a build with `FORCEGAME`, or the
/// replacements.
const VERSIONS: [(Init, Change); 3] = [
    (c_COM_InitGameType, c_COM_ChangeGameTypeForGameDirs),
    (
        forced_COM_InitGameType,
        forced_COM_ChangeGameTypeForGameDirs,
    ),
    (COM_InitGameType, COM_ChangeGameTypeForGameDirs),
];

/// A change of the directories.
#[derive(Clone, Debug)]
struct Step {
    directories: Vec<CString>,
    fail_missing: bool,
    init: bool,
    result: c_int,
}

thread_local! {
    /// The function, the directories, the two options, and the result.
    static CALL: Cell<(usize, c_uint, *const *const c_char, [bool; 2], c_int)> =
        const { Cell::new((0, 0, null(), [false; 2], 0)) };
}

/// Runs [`CALL`]. May leave with `longjmp`.
unsafe extern "C" fn call() {
    let (version, count, directories, [fail_missing, init], _) = CALL.get();
    // SAFETY: the directories exist, and nothing here has a destructor.
    let result = unsafe { VERSIONS[version].1(count, directories, fail_missing, init) };
    CALL.set((version, count, directories, [fail_missing, init], result));
}

/// Starts a program, changes the directories a few times, and returns everything that can
/// be observed.
fn run(version: usize, arguments: &[Option<CString>], steps: &[Step]) -> String {
    let pointer = |text: &Option<CString>| text.as_ref().map_or(null(), |text| text.as_ptr());
    let mut list: Vec<_> = arguments.iter().map(pointer).collect();
    list.push(null());
    console();
    let mut seen = String::new();
    // SAFETY: this thread has the lock. The lists end as they have to, and exist until the
    // next call.
    unsafe {
        oracle_set_arguments(arguments.len() as c_int, list.as_ptr());
        oracle_game_version(version as c_int, 1, false);
        VERSIONS[version].0();
        oracle_print_game();
        for step in steps {
            let directories: Vec<_> = step.directories.iter().map(|d| d.as_ptr()).collect();
            oracle_game_version(version as c_int, step.result, false);
            let options = [step.fail_missing, step.init];
            CALL.set((
                version,
                directories.len() as c_uint,
                directories.as_ptr(),
                options,
                -9,
            ));
            let left = oracle_catch_call(call);
            oracle_print_game();
            seen += &text(&console());
            seen += &format!("result {}, left {left}\n", CALL.get().4);
        }
        oracle_set_arguments(0, const { &[null()] }.as_ptr());
    }
    without_line(&(seen + &text(&console())))
}

fn compare(arguments: &[Option<CString>], steps: &[Step]) -> String {
    let c = run(0, arguments, steps);
    assert_eq!(run(2, arguments, steps), c, "{arguments:?} {steps:?}");
    c
}

fn string(text: impl Into<Vec<u8>>) -> CString {
    CString::new(text).unwrap()
}

fn arguments(list: &[&str]) -> Vec<Option<CString>> {
    list.iter().map(|text| Some(string(*text))).collect()
}

#[test]
fn layouts_match() {
    let mut layout = [0; 8];
    // SAFETY: there is more space than needed.
    let count = unsafe { oracle_game_layout(layout.as_mut_ptr()) };
    let expected = [
        size_of_val(&com_modname),
        size_of_val(&gamemode),
        table().len(),
        MAX_DIRECTORIES,
        MAX_QPATH,
        SUCCESS as usize,
    ];
    assert_eq!(layout[..count], expected);
}

/// Each option, and each program with a keyword, with each directory, at the start and
/// later.
#[test]
fn every_game_and_directory_matches() {
    let _lock = engine();
    let table = table();
    let mut names: Vec<_> = table.iter().flat_map(|row| &row.directories).collect();
    names.sort_unstable();
    names.dedup();
    let mut steps = Vec::new();
    for init in [true, false] {
        for name in &names {
            for name in [name.to_string(), name.to_uppercase()] {
                steps.push(Step {
                    directories: vec![string(name)],
                    fail_missing: init,
                    init,
                    result: 1,
                });
            }
        }
        for list in [vec![], vec![c"mymod".to_owned()]] {
            steps.push(Step {
                directories: list,
                fail_missing: false,
                init,
                result: 1,
            });
        }
    }
    let mut seen = Vec::new();
    let mut without_base = 0;
    for row in &table {
        let by_option = arguments(&["darkplaces", row.option]);
        let by_name = arguments(&[&format!(
            "/games/dark{}-sdl.exe",
            row.keyword.to_uppercase()
        )]);
        for arguments in [by_option, by_name] {
            // Each step for itself, so that it doesn't depend on the ones before.
            for step in steps.chunks(1) {
                let result = compare(&arguments, step);
                without_base += usize::from(result.contains("failed to find the base game"));
                seen.push(result.lines().next().unwrap().to_owned());
            }
            compare(&arguments, &steps);
        }
    }
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), 38);
    assert!(without_base > 100, "{without_base}");
}

/// Some name for the program, often with keywords.
fn program(rng: &mut Rng, table: &[Row]) -> Vec<u8> {
    let mut path = Vec::new();
    for _ in 0..1 + rng.below(6) {
        match rng.below(12) {
            0..5 => {
                let mut keyword = table[rng.below(38)].keyword.as_bytes().to_vec();
                match rng.below(4) {
                    0 => keyword.make_ascii_uppercase(),
                    1 => drop(keyword.pop()),
                    _ => {}
                }
                path.extend(keyword);
            }
            5 => path.push(b'/'),
            6 => path.push(b'\\'),
            7 => path.push(b':'),
            8 => path.push(b'.'),
            9 => path.extend(b"-sdl.exe"),
            10 => path.push(1 + rng.below(255) as u8),
            // About as long as a path can be.
            _ if rng.below(20) == 0 => path.extend(b"x".repeat(4_080 + rng.below(20))),
            _ => path.extend(b"darkplaces"),
        }
    }
    path
}

const CUSTOM: [&str; 6] = [
    "-customgamename",
    "-customgamenetworkfiltername",
    "-customgamedirname1",
    "-customgamedirname2",
    "-customgamescreenshotname",
    "-customgameuserdirname",
];

fn random_arguments(rng: &mut Rng, table: &[Row]) -> Vec<Option<CString>> {
    let mut list = vec![Some(string(program(rng, table)))];
    for _ in 0..rng.below(8) {
        match rng.below(8) {
            0..2 => list.push(Some(string(table[rng.below(38)].option))),
            2 => list.push(Some(string(
                ["-nosound", "quake", "", "-Rogue"][rng.below(4)],
            ))),
            // Some systems remove arguments.
            3 => list.push(None),
            _ => {
                list.push(Some(string(CUSTOM[rng.below(6)])));
                let value = match rng.below(8) {
                    0 => String::new(),
                    1 => "My Own Game ".into(),
                    2 => " x".repeat(25 + rng.below(12)),
                    3 => "long".repeat(15 + rng.below(3)) + " ",
                    4 => "long".repeat(20),
                    5 => CUSTOM[rng.below(6)].into(),
                    6 => table[rng.below(38)].option.into(),
                    _ => "own".into(),
                };
                list.push(Some(string(value)));
            }
        }
    }
    if rng.below(6) == 0 {
        // Nothing follows.
        list.push(Some(string(CUSTOM[rng.below(6)])));
    }
    // C uses what follows such an option, even if it isn't there any more.
    let is_custom = |argument: &CString| CUSTOM.iter().any(|c| argument.as_bytes() == c.as_bytes());
    for i in 1..list.len() {
        if list[i].is_none() && list[i - 1].as_ref().is_some_and(is_custom) {
            list[i] = Some(string("own"));
        }
    }
    list
}

fn random_steps(rng: &mut Rng, table: &[Row]) -> Vec<Step> {
    let mut steps = Vec::new();
    for i in 0..rng.below(4) {
        let count = [0, 1, 2, 3, 6, 20][rng.below(6)];
        let mut directories = Vec::new();
        for _ in 0..count {
            // Half of the groups have no more than one game.
            let row = &table[[rng.below(38), rng.below(5), 13 + rng.below(4)][rng.below(3)]];
            let mut name = row.directories[rng.below(row.directories.len())].to_owned();
            match rng.below(8) {
                0 => name.make_ascii_uppercase(),
                1 => name.push('x'),
                2 => name.clear(),
                3 => name = "mymod".into(),
                4 => name.truncate(2),
                _ => {}
            }
            directories.push(string(name));
        }
        steps.push(Step {
            directories,
            fail_missing: rng.below(2) == 0,
            init: i == 0 && rng.below(4) > 0 || rng.below(8) == 0,
            result: [1, 1, 1, 0, -1][rng.below(5)],
        });
    }
    steps
}

/// For how many cases something has to be seen.
fn check(seen: &[String], what: &str, at_least: usize) {
    let count = seen.iter().filter(|text| text.contains(what)).count();
    assert!(count >= at_least, "{what}: {count}");
}

#[test]
fn random_games_match() {
    let _lock = engine();
    let table = table();
    let mut rng = Rng(71);
    let mut seen = Vec::new();
    for _ in 0..200_000 {
        let arguments = random_arguments(&mut rng, &table);
        let steps = random_steps(&mut rng, &table);
        seen.push(compare(&arguments, &steps));
    }
    check(&seen, "truncated to 63 bytes", 2_000);
    check(&seen, "My_Own_Game_", 2_000);
    check(&seen, "mod nothing", 20_000);
    check(&seen, "failed to find the base game", 2_000);
    check(&seen, "gamedirs ^9", 20_000);
    check(&seen, "gamedir ^9", 5_000);
    check(&seen, " ^7", 20_000);
    check(&seen, "result -1", 10_000);
}

/// C isn't compared: it would use the null pointer.
#[test]
fn removed_values_of_arguments_have_no_effect() {
    let _lock = engine();
    let expected = run(2, &arguments(&["darkplaces"]), &[]);
    for option in CUSTOM {
        let mut arguments = arguments(&["darkplaces", option]);
        arguments.push(None);
        assert_eq!(run(2, &arguments, &[]), expected);
    }
}

/// The same with a game that is part of the build.
#[test]
fn forced_games_match() {
    let _lock = engine();
    let table = table();
    let mut rng = Rng(72);
    let mut games = Vec::new();
    for case in 0..30_000 {
        let forced = match table.get(case) {
            Some(row) => string(row.keyword),
            None => {
                let mut name = program(&mut rng, &table);
                name.truncate(1_000);
                string(name)
            }
        };
        let arguments = match case {
            0..38 => arguments(&["darkplaces-xonotic"]),
            _ => random_arguments(&mut rng, &table),
        };
        let steps = random_steps(&mut rng, &table);
        // SAFETY: this thread has the lock, and the string exists until this is null again.
        let [c, rust] = unsafe {
            oracle_forced_game = forced.as_ptr();
            let results = [1, 2].map(|version| run(version, &arguments, &steps));
            oracle_forced_game = null();
            results
        };
        assert_eq!(rust, c, "{forced:?} {arguments:?} {steps:?}");
        if case < 38 {
            games.push(c.lines().next().unwrap().to_owned());
        }
    }
    games.sort_unstable();
    games.dedup();
    assert_eq!(games.len(), 38);
}
