//! `cl_demo.c` against its Rust replacement: the same commands in the same client, with the
//! same demos. What they write, print and change has to be the same.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_int, c_void};
use std::mem::offset_of;
use std::process::Command;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::cl_demo::*;
use dp_ffi::message::Message;
use dp_net::timedemo::Timer;
use dp_oracle::cl_demo::*;
use dp_oracle::files::{oracle_set_arguments, with_files};
use dp_oracle::meshqueue::oracle_catch_call;
use dp_oracle::sound::oracle_allocations;
use dp_oracle::sv_save::{oracle_try_command, oracle_written};
use dp_oracle::wad::oracle_open_files;
use dp_oracle::{Rng, console};

/// The client is the same for all threads.
static CLIENT: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy)]
struct Version {
    init: unsafe extern "C" fn(),
    next: unsafe extern "C" fn(),
    stop_playback: unsafe extern "C" fn(),
    write: unsafe extern "C" fn(*const Message),
    cut: unsafe extern "C" fn(*mut *mut u8, *mut i64),
    paste: unsafe extern "C" fn(*mut *mut u8, *mut i64),
    read: unsafe extern "C" fn(),
    stop: unsafe extern "C" fn(*mut c_void),
}

const VERSIONS: [Version; 2] = [
    Version {
        init: c_CL_Demo_Init,
        next: c_CL_NextDemo,
        stop_playback: c_CL_StopPlayback,
        write: c_CL_WriteDemoMessage,
        cut: c_CL_CutDemo,
        paste: c_CL_PasteDemo,
        read: c_CL_ReadDemoMessage,
        stop: c_CL_Stop_f,
    },
    Version {
        init: CL_Demo_Init,
        next: CL_NextDemo,
        stop_playback: CL_StopPlayback,
        write: CL_WriteDemoMessage,
        cut: CL_CutDemo,
        paste: CL_PasteDemo,
        read: CL_ReadDemoMessage,
        stop: CL_Stop_f,
    },
];

/// How long a message can be.
const CAPACITY: usize = 300;

#[test]
fn layout_matches() {
    let mut c = [0; 40];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_client_layout(c.as_mut_ptr()) };
    let timer = offset_of!(Client, timer);
    let rust = [
        offset_of!(Client, next),
        offset_of!(Client, demos),
        offset_of!(Client, name),
        offset_of!(Client, recording),
        offset_of!(Client, program_size),
        offset_of!(Client, program_checksum),
        offset_of!(Client, playing),
        offset_of!(Client, starting),
        offset_of!(Client, timed),
        offset_of!(Client, track),
        offset_of!(Client, file),
        timer + offset_of!(Timer, start),
        timer + offset_of!(Timer, frames),
        timer + offset_of!(Timer, next_second),
        timer + offset_of!(Timer, second_frames),
        timer + offset_of!(Timer, second_start),
        timer + offset_of!(Timer, slowest),
        timer + offset_of!(Timer, fastest),
        timer + offset_of!(Timer, total),
        timer + offset_of!(Timer, seconds),
        PATH,
        LONG_PATH,
        DEMOS,
        DEMO_NAME,
        DEDICATED as usize,
        CONNECTED as usize,
        JOINED as usize,
        QUAKE as usize,
        SHUTDOWN as usize,
        LOCAL as usize,
        KEYS_FOR_GAME as usize,
    ];
    assert_eq!(c[..count], rust);
}

enum Step {
    Command(&'static CStr, Vec<CString>),
    Next,
    StopPlayback,
    Write(Vec<u8>),
    /// Takes the messages out, writes others, and adds the first ones again.
    Insert(Vec<u8>),
    Read,
    Move(f64, f64, [f32; 3]),
    Setting(c_int, c_int),
    Connection(c_int, bool),
}

struct Game {
    arguments: Vec<&'static CStr>,
    files: [Vec<u8>; 3],
    steps: Vec<Step>,
}

/// The last one is for [`Step::Insert`].
const FILES: [&CStr; 3] = [c"first.dem", c"folder/second.dmo", c"long.dem"];

fn random_message(rng: &mut Rng, kind: u8) -> Vec<u8> {
    let length = [1, 3, 8, rng.below(CAPACITY) + 1][rng.below(4)];
    let mut message = vec![0; length];
    message.fill_with(|| rng.bits() as u8);
    message[0] = kind;
    message
}

fn random_demo(rng: &mut Rng) -> Vec<u8> {
    let track = [&b"-1\n"[..], b"0\n", b"12\n", b"-3\r\n", b"\n", b"x7-\n"][rng.below(6)];
    let mut demo = track.to_vec();
    let add = |rng: &mut Rng, demo: &mut Vec<u8>, message: &[u8], flag: u32| {
        demo.extend((message.len() as u32 | flag).to_le_bytes());
        demo.extend((0..3).flat_map(|_| ((rng.signed() * 180.0) as f32).to_le_bytes()));
        demo.extend(message);
    };
    let from_client = |rng: &mut Rng, demo: &mut Vec<u8>| {
        if rng.below(4) == 0 {
            let message = random_message(rng, 4);
            add(rng, demo, &message, 1 << 31);
        }
        if rng.below(100) == 0 {
            // Longer than the file, so that it is ignored.
            demo.extend((1_u32 << 31 | 100_000_000).to_le_bytes());
        }
    };
    let mut kinds = vec![1; [4, 4, 4, 3][rng.below(4)]];
    if rng.below(5) == 0 {
        kinds.insert(rng.below(kinds.len()), 5);
    }
    let others = rng.below(60);
    kinds.extend((0..others).map(|_| [3, 3, 3, 3, 3, 3, 3, 7][rng.below(8)]));
    if others > 0 && rng.below(3) == 0 {
        *kinds.last_mut().unwrap() = [4, 6, 0][rng.below(3)];
    }
    let mut end = demo.len();
    for kind in kinds {
        let message = random_message(rng, kind);
        end = demo.len();
        add(rng, &mut demo, &message, 0);
        from_client(rng, &mut demo);
    }
    match rng.below(6) {
        // Cut off in the last message of the server.
        0 => demo.truncate(end + 8 + rng.below(8)),
        1 => {
            let length = u32::from_le_bytes(demo[end..end + 4].try_into().unwrap()) as usize;
            demo.truncate(end + 16 + rng.below(length));
        }
        2 => {
            // More than there is space for.
            demo.extend((CAPACITY as u32 + 1).to_le_bytes());
        }
        _ => add(rng, &mut demo, &[2], 0),
    }
    demo
}

fn random_command(rng: &mut Rng) -> Step {
    let demo = |rng: &mut Rng| match rng.below(12) {
        0..4 => c"first".into(),
        4..6 => c"first.dem".into(),
        6..9 => c"folder/second.dmo".into(),
        9..11 => c"missing".into(),
        _ => CString::new(vec![b'a'; rng.below(300)]).unwrap(),
    };
    let (name, words) = match rng.below(20) {
        0..5 => {
            let name = match rng.below(12) {
                0 => c"../outside".into(),
                1 => c"a..b".into(),
                2 => c"locked".into(),
                3 => CString::new(vec![b'n'; rng.below(5000)]).unwrap(),
                4..6 => c"other.name".into(),
                _ => c"long".into(),
            };
            let map = [
                c"start".into(),
                c"e1m1".into(),
                CString::new([b'm'; 1000]).unwrap(),
            ];
            let track = [c"5", c"-1", c"text"][rng.below(3)];
            let mut words = vec![
                name,
                map[rng.below(3)].clone(),
                track.into(),
                c"more".into(),
            ];
            words.truncate([0, 1, 1, 2, 2, 3, 3, 4][rng.below(8)]);
            (c"record", words)
        }
        5..7 => (c"stop", vec![]),
        7..11 => (c"playdemo", vec![demo(rng)]),
        11..14 => (c"timedemo", vec![demo(rng)]),
        14 => {
            let words = vec![demo(rng); [0, 2][rng.below(2)]];
            ([c"playdemo", c"timedemo"][rng.below(2)], words)
        }
        15 => {
            let count = [0, 1, 2, 8, 9, 12][rng.below(6)];
            (c"startdemos", (0..count).map(|_| demo(rng)).collect())
        }
        16 => (c"demos", vec![]),
        17 => (c"stopdemo", vec![]),
        _ => (c"pausedemo", vec![]),
    };
    Step::Command(name, words)
}

fn random_game(rng: &mut Rng) -> Game {
    let parameters = [c"-demo", c"-capturedemo", c"-listen", c"-benchmarkruns"];
    let mut arguments = vec![c"engine"];
    if rng.below(4) == 0 {
        arguments.push(parameters[rng.below(4)]);
    }
    let step = |rng: &mut Rng| match rng.below(20) {
        0..5 => random_command(rng),
        5 => Step::Next,
        6 if rng.below(3) == 0 => Step::StopPlayback,
        6..8 => {
            let message = random_message(rng, 9);
            Step::Write(message[..[message.len(), 0][rng.below(8) / 7]].to_vec())
        }
        8 if rng.below(3) == 0 => Step::Insert(random_message(rng, 9)),
        9 if rng.below(3) == 0 => Step::Setting(rng.below(4) as c_int, rng.below(4) as c_int),
        10 if rng.below(6) == 0 => Step::Connection(rng.below(4) as c_int, rng.below(2) == 0),
        8..15 => Step::Read,
        _ => {
            let angles = [0; 3].map(|_| (rng.signed() * 180.0) as f32);
            let time = [0.0, 0.1, rng.signed().abs(), rng.signed().abs() * 5.0];
            Step::Move(time[rng.below(4)], time[rng.below(4)], angles)
        }
    };
    let mut files = [(); 3].map(|()| random_demo(rng));
    if rng.below(5) == 0 {
        files[2] = [&b"-1"[..], b"", b"\n"][rng.below(3)].to_vec();
    }
    let count = rng.below(80);
    let mut steps = Vec::new();
    if rng.below(2) == 0 {
        steps.extend((0..4).map(|number| Step::Setting(number, rng.below(4) as c_int)));
    }
    if rng.below(4) == 0 {
        let demos = vec![c"first".into(), c"folder/second.dmo".into()];
        steps.push(Step::Command(c"startdemos", demos));
    }
    if rng.below(4) == 0 {
        // Watches a whole demo, with a few other things in between.
        let command = [c"timedemo", c"playdemo"][rng.below(2)];
        steps.push(Step::Command(command, vec![c"first".into()]));
        for _ in 0..count {
            let time = [0.1, 0.3][rng.below(2)];
            steps.push(Step::Move(rng.signed().abs(), time, [0.0; 3]));
            steps.push(Step::Read);
        }
    }
    steps.extend((0..count).map(|_| step(rng)));
    Game {
        arguments,
        files,
        steps,
    }
}

/// What was written to demos since the last call.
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

/// What was printed, but without the number of the line and the version.
fn printed() -> String {
    let text = String::from_utf8_lossy(&console()).replace("c_CL_", "CL_");
    let mut parts = text.split("CL_");
    let mut result = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        result += "CL_";
        match part.split_once(':') {
            Some((name, rest)) if rest.starts_with(|c: char| c.is_ascii_digit()) => {
                result += name;
                result += rest.trim_start_matches(|c: char| c.is_ascii_digit());
            }
            _ => result += part,
        }
    }
    result
}

/// Runs a command with words.
///
/// # Safety
///
/// The caller must have the client.
unsafe fn run(name: &CStr, words: &[CString]) -> bool {
    let words: Vec<_> = [name]
        .into_iter()
        .chain(words.iter().map(|word| word.as_c_str()))
        .map(CStr::as_ptr)
        .collect();
    // SAFETY: the caller guarantees this.
    unsafe {
        let command = oracle_known_command(name.as_ptr());
        oracle_try_command(command, words.len() as c_int, words.as_ptr())
    }
}

/// Describes a message, which nothing changes.
fn message(data: &[u8]) -> Message {
    Message {
        may_overflow: false,
        overflowed: false,
        data: data.as_ptr().cast_mut(),
        capacity: data.len() as c_int,
        size: data.len() as c_int,
        position: 0,
        bad_read: false,
    }
}

/// Runs something with these arguments of the program.
fn with_arguments<T>(arguments: &[&CStr], run: impl FnOnce() -> T) -> T {
    let mut list: Vec<_> = arguments.iter().map(|argument| argument.as_ptr()).collect();
    list.push(null_mut());
    // SAFETY: the list ends with a null pointer, and is in use until it is replaced.
    unsafe { oracle_set_arguments(arguments.len() as c_int, list.as_ptr()) };
    let result = run();
    // SAFETY: as above.
    unsafe { oracle_set_arguments(0, const { &[std::ptr::null()] }.as_ptr()) };
    result
}

/// What was written and printed in a step, and how many files are open.
type Result = (Vec<u8>, String, c_int);

/// Plays a game with one version.
///
/// # Safety
///
/// The caller must have the client.
unsafe fn play(game: &Game, version: Version) -> Vec<Result> {
    let mut buffer = [0; CAPACITY];
    // SAFETY: the caller guarantees this, and the message is in use until the next client.
    let (open, allocations) = unsafe {
        for number in 0..4 {
            oracle_change_setting(oracle_demo_setting(number), (number == 2).into());
        }
        let (init, stop) = (version.init, version.stop);
        let data = buffer.as_mut_ptr();
        oracle_new_client(init, version.stop_playback, stop, data, CAPACITY as c_int);
        (oracle_open_files(), oracle_allocations())
    };
    let step = |step: &Step| {
        // SAFETY: as above. Something is only written while a demo is recorded.
        unsafe {
            let state = oracle_demo_state();
            let left = match step {
                // This name is only for a client that doesn't record.
                Step::Command(_, words)
                    if state & 1 != 0 && words.first().is_some_and(|word| **word == *c"locked") =>
                {
                    false
                }
                Step::Command(name, words) => run(name, words),
                Step::Next => oracle_catch_call(version.next),
                Step::StopPlayback => oracle_catch_call(version.stop_playback),
                Step::Read => oracle_catch_call(version.read),
                Step::Write(data) if state & 1 != 0 => {
                    (version.write)(&message(data));
                    false
                }
                Step::Insert(data) if state & 1 != 0 => {
                    let (mut buf, mut size) = (null_mut(), 99);
                    (version.cut)(&mut buf, &mut size);
                    let taken = (buf.is_null(), size);
                    (version.write)(&message(data));
                    (version.paste)(&mut buf, &mut size);
                    assert_eq!((buf, size), (null_mut(), 0));
                    taken.0
                }
                Step::Write(_) | Step::Insert(_) => false,
                Step::Move(now, time, angles) => {
                    oracle_move_client(*now, *time, angles);
                    false
                }
                Step::Setting(number, value) => {
                    oracle_change_setting(oracle_demo_setting(*number), *value);
                    false
                }
                // While a demo is recorded or played, the client is connected.
                Step::Connection(state_, server) => {
                    let connected = if state & 3 == 0 { *state_ } else { CONNECTED };
                    oracle_set_connection(connected, *server);
                    false
                }
            };
            oracle_print_client();
            let text = printed() + if left { "left\n" } else { "" };
            (written(), text, oracle_open_files() - open)
        }
    };
    let mut results: Vec<_> = game.steps.iter().map(step).collect();
    results.push(step(&Step::StopPlayback));
    // SAFETY: only numbers.
    assert_eq!(unsafe { oracle_allocations() }, allocations);
    results
}

#[test]
fn clients_match() {
    let _client = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(62);
    let (mut bytes, mut count) = (0, BTreeMap::new());
    for number in 0..30_000 {
        let game = random_game(&mut rng);
        let files = [0, 1, 2].map(|i| (FILES[i], Some(&game.files[i][..])));
        let [c, rust] = VERSIONS.map(|version| {
            with_files(&files, || {
                // SAFETY: this thread has the client.
                with_arguments(&game.arguments, || unsafe { play(&game, version) })
            })
        });
        for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
            assert!(c == rust, "game {number}, step {i}: {c:?} and {rust:?}");
            bytes += c.0.len();
            for text in [
                "recording to ",
                "Relative pathnames",
                "Can not record",
                "Forcing CD track to 5",
                "record <demoname>",
                "couldn't open.",
                "run \"map ",
                "truncated",
                "Completed demo",
                "Completed and deleted",
                "Not recording",
                "Playing demo ",
                "couldn't open missing",
                "playdemo <demoname>",
                "timedemo <demoname>",
                "message of ",
                "commands\n",
                "left\n",
                "end of the demo",
                "> cl_message.maxsize",
                "one-second fps",
                "(3 seconds)",
                "No demos listed",
                "first: playdemo ",
                "Max 8 demos",
                "menu 1",
                "cl_capturevideo = 0",
                "Demo paused",
                "Demo unpaused",
                "host 30",
                "host 31",
                "signon 1 ",
                "signon 4 ",
            ] {
                *count.entry(text).or_insert(0) += usize::from(c.1.contains(text));
            }
            let mut add = |name, found| *count.entry(name).or_insert(0) += usize::from(found);
            add("several messages", c.1.matches("message of ").count() > 9);
            add(
                "cut off",
                c.1.contains("disconnect, starting 0") && c.1.contains("message of"),
            );
        }
    }
    println!("{bytes} bytes, {count:?}");
    assert!(count.values().all(|&count| count > 300) && bytes > 1_000_000);
}

/// The results of a benchmark with several runs. This can only be done once in a process.
///
/// # Safety
///
/// The caller must have the client.
unsafe fn run_benchmark(rng: &mut Rng, wanted: usize, version: Version) -> String {
    // SAFETY: the caller guarantees this.
    unsafe {
        let data = null_mut();
        oracle_new_client(version.init, version.stop_playback, version.stop, data, 0);
        let special = rng.below(4);
        for _ in 0..wanted {
            let numbers = [0; 6].map(|_| match special {
                0 => rng.below(5) as f64,
                1 => rng.below(5) as f64 - 1.0,
                _ => rng.signed().abs() * 1000.0,
            });
            oracle_play_timed(rng.below(3) as f64 * 1000.0, &numbers);
            (version.stop_playback)();
            oracle_print_client();
        }
        printed()
    }
}

/// Starts itself again for each benchmark, and tells the other one its number.
#[test]
fn benchmarks_match() {
    const NAME: &str = "BENCHMARK_NUMBER";
    let _client = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(number) = std::env::var(NAME) else {
        let program = std::env::current_exe().unwrap();
        let mut count = 0;
        for number in 0..300 {
            let mut command = Command::new(&program);
            command.args(["--exact", "benchmarks_match", "--nocapture"]);
            let output = command.env(NAME, number.to_string()).output().unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(output.status.success(), "{number}: {text}");
            count += text.matches("MED: ").count();
        }
        println!("{count} summaries");
        assert!(count > 200);
        return;
    };

    let number: u64 = number.parse().unwrap();
    let wanted = number as usize % 12;
    let text = CString::new(wanted.to_string()).unwrap();
    let mut arguments = vec![c"engine", c"-benchmark"];
    if wanted > 0 {
        arguments.extend([c"-benchmarkruns", &*text]);
    }
    if number % 5 < 2 {
        arguments.push(c"-benchmarkruns_skipfirst");
    }
    let [c, rust] = VERSIONS.map(|version| {
        with_arguments(&arguments, || {
            // SAFETY: this thread has the client.
            unsafe { run_benchmark(&mut Rng(number), wanted.max(1), version) }
        })
    });
    print!("{rust}");
    assert_eq!(c, rust);
}

#[test]
fn commands_are_the_same() {
    let _client = CLIENT.lock().unwrap_or_else(PoisonError::into_inner);
    let [c, rust] = VERSIONS.map(|version| {
        let init: unsafe extern "C" fn() = version.init;
        // SAFETY: this thread has the client.
        unsafe { oracle_new_client(init, version.stop_playback, version.stop, null_mut(), 0) };
        printed()
    });
    assert_eq!(c, rust);
    assert_eq!(c.matches("command ").count(), 8);
}
