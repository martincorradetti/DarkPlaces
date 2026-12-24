//! `sv_save.c` against its Rust replacement: the same files, and the same game after loading
//! good, old and damaged ones. Entities and global variables are read and written by a
//! simple version of the engine's functions.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::program::Program;
use dp_ffi::sv_save::*;
use dp_oracle::files::with_files;
use dp_oracle::r_lightning::oracle_change_value;
use dp_oracle::sound::oracle_allocations;
use dp_oracle::wad::oracle_open_files;
use dp_oracle::{Rng, console, sv_save::*};

/// The server is the same for all threads.
static ENGINE: Mutex<()> = Mutex::new(());

type Command = unsafe extern "C" fn(*mut c_void);

struct Version {
    write: unsafe extern "C" fn(*mut Program, *const c_char),
    save: Command,
    load: Command,
}

const VERSIONS: [Version; 2] = [
    Version {
        write: c_SV_Savegame_to,
        save: c_SV_Savegame_f,
        load: c_SV_Loadgame_f,
    },
    Version {
        write: SV_Savegame_to,
        save: SV_Savegame_f,
        load: SV_Loadgame_f,
    },
];

#[test]
fn layout_matches() {
    let mut c = [0; 64];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_saved_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<SavedServer>(),
        offset_of!(SavedServer, paused),
        offset_of!(SavedServer, loaded),
        offset_of!(SavedServer, time),
        offset_of!(SavedServer, map),
        offset_of!(SavedServer, map_file),
        offset_of!(SavedServer, world),
        offset_of!(SavedServer, light_styles),
        offset_of!(SavedServer, model_names),
        offset_of!(SavedServer, models),
        offset_of!(SavedServer, sound_names),
        offset_of!(SavedServer, parameters),
        offset_of!(SavedServer, now),
        size_of::<TextList>(),
        offset_of!(TextList, count),
        offset_of!(TextList, texts),
        offset_of!(TextList, origin),
        offset_of!(TextList, flags),
        COMMENT,
        PARAMETERS,
        PATH,
        LIGHT_STYLE,
        LIGHT_STYLES,
        MODELS,
        SOUNDS,
        MAX_ENTITIES as usize,
        SAVED as usize,
        FLAGS_OF_GAMES as usize,
        TEMPORARY as usize,
        16_384, // of a word
    ];
    assert_eq!(c[..count], rust);
}

/// The console with the same names of functions, and without line numbers, which are only in
/// the warning about long names.
fn printed() -> String {
    let text = String::from_utf8_lossy(&console()).replace("c_SV_", "SV_");
    let mut rest = text.as_str();
    let mut result = String::new();
    while let Some(place) = rest.find("game_f:") {
        let (before, after) = rest.split_at(place + "game_f:".len());
        result += before;
        rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    result + rest
}

/// What was written to files.
fn written() -> Vec<u8> {
    let mut length = 0;
    // SAFETY: returns that many bytes, which stay until something else is written.
    unsafe {
        let data = oracle_written(&mut length);
        match length {
            0 => Vec::new(),
            _ => std::slice::from_raw_parts(data, length).to_vec(),
        }
    }
}

/// Runs a command. Returns what it and the error say that it left with.
fn command(run: Command, words: &[&CStr]) -> String {
    let words: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
    // SAFETY: the caller has the lock, and these are C strings.
    let error = unsafe {
        if oracle_try_command(run, words.len() as c_int, words.as_ptr()) {
            CStr::from_ptr(oracle_error())
                .to_string_lossy()
                .replace("c_SV_", "SV_")
        } else {
            String::from("no error")
        }
    };
    printed() + &error
}

fn number(rng: &mut Rng) -> f32 {
    match rng.below(5) {
        0 | 1 => 0.0,
        2 => rng.below(100) as f32,
        3 => rng.signed() as f32 * 4_000.0,
        _ => rng.signed() as f32 * 1e-3,
    }
}

/// A number below `few`, or rarely below `all`.
fn pick(rng: &mut Rng, few: usize, all: usize, rare: usize) -> usize {
    let bound = if rng.below(rare) == 0 { all } else { few };
    rng.below(bound)
}

fn text(rng: &mut Rng, letters: &[u8], longest: usize) -> CString {
    let length = 1 + rng.below(longest);
    let letters = (0..length).map(|_| letters[rng.below(letters.len())]);
    CString::new(letters.collect::<Vec<_>>()).unwrap()
}

/// Copies a string.
///
/// # Safety
///
/// `to` must have space for it.
unsafe fn copy(from: &CStr, to: *mut c_char) {
    // SAFETY: the caller guarantees this.
    unsafe { from.as_ptr().copy_to(to, from.count_bytes() + 1) };
}

/// Starts a game with a random state.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn start(seed: u64) {
    let mut rng = Rng(seed);
    let rng = &mut rng;
    let players = 1 + rng.below(4) as c_int;
    let entities = match rng.below(20) {
        0 => 250 + rng.below(400) as c_int,
        _ => players + 1 + rng.below(12) as c_int,
    };
    let active = rng.below(30) != 0;
    let local = [1, 1, 0, 2][rng.below(4)];
    let now = rng.below(1_000_000) as f64 / 64.0;
    // SAFETY: the caller guarantees this. All of these are smaller than their space.
    unsafe {
        oracle_new_game(active, rng.below(2) == 0, local, players, entities, now);
        let map = [c"start", c"e1m1", c"a/long_name", c"missing", c"broken"][rng.below(22) / 5];
        oracle_set_map(map.as_ptr(), rng.below(1 << 30) as f64 / 4096.0);
        current_skill = rng.below(5) as c_int;
        for program in 0..2 {
            for entity in 0..entities {
                let numbers = oracle_saved_numbers(program, entity);
                if entity > 4 && rng.below(5) == 0 {
                    oracle_remove_entity(program, entity);
                }
                for i in 0..12 {
                    numbers.add(i).write(number(rng));
                }
                // Whether it is dead.
                numbers.add(9).write((rng.below(40) == 0).into());
            }
            // Where a string starts, or there is none.
            let message = [0, 1, 22, 66, 9999][rng.below(5)];
            let first = oracle_saved_numbers(program, 0);
            first.add(10).write(f32::from_bits(message));
            let globals = oracle_saved_numbers(program, -1);
            for i in 0..6 {
                globals.add(i).write(number(rng));
            }
            globals.add(3).write((rng.below(30) == 0).into());

            for _ in 0..rng.below(5) {
                let place = pick(rng, 9, 80, 10) as c_int;
                let flags = [1, 1, 0, 128, 129][rng.below(5)];
                let program = oracle_saved_program(program);
                let list = BufStr_FindCreateReplace(program, place, flags, c"string".as_ptr());
                if list.is_null() {
                    continue;
                }
                for _ in 0..rng.below(6) {
                    let longest = [12, 400, 20_000][(rng.below(30) + 2) / 15];
                    let text = text(rng, b"ab cd\\\"\n\r\t{}/*0%\xe9", longest);
                    let place = pick(rng, 9, 200, 5) as c_int;
                    BufStr_Set(program, list, place, text.as_ptr());
                }
            }
        }
        for player in 0..players {
            oracle_set_player(player, rng.below(2) == 0);
        }

        let server = Bridge_SavedServer();
        for i in 0..PARAMETERS {
            server.parameters.add(i).write(number(rng));
        }
        let highest = [LIGHT_STYLES, QUAKE_STYLES, 12, 0][rng.below(4)];
        for _ in 0..rng.below(20) {
            if highest != 0 {
                let place = rng.below(highest);
                let style = text(rng, b"abcdefghijklmmmmnopqrstuvwxyzzz{", LIGHT_STYLE - 1);
                copy(&style, server.light_styles.add(place).cast());
            }
        }
        for _ in 0..rng.below(10) {
            let place = pick(rng, 10, MODELS, 2);
            let name = [c"progs/player.mdl", c"*3", c"maps/b_bh25.bsp", c"a b"][rng.below(4)];
            copy(name, server.model_names.add(place).cast());
            let place = pick(rng, 10, SOUNDS, 2);
            let name = text(rng, b"abc/._", PATH - 1);
            copy(&name, server.sound_names.add(place).cast());
        }
    }
}

const QUAKE_STYLES: usize = 64;

/// How often each of these was printed.
struct Seen(BTreeMap<&'static str, u32>);

impl Seen {
    fn new(messages: &[&'static str]) -> Self {
        Self(messages.iter().map(|&message| (message, 0)).collect())
    }

    fn count(&mut self, text: &str) {
        for (message, count) in &mut self.0 {
            *count += u32::from(text.contains(message));
        }
    }

    /// All of them have to occur a few times.
    fn check(&self) {
        println!("{:#?}", self.0);
        assert!(self.0.values().all(|&count| count >= 4));
    }
}

#[test]
fn files_match() {
    let _engine = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(1);
    let mut seen = Seen::new(&[
        "Can't save - no server",
        "save <savename>",
        "Relative pathnames",
        "dead player",
        "in intermission",
        "Warning: saving a multiplayer",
        "couldn't open",
        "create e1m1.sav wb 0",
        "create sub/dir.d/name.sav",
        "create other.txt",
        "truncated to 127",
        "done.",
    ]);
    let (mut bytes, mut many_styles, mut texts, mut long, mut dumps) = (0, 0, 0, 0, 0);
    for case in 0..3_000 {
        let long_name = text(&mut rng, b"abc", 200);
        let names = [
            c"e1m1",
            c"sub/dir.d/name",
            c"other.txt",
            c"../e1m1",
            c"a..b",
            c"",
            c"locked",
            &long_name,
        ];
        let name = names[rng.below(names.len())];
        let words = &[c"save", name, c"more"][..[2, 2, 2, 2, 2, 2, 1, 3][rng.below(8)]];
        // Another program is only written after an error in it.
        let dump = rng.below(5) == 0;
        let seed = rng.bits();
        let [c, rust] = VERSIONS.each_ref().map(|version| {
            // SAFETY: this has the lock. The other program exists after `start`.
            unsafe {
                start(seed);
                let blocks = oracle_allocations();
                let output = if dump {
                    (version.write)(oracle_saved_program(1), name.as_ptr());
                    printed()
                } else {
                    command(version.save, words)
                };
                assert_eq!(oracle_open_files(), 0);
                assert_eq!(oracle_allocations(), blocks);
                (output, written())
            }
        });
        assert_eq!(c.0, rust.0, "case {case}");
        let show = |file: &[u8]| String::from_utf8_lossy(file).into_owned();
        assert!(
            c.1 == rust.1,
            "case {case}: C\n{}\nRust\n{}",
            show(&c.1),
            show(&rust.1)
        );
        seen.count(&c.0);
        let file = show(&c.1);
        bytes += file.len();
        dumps += u32::from(file.contains("(crash_dump_of_menu_progs)"));
        many_styles += u32::from(
            file.lines()
                .take_while(|line| !line.starts_with('{'))
                .count()
                > 85,
        );
        texts += file.matches("sv.bufstr").count();
        long += file.lines().filter(|line| line.len() > 16_383).count();
    }
    seen.check();
    println!(
        "{bytes} bytes, {many_styles} with many styles, {texts} texts, {long} of them long, {dumps} dumps"
    );
    assert!(many_styles > 100 && texts > 3_000 && long > 10 && dumps > 100);
}

/// A file as Quake writes it: fewer light styles, and nothing after the entities.
fn quake_file(rng: &mut Rng) -> Vec<u8> {
    let mut file = String::from("5\nIntroduction__________ kills:  0/ 12\n");
    for _ in 0..16 {
        file += &format!("{:.6}\n", number(rng));
    }
    file += ["1\n", "1.000000\n", "2.6\n"][rng.below(3)];
    file += "start\n1234.567890\n";
    for _ in 0..64 {
        file += ["m\n", "abcdefgh\n", "\"\"\n"][rng.below(3)];
    }
    for _ in 0..1 + rng.below(8) {
        file += ["{\n", "{ ", "\n// comment\n{\n"][rng.below(3)];
        for field in 0..rng.below(6) {
            file += &format!("\"n{}\" \"{}\"\n", field * 3 % 14, number(rng));
        }
        file += ["}\n", "}", "}\n\n"][rng.below(3)];
    }
    file.into_bytes()
}

/// Lines that no engine writes at the end.
const ODD_LINES: &[&str] = &[
    "sv.unknown 3 4 5",
    "sv.lightstyles -1 x",
    "sv.lightstyles 256 x",
    "sv.lightstyles 255 last",
    "sv.lightstyles 3 \"two words\" and more sv.lightstyles 4 no",
    "sv.lightstyles 5 mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm",
    "sv.model_precache 8192 x",
    "sv.model_precache -7 x",
    "sv.model_precache 8191 *9",
    "sv.model_precache 0 zero",
    "sv.model_precache 12",
    "sv.sound_precache 4096 x",
    "sv.sound_precache x",
    "sv.sound_precache 4095 last.wav",
    "sv.buffer -3 1 \"string\"",
    "sv.buffer 5 1 \"string\"",
    "sv.buffer 5 129 \"string\"",
    "sv.buffer 70 0",
    "sv.bufstr -1 3 \"x\"",
    "sv.bufstr 66 -2 \"x\"",
    "sv.bufstr 7 300 \"late\"",
    "sv.bufstr 8 1 \"x\" sv.lightstyles 9 no",
    "sv.buffer 9 1 \"string\" sv.lightstyles 9 no",
    "sv.bufstr 7 2 \"first\"",
    "sv.bufstr 7 2 \"second\\n\\\\\"",
    "SV.LIGHTSTYLES 1 x",
    "// comment",
    "*/",
    "",
];

/// Where a file can end.
const ENDS: &[&str] = &[
    "sv.buffer",
    "sv.buffer 3",
    "sv.bufstr",
    "sv.bufstr 1",
    "sv.bufstr 1 2",
    "sv.lightstyles",
    "sv.model_precache 4",
    "\"",
    "/*",
];

/// Changes something. The places are often near the borders of its parts.
fn damage(rng: &mut Rng, file: &mut Vec<u8>) {
    let mut lines: Vec<Vec<u8>> = file.split(|&b| b == b'\n').map(<[u8]>::to_vec).collect();
    let line = match rng.below(3) {
        0 => rng.below(lines.len().min(24)),
        _ => rng.below(lines.len()),
    };
    let kind = rng.below(18);
    match kind {
        0 => {
            lines.remove(line);
        }
        1 => {
            let copies = lines[line..].iter().take(1 + rng.below(30)).cloned();
            let copies: Vec<_> = copies.collect();
            let place = rng.below(lines.len());
            lines.splice(place..place, copies);
        }
        2 => lines[0] = [&b"4"[..], b"6", b"", b"5.9", b"-5", b"five"][rng.below(6)].to_vec(),
        3 | 4 if lines.len() > 20 => {
            let place = if lines[18] == b"(dummy)" { 19 } else { line };
            lines[19.min(place + 19)] = [&b"missing"[..], b"broken", b"e1m1"][rng.below(3)].into();
        }
        5 => lines.insert(line, b"something from the future { }".to_vec()),
        6..=8 | 14..=15 => {
            let first = lines.iter().position(|line| line == b"/*");
            let place = first.map_or(line, |first| first + rng.below(lines.len() - first));
            let odd = ODD_LINES[rng.below(ODD_LINES.len())];
            lines.insert(place, odd.into());
        }
        9 | 16 => {
            lines.truncate(lines.len().saturating_sub(2));
            lines.push(ENDS[rng.below(ENDS.len())].into());
        }
        17 => {
            // The part at the end, which is only for this engine.
            if let Some(line) = lines.iter_mut().find(|line| *line == b"/*") {
                *line = [&b"/* "[..], b"/*x", b"/**/", b"\n/*"][rng.below(4)].into();
            }
        }
        _ => {}
    }
    let line_end: &[u8] = if kind == 10 { b"\r\n" } else { b"\n" };
    *file = lines.join(line_end);
    if file.is_empty() {
        return;
    }
    let place = rng.below(file.len());
    match kind {
        11 => file.truncate(place),
        12 => {
            let end = file.len().min(place + rng.below(40));
            file.drain(place..end);
        }
        13 => file[place] = b"{}\"/* \r\nx-"[rng.below(10)],
        _ => {}
    }
}

/// Whether the numbers of lists are small, which keeps this test fast.
fn is_quick(file: &[u8]) -> bool {
    let mut words = file
        .split(u8::is_ascii_whitespace)
        .filter(|word| !word.is_empty());
    let mut since = 9;
    words.all(|word| {
        since += 1;
        if word == b"sv.buffer" || word == b"sv.bufstr" {
            since = 0;
        }
        let digits = word.iter().filter(|b| b.is_ascii_digit()).count();
        since > 3 || digits < 5
    })
}

/// Loads a file with both versions, and compares what they do and the state afterwards.
fn compare_loading(file: Option<&[u8]>, client: bool, players: c_int, words: &[&CStr]) -> String {
    let [c, rust] = VERSIONS.each_ref().map(|version| {
        // SAFETY: the caller has the lock.
        unsafe {
            oracle_new_game(false, client, 1, players, 5, 0.0);
            let blocks = oracle_allocations();
            let output = with_files(&[(c"game.sav", file)], || command(version.load, words));
            oracle_print_saved();
            assert_eq!(oracle_open_files(), 0);
            // An error in the entities leaves the text there, until the engine clears all.
            let left = oracle_allocations() - blocks;
            // Nothing of the game stays.
            oracle_new_game(false, client, 1, players, 5, 0.0);
            (output + "\n" + &printed(), left)
        }
    });
    if c != rust {
        let file = String::from_utf8_lossy(file.unwrap_or_default());
        let lines = c.0.lines().zip(rust.0.lines());
        for (c, rust) in lines.filter(|(c, rust)| c != rust).take(20) {
            println!("C    {c}\nRust {rust}");
        }
        println!("blocks {} {}\n{file}", c.1, rust.1);
        panic!("the versions differ");
    }
    c.0
}

#[test]
fn loading_matches() {
    let _engine = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(2);
    let mut seen = Seen::new(&[
        "load <savename>",
        "ERROR: couldn't open",
        "Savegame is version 4, not 5",
        "Savegame is version 0, not 5",
        "Couldn't load map \"missing\"",
        "this map doesn't work",
        "first token isn't a brace",
        "no brace at the end",
        "has no value",
        "is unknown",
        "entities instead of 261",
        "Loading extended DarkPlaces savegame",
        "unsupported lightstyle",
        "unsupported model",
        "unsupported sound",
        "unsupported stringbuffer index",
        "failed to create stringbuffer",
        "parsing sv.buffer (expected buffer index)",
        "parsing sv.bufstr\n",
        "parsing sv.bufstr (expected strindex)",
        "parsing sv.bufstr (expected string)",
        "truncated to 63",
        "truncated to 127",
        "load \"*3\" 1 0 maps/",
        "load \"progs/player.mdl\" 1 0 (null)",
        "connect\n",
        "SV_Loadgame_f: loading edict 5\n",
        "SV_Loadgame_f: finished",
        "server 1 1 1",
        "entities 0 of",
        "entities -1 of",
        "style 200 \"spawned\"",
        "style 255",
        "model 8191",
        "sound 4095",
        "list 5 flags 1",
    ]);
    // SAFETY: this has the lock.
    let setting = |on: bool| unsafe {
        oracle_change_value((&raw mut developer_entityparsing).cast(), on.into());
    };
    let mut slow = 0;
    for case in 0..4_000 {
        let mut file = if case % 4 == 0 {
            quake_file(&mut rng)
        } else {
            // SAFETY: as above.
            unsafe {
                start(rng.bits());
                let program = oracle_saved_program(c_int::from(rng.below(12) == 0));
                c_SV_Savegame_to(program, c"game.sav".as_ptr());
            }
            console();
            written()
        };
        for _ in 0..rng.below(4) {
            let before = file.clone();
            damage(&mut rng, &mut file);
            if !is_quick(&file) {
                slow += 1;
                file = before;
            }
        }
        setting(rng.below(4) == 0);
        let long = CString::new("long".repeat(50)).unwrap();
        let name = [c"game", c"game.sav", c"other", &long]
            [[0, 1, 0, 1, 2, 3][rng.below(66).saturating_sub(60)]];
        let words = &[c"load", name, c"more"][..[2, 1, 3][rng.below(20) / 18]];
        let players = 1 + rng.below(4) as c_int;
        seen.count(&compare_loading(
            Some(&file),
            rng.below(3) != 0,
            players,
            words,
        ));
    }
    setting(false);
    println!("{slow} damages left out");
    seen.check();
}

/// As many entities as there can be, and one more.
#[test]
fn many_entities_match() {
    let _engine = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let words = [c"load", c"game"];
    for (entities, result) in [
        (MAX_ENTITIES as usize, "entities 32768 of 32768"),
        (
            MAX_ENTITIES as usize + 1,
            "SV_Loadgame_f: too many edicts in save file (reached MAX_EDICTS 32768)",
        ),
    ] {
        let mut file = String::from("5 name ") + &"0 ".repeat(PARAMETERS) + "1 start 2.5\n";
        file += &"m\n".repeat(QUAKE_STYLES);
        file += &"{ }\n".repeat(entities);
        file += "{ n1 5 }\n";
        let output = compare_loading(Some(file.as_bytes()), true, 1, &words);
        assert!(output.contains(result), "{output}");
    }
    let output = compare_loading(None, true, 1, &words);
    assert!(output.contains("couldn't open"));
}
