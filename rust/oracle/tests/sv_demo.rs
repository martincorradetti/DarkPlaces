//! `sv_demo.c` against its Rust replacement: the same demos of several players at the same
//! time, byte by byte, and the same messages.

use std::ffi::{CString, c_char, c_int};
use std::mem::offset_of;
use std::ptr::null_mut;
use std::sync::{Mutex, PoisonError};

use dp_ffi::message::Message;
use dp_ffi::program::{Field, Program};
use dp_ffi::server::{Client, PATH, PLAYER_NAME};
use dp_ffi::sv_demo::*;
use dp_oracle::sv_demo::*;
use dp_oracle::sv_save::{oracle_new_game, oracle_written};
use dp_oracle::wad::oracle_open_files;
use dp_oracle::{Rng, console};

/// The server is the same for all threads.
static SERVER: Mutex<()> = Mutex::new(());

const PLAYERS: usize = 3;

#[derive(Clone, Copy)]
struct Version {
    start: unsafe extern "C" fn(*mut Client, *const c_char, c_int),
    write: unsafe extern "C" fn(*mut Client, *const Message, bool),
    stop: unsafe extern "C" fn(*mut Client),
    name: unsafe extern "C" fn(*mut Client),
}

const VERSIONS: [Version; 2] = [
    Version {
        start: c_SV_StartDemoRecording,
        write: c_SV_WriteDemoMessage,
        stop: c_SV_StopDemoRecording,
        name: c_SV_WriteNetnameIntoDemo,
    },
    Version {
        start: SV_StartDemoRecording,
        write: SV_WriteDemoMessage,
        stop: SV_StopDemoRecording,
        name: SV_WriteNetnameIntoDemo,
    },
];

#[test]
fn layout_matches() {
    let mut c = [0; 32];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_demo_layout(c.as_mut_ptr()) };
    let place = |field: Field| offset_of!(Program, fields) + field as usize * size_of::<c_int>();
    let rust = [
        offset_of!(Client, entity),
        offset_of!(Client, names),
        offset_of!(Client, address),
        offset_of!(Client, demo),
        place(Field::ViewAngles),
        place(Field::DiscardableDemo),
        PATH,
        PLAYER_NAME,
        dp_net::demo::END.into(),
        dp_net::demo::FROM_CLIENT as usize,
    ];
    assert_eq!(c[..count], rust);
}

enum Step {
    Start(CString, c_int),
    Write(Vec<u8>, bool),
    Stop,
    Name,
    /// The game changes where the player looks, and whether the demo isn't needed.
    Change([f32; 4]),
}

/// Players with their names and addresses, whether the game can discard demos, and what
/// happens to which player.
struct Game {
    players: [(CString, CString); PLAYERS],
    can_discard: bool,
    steps: Vec<(usize, Step)>,
}

fn text(rng: &mut Rng, longest: usize) -> CString {
    let length = match rng.below(4) {
        0 => longest,
        _ => rng.below(longest.min(20) + 1),
    };
    let byte = |_| b"abz09./_ ^\x01\xff"[rng.below(12)];
    CString::new((0..length).map(byte).collect::<Vec<_>>()).unwrap()
}

fn random_game(rng: &mut Rng) -> Game {
    let step = |rng: &mut Rng| match rng.below(16) {
        0..3 => {
            let mut name = text(rng, 150).into_bytes();
            if rng.below(6) == 0 {
                name.splice(..0, *b"locked");
            }
            Step::Start(
                CString::new(name).unwrap(),
                [-1, -1, 0, 7, i32::MIN][rng.below(5)],
            )
        }
        3..9 => {
            let size = [0, 1, rng.below(100), rng.below(100), rng.below(65_536)][rng.below(5)];
            let data = (0..size).map(|_| rng.bits() as u8).collect();
            Step::Write(data, rng.below(3) == 0)
        }
        9 => Step::Stop,
        10..12 => Step::Name,
        _ => {
            let mut angles = [0; 3].map(|_| match rng.below(8) {
                0 => f32::from_bits(rng.bits() as u32),
                1 => -0.0,
                _ => (rng.signed() * 360.0) as f32,
            });
            // Passing on what isn't a number may change its kind.
            angles
                .iter_mut()
                .filter(|x| x.is_nan())
                .for_each(|x| *x = f32::NAN);
            let discard = [0.0, 0.0, 1.0, 0.5, -0.0][rng.below(5)];
            Step::Change([angles[0], angles[1], angles[2], discard])
        }
    };
    let count = rng.below(40);
    Game {
        players: std::array::from_fn(|_| (text(rng, 127), text(rng, 127))),
        can_discard: rng.below(3) > 0,
        steps: (0..count)
            .map(|_| (rng.below(PLAYERS), step(rng)))
            .collect(),
    }
}

/// What was written to all demos since the last call.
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

/// Plays a game. Returns for each step what was written and printed, how many files are open,
/// and the numbers of the player's entity.
///
/// # Safety
///
/// The caller must have the server.
unsafe fn play(game: &Game, version: Version) -> Vec<(Vec<u8>, String, c_int, [u32; 4])> {
    // SAFETY: the caller guarantees this, and the clients exist until the next game.
    unsafe {
        oracle_new_game(true, false, 1, PLAYERS as c_int, 8, 0.0);
        let players: Vec<_> = (game.players.iter().enumerate())
            .map(|(i, (name, address))| {
                let mut fields = null_mut();
                let (name, address) = (name.as_ptr(), address.as_ptr());
                let number = i as c_int;
                let can_discard = game.can_discard;
                let client = oracle_demo_player(number, name, address, can_discard, &mut fields);
                (client, fields)
            })
            .collect();
        let before = oracle_open_files();
        let stop = (0..PLAYERS)
            .map(|player| (player, Step::Stop))
            .collect::<Vec<_>>();
        let result = (game.steps.iter().chain(&stop))
            .map(|(player, step)| {
                let (client, fields) = players[*player];
                match step {
                    Step::Start(name, track) => (version.start)(client, name.as_ptr(), *track),
                    Step::Write(data, from_client) => {
                        // Neither version changes the message.
                        let message = Message {
                            may_overflow: false,
                            overflowed: false,
                            data: data.as_ptr().cast_mut(),
                            capacity: 65_536,
                            size: data.len() as c_int,
                            position: 0,
                            bad_read: false,
                        };
                        (version.write)(client, &message, *from_client);
                    }
                    Step::Stop => (version.stop)(client),
                    Step::Name => (version.name)(client),
                    Step::Change(values) => *fields = *values,
                }
                // The line in the warning about long names is different.
                let mut printed = String::from_utf8_lossy(&console()).replace("c_SV_", "SV_");
                if let Some((before, after)) = printed.split_once("StartDemoRecording:") {
                    let after = after.trim_start_matches(|c: char| c.is_ascii_digit());
                    printed = format!("{before}{after}");
                }
                let open = oracle_open_files() - before;
                (written(), printed, open, (*fields).map(f32::to_bits))
            })
            .collect();
        assert_eq!(oracle_open_files(), before);
        result
    }
}

#[test]
fn demos_match() {
    let _server = SERVER.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(61);
    let (mut bytes, mut count) = (0, std::collections::BTreeMap::new());
    for _ in 0..14_000 {
        let game = random_game(&mut rng);
        // SAFETY: this thread has the server.
        let [c, rust] = VERSIONS.map(|version| unsafe { play(&game, version) });
        for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
            assert!(c == rust, "step {i}: {c:?} and {rust:?}");
            bytes += c.0.len();
            for text in [
                "Recording demo",
                "couldn't open",
                "truncated",
                "Stopped recording demo",
                "Stopped recording discardable",
                "remove it later",
            ] {
                *count.entry(text).or_insert(0) += usize::from(c.1.contains(text));
            }
            for (name, text) in [("name", &b"\t\n// this demo"[..]), ("track", b"-1\n")] {
                let found = c.0.windows(text.len()).any(|part| part == text);
                *count.entry(name).or_insert(0) += usize::from(found);
            }
            *count.entry("several").or_insert(0) += usize::from(c.2 > 1);
        }
    }
    println!("{bytes} bytes, {count:?}");
    assert!(bytes > 200_000_000 && count.values().all(|&count| count > 2_000));
}
