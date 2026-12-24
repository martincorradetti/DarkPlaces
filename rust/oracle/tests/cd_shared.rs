//! `cd_shared.c` against its Rust replacement: the same commands, settings and frames. The files
//! that they look for, the sounds that they play, and what they print have to be the same.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_int, c_void};

use dp_ffi::cd_shared::*;
use dp_oracle::cd_shared::*;
use dp_oracle::cl_demo::{oracle_known_command, oracle_set_connection};
use dp_oracle::dpvsimpledecode::oracle_set_video_channel;
use dp_oracle::files::{oracle_change_text, oracle_set_arguments};
use dp_oracle::r_lightning::{oracle_change_value, oracle_same_setting};
use dp_oracle::sv_save::oracle_try_command;
use dp_oracle::{Rng, console};

#[derive(Clone, Copy)]
struct Version {
    init: unsafe extern "C" fn() -> c_int,
    startup: unsafe fn() -> c_int,
    shutdown: unsafe extern "C" fn(),
    play: unsafe extern "C" fn(c_int, bool),
    stop: unsafe extern "C" fn(),
    pause: unsafe extern "C" fn(),
    resume: unsafe extern "C" fn(),
    update: unsafe extern "C" fn(),
    position: unsafe extern "C" fn() -> f32,
}

const VERSIONS: [Version; 2] = [
    Version {
        init: c_CDAudio_Init,
        // SAFETY: the only thread that uses it.
        startup: || unsafe { c_CDAudio_Startup() },
        shutdown: c_CDAudio_Shutdown,
        play: c_CDAudio_Play,
        stop: c_CDAudio_Stop,
        pause: c_CDAudio_Pause,
        resume: c_CDAudio_Resume,
        update: c_CDAudio_Update,
        position: c_CDAudio_GetPosition,
    },
    Version {
        init: CDAudio_Init,
        startup: || CDAudio_Startup(),
        shutdown: CDAudio_Shutdown,
        play: CDAudio_Play,
        stop: CDAudio_Stop,
        pause: CDAudio_Pause,
        resume: CDAudio_Resume,
        update: CDAudio_Update,
        position: CDAudio_GetPosition,
    },
];

/// What a list has, and how many lists there are.
const KINDS: [&str; 4] = ["list", "current", "random", "sampleposition"];
const LISTS: usize = 10;

/// All settings: whether there is music, the list that is played, and then those of each list.
fn setting_names() -> Vec<CString> {
    let first = ["cdaudioinitialized", "music_playlist_index"].map(str::to_owned);
    let lists = (0..LISTS).flat_map(|i| KINDS.map(|kind| format!("music_playlist_{kind}{i}")));
    let names = first.into_iter().chain(lists);
    names.map(|name| CString::new(name).unwrap()).collect()
}

/// The number of a setting of a list in [`setting_names`].
fn place(list: usize, kind: usize) -> usize {
    2 + list * KINDS.len() + kind
}

#[derive(Debug)]
enum Action {
    Command(Vec<CString>),
    Play(c_int, bool),
    Stop,
    Pause,
    Resume,
    Update,
    Position,
    Startup,
    Shutdown,
    /// The files that exist, where a channel is, and the volume.
    Files(CString, f32, f32),
    Channel(c_int),
    Setting(usize, f32),
    /// The tracks of a list.
    Tracks(usize, CString),
}

struct Game {
    dedicated: bool,
    arguments: Vec<&'static CStr>,
    seed: u32,
    actions: Vec<Action>,
}

fn text(text: impl Into<Vec<u8>>) -> CString {
    CString::new(text).unwrap()
}

fn random_name(rng: &mut Rng) -> CString {
    match rng.below(24) {
        0..5 => text(rng.below(12).to_string()),
        5 => text(format!("{:03}", rng.below(300))),
        6 => text(["0", "000", "", "-1", "255", "256", "257", "1000"][rng.below(8)]),
        7 => text(vec![b'l'; 100 + rng.below(60)]),
        8 => text(vec![b'l'; rng.below(1200)]),
        9 => text(["Track", "a b", "7up", "../x", "\u{e9}"][rng.below(5)]),
        _ => text(["one", "two", "music/three.ogg", "four.wav", "five"][rng.below(5)]),
    }
}

fn random_command(rng: &mut Rng) -> Action {
    let word = match rng.below(40) {
        0..3 => ["on", "On", "ON"][rng.below(3)],
        3 => "off",
        4 => "reset",
        5 => "rescan",
        6..10 => "remap",
        10 => "close",
        11..18 => "play",
        18..24 => ["loop", "LOOP"][rng.below(2)],
        24 => "stop",
        25..28 => "pause",
        28..31 => "resume",
        31 => "eject",
        32..38 => "info",
        38 => "help",
        _ => "",
    };
    let mut words = vec![text("cd"), text(word)];
    match word {
        "remap" => {
            let count = [0, 0, 1, 5, 12, 78][rng.below(6)];
            words.extend((0..count).map(|_| random_name(rng)));
        }
        "" if rng.below(2) == 0 => words.truncate(1),
        _ => {
            words.push(random_name(rng));
            words.push(text(["2.5", "-1", "x", "1e3"][rng.below(4)]));
            words.push(text("more"));
            words.truncate(2 + rng.below(4));
        }
    }
    Action::Command(words)
}

/// Some of the places where files can be, for some names.
fn random_files(rng: &mut Rng) -> CString {
    let mut names = String::from("\n");
    let numbered = [
        "sound/cdtracks/track%.wav",
        "sound/cdtracks/track%.ogg",
        "music/track%.ogg",
        "music/cdtracks/track%.ogg",
    ];
    let named = [
        "%",
        "%.wav",
        "%.ogg",
        "sound/%",
        "sound/%.wav",
        "sound/%.ogg",
        "sound/cdtracks/%",
        "sound/cdtracks/%.wav",
        "sound/cdtracks/%.ogg",
        "music/%.ogg",
        "music/cdtracks/%.ogg",
    ];
    for number in (1..12).chain([300]) {
        if rng.below(3) > 0 {
            let number = [format!("{number:03}"), format!("{number:02}")][rng.below(2)].clone();
            names += &numbered[rng.below(4)].replace('%', &number);
            names += "\n";
        }
    }
    for name in [
        "one",
        "two",
        "three",
        "four",
        "five",
        "7up",
        "music/three.ogg",
        "4",
    ] {
        if rng.below(4) > 0 {
            names += &named[rng.below(11)].replace('%', name);
            names += "\n";
        }
    }
    text(names)
}

fn random_tracks(rng: &mut Rng) -> CString {
    let mut list = Vec::new();
    for _ in 0..[0, 1, 2, 3, 5, 30][rng.below(6)] {
        list.extend(match rng.below(12) {
            0 => b"\"\"".to_vec(),
            1 => b"\"a b\"".to_vec(),
            2 => b"// the rest\n".to_vec(),
            _ => random_name(rng).into_bytes(),
        });
        list.extend([&b" "[..], b"  ", b"\n"][rng.below(3)]);
    }
    text(list)
}

fn random_action(rng: &mut Rng) -> Action {
    let list = rng.below(4);
    match rng.below(40) {
        0..10 => random_command(rng),
        10..13 => Action::Play(rng.below(14) as c_int - 1, rng.below(2) == 0),
        13 => Action::Play([255, 300, c_int::MAX, c_int::MIN][rng.below(4)], true),
        14 if rng.below(3) == 0 => Action::Startup,
        15 if rng.below(3) == 0 => Action::Shutdown,
        16 => Action::Stop,
        17 => Action::Pause,
        18 => Action::Resume,
        19 => Action::Position,
        20..23 => {
            let volume = [0.0, 0.5, 1.0, -1.0, -0.0, f32::NAN][rng.below(12).saturating_sub(6)];
            let volume = if rng.below(2) == 0 { 0.75 } else { volume };
            let place = [-1.0, 0.0, 12.75, 1e9][rng.below(4)];
            Action::Files(random_files(rng), place, volume)
        }
        23 => Action::Channel([-2, -1, 0, 7, 1000][rng.below(5)]),
        24..26 => Action::Setting(1, [-1.0, 0.0, 1.0, 2.0, 3.0, 9.0, 10.0, 1e6][rng.below(8)]),
        26 => Action::Setting(place(list, 1), rng.below(8) as f32 - 2.0),
        27 => Action::Setting(place(list, 2), rng.below(2) as f32),
        28 => Action::Setting(place(list, 3), [-1.0, 0.0, 3.5][rng.below(3)]),
        29..31 => Action::Tracks(list, random_tracks(rng)),
        _ => Action::Update,
    }
}

fn random_game(rng: &mut Rng) -> Game {
    let mut actions = vec![
        Action::Startup,
        Action::Files(random_files(rng), 0.0, 1.0),
        Action::Channel(7),
    ];
    if rng.below(2) == 0 {
        for list in 0..3 {
            actions.push(Action::Tracks(list, random_tracks(rng)));
            actions.push(Action::Setting(place(list, 2), rng.below(2) as f32));
            actions.push(Action::Setting(place(list, 3), rng.below(2) as f32 - 1.0));
        }
        actions.push(Action::Setting(1, rng.below(3) as f32));
    }
    actions.extend((0..rng.below(60)).map(|_| random_action(rng)));
    Game {
        dedicated: rng.below(30) == 0,
        arguments: [vec![c"engine"], vec![c"engine", c"-nocdaudio"]]
            [usize::from(rng.below(30) == 0)]
        .clone(),
        seed: rng.bits() as u32,
        actions,
    }
}

/// What was printed, but without the numbers of lines.
fn printed() -> String {
    let text = String::from_utf8_lossy(&console()).into_owned();
    let mut parts = text.split(": src string");
    let mut result = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        result.truncate(result.trim_end_matches(|c: char| c.is_ascii_digit()).len());
        result += ": src string";
        result += part;
    }
    result
}

/// The command and the settings of a version, which stay the same.
struct Console {
    command: unsafe extern "C" fn(*mut c_void),
    settings: Vec<*mut c_void>,
}

/// Makes a version ready.
fn prepare(version: Version) -> Console {
    let list = [c"engine".as_ptr(), std::ptr::null()];
    // SAFETY: a list with one argument, which is only used here, and C strings.
    unsafe {
        oracle_set_connection(0, false);
        oracle_set_arguments(1, list.as_ptr());
        assert_eq!((version.init)(), 0);
        let find = |name: &CString| oracle_find_setting(name.as_ptr());
        let settings: Vec<_> = setting_names().iter().map(find).collect();
        oracle_set_arguments(0, list[1..].as_ptr().cast());
        assert!(settings.iter().all(|setting| !setting.is_null()));
        Console {
            command: oracle_known_command(c"cd".as_ptr()),
            settings,
        }
    }
}

/// Plays a game with one version. Returns what each action printed.
fn run(game: &Game, version: Version, engine: &Console) -> Vec<String> {
    let (command, settings) = (engine.command, &engine.settings);
    let mut arguments: Vec<_> = game.arguments.iter().map(|word| word.as_ptr()).collect();
    arguments.push(std::ptr::null());
    let mut results = Vec::new();
    console();
    // SAFETY: there is only one test that uses the player. All texts and lists stay until the
    // end, when the settings get their first text again.
    unsafe {
        oracle_set_connection(c_int::from(game.dedicated), false);
        oracle_set_arguments(arguments.len() as c_int - 1, arguments.as_ptr());
        srand(game.seed);
        let result = (version.init)();
        results.push(printed() + &format!("{result}"));
        for action in &game.actions {
            let mut result = String::new();
            match action {
                Action::Command(words) => {
                    let words: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
                    oracle_try_command(command, words.len() as c_int, words.as_ptr());
                }
                Action::Play(track, looping) => (version.play)(*track, *looping),
                Action::Stop => (version.stop)(),
                Action::Pause => (version.pause)(),
                Action::Resume => (version.resume)(),
                Action::Update => (version.update)(),
                Action::Position => result = format!("{:?}", (version.position)()),
                Action::Startup => result = format!("{}", (version.startup)()),
                Action::Shutdown => (version.shutdown)(),
                Action::Files(names, position, volume) => {
                    oracle_set_music(names.as_ptr(), *position, *volume);
                }
                Action::Channel(channel) => oracle_set_video_channel(*channel),
                Action::Setting(number, value) => oracle_change_value(settings[*number], *value),
                Action::Tracks(list, text) => {
                    oracle_change_text(settings[place(*list, 0)], text.as_ptr());
                }
            }
            results.push(printed() + &result);
        }
        // Everything that is remembered.
        let words = [c"cd".as_ptr(), c"info".as_ptr()];
        oracle_try_command(command, 2, words.as_ptr());
        let words = [c"cd".as_ptr(), c"remap".as_ptr()];
        oracle_try_command(command, 2, words.as_ptr());
        results.push(printed());
        for list in 0..LISTS {
            oracle_change_text(settings[place(list, 0)], c"".as_ptr());
        }
        oracle_set_arguments(0, const { &[std::ptr::null()] }.as_ptr());
    }
    results
}

#[test]
fn players_match() {
    let engines = VERSIONS.map(prepare);
    console();
    for (a, b) in engines[0].settings.iter().zip(&engines[1].settings) {
        // SAFETY: settings that exist.
        assert!(unsafe { oracle_same_setting(*a, *b) });
    }
    let mut rng = Rng(64);
    let mut count = BTreeMap::new();
    for number in 0..40_000 {
        let game = random_game(&mut rng);
        let c = run(&game, VERSIONS[0], &engines[0]);
        let rust = run(&game, VERSIONS[1], &engines[1]);
        for (i, (c, rust)) in c.iter().zip(&rust).enumerate() {
            let action = i.checked_sub(1).and_then(|i| game.actions.get(i));
            assert!(c == rust, "game {number}, {action:?}: {c}\nand {rust}");
            for text in [
                "debug: BGM track one playing",
                "debug: BGM track 3 playing",
                "Could not load BGM track 3.",
                "Could not load BGM track five.",
                "Bad track number 0",
                "exists sound/cdtracks/track007.wav",
                "exists music/cdtracks/track07.ogg",
                "exists music/cdtracks/two.ogg",
                "exists sound/cdtracks/track2147483647.wav",
                "exists -1\n",
                "flags 20,",
                "flags 22,",
                "flag 8 to 1",
                "flag 8 to 0",
                "volume to ",
                "stop channel 7\n",
                "place of channel 1000",
                "music_playlist_current0 to 0.0",
                "music_playlist_current1 to 1.0",
                "music_playlist_sampleposition2 to 12.75",
                "music_playlist_sampleposition2 to 0.0",
                "CDAudio_StartPlaylist:: src string",
                "CD_f:: src string",
                "Currently playing track 0",
                "Currently looping track 44",
                "Paused looping",
                "Volume is 0.75",
                "Can't get CD volume",
                "  7 -> two",
                "CD commands",
                "CD Audio Initialized\n0",
                "command cd for 5",
                "start video",
            ] {
                *count.entry(text).or_insert(0) += usize::from(c.contains(text));
            }
        }
        assert_eq!(c.len(), rust.len());
    }
    println!("{count:?}");
    assert!(count.values().all(|&count| count > 100));
}
