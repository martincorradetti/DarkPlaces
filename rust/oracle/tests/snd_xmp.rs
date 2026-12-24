//! `snd_xmp.c` against its Rust replacement: the same sounds, messages and samples, and the
//! same calls to the library, which is made up, or the real one if this machine has it.

use std::ffi::{CStr, c_char, c_int};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::snd_wav::wav_fetcher;
use dp_ffi::snd_xmp::*;
use dp_ffi::sound::{Channel, Format, Sfx};
use dp_oracle::cap_ogg::oracle_set_encoder;
use dp_oracle::files::oracle_set_arguments;
use dp_oracle::snd_ogg::{oracle_open_libraries, oracle_set_library};
use dp_oracle::{Rng, console, snd_xmp::*, sound::*};

/// The library is the same for all threads, so only one test uses it at a time.
static ENGINE: Mutex<()> = Mutex::new(());

const BUFFER: i32 = 65536;

#[test]
fn layouts_match() {
    let mut c = [0; 64];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_tuner_layout(c.as_mut_ptr()) };
    let rust = [
        offset_of!(Module, kind),
        offset_of!(Module, patterns),
        offset_of!(Module, tracks),
        offset_of!(Module, channels),
        offset_of!(Module, instruments),
        offset_of!(Module, samples),
        offset_of!(Module, speed),
        offset_of!(Module, beats_per_minute),
        offset_of!(Module, length),
        offset_of!(Module, restart),
        offset_of!(Module, volume),
        size_of::<ModuleInfo>(),
        offset_of!(ModuleInfo, volume_scale),
        offset_of!(ModuleInfo, module),
        offset_of!(ModuleInfo, comment),
        offset_of!(ModuleInfo, sequence_count),
        offset_of!(ModuleInfo, sequences),
        size_of::<ModuleSound>(),
        size_of::<ModuleChannel>(),
    ];
    assert_eq!(c[..count], rust);
}

/// A version of the file.
#[derive(Clone, Copy)]
struct Version {
    open: unsafe extern "C" fn() -> bool,
    close: unsafe extern "C" fn(),
    load: unsafe extern "C" fn(*const c_char, *mut Sfx) -> bool,
}

const VERSIONS: [Version; 2] = [
    Version {
        open: c_XMP_OpenLibrary,
        close: c_XMP_CloseLibrary,
        load: c_XMP_LoadModFile,
    },
    Version {
        open: XMP_OpenLibrary,
        close: XMP_CloseLibrary,
        load: XMP_LoadModFile,
    },
];

fn messages() -> String {
    String::from_utf8_lossy(&console()).into_owned()
}

/// A file for the made-up library.
fn tune(seed: u32, parts: i32, failing: i32, size: usize) -> Vec<u8> {
    let mut file = b"TUNE".to_vec();
    file.extend(seed.to_ne_bytes());
    file.extend(parts.to_ne_bytes());
    file.extend(failing.to_ne_bytes());
    file.resize(16 + size, 0x5A);
    file
}

const PLAIN: [*const c_char; 2] = [c"darkplaces".as_ptr(), std::ptr::null()];
const UNWANTED: [*const c_char; 3] = [c"darkplaces".as_ptr(), c"-noxmp".as_ptr(), std::ptr::null()];

/// Opening and closing the library, whether it is there, too old, or not wanted.
#[test]
fn libraries_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(330);
    let (mut opened, mut old, mut unwanted, mut missing) = (0, 0, 0, 0);
    let file = tune(1, -1, 0, 0);
    // SAFETY: only this test uses the library now, and the arguments and the file exist
    // until they are replaced.
    unsafe {
        for version in VERSIONS {
            (version.close)();
        }
        console();
        assert_eq!(oracle_open_libraries(), 0);
        oracle_set_encoder(0, -1, 0, false, false);
        oracle_set_sound_file(file.as_ptr(), file.len());
        for _ in 0..20_000 {
            let program = if rng.below(4) == 0 {
                &UNWANTED[..]
            } else {
                &PLAIN[..]
            };
            oracle_set_arguments(program.len() as c_int - 1, program.as_ptr());
            oracle_set_library([0, 4, 4, 4][rng.below(4)]);
            let number = [0x04_01_ff, 0x04_02_00, 0x04_06_00, 0x05_00_00][rng.below(4)];
            oracle_set_loading_messages(rng.below(3) as c_int);
            let action = rng.below(5);
            let run = |version: Version| {
                let before = oracle_open_libraries();
                let mut sfx = new_sound("a.xm");
                oracle_set_tuner(number, 100);
                let result = match action {
                    0 | 1 => (version.open)(),
                    2 => (version.load)(c"a.xm".as_ptr(), &mut sfx),
                    3 => {
                        // Loaded already.
                        sfx.fetcher = &raw const wav_fetcher;
                        (version.load)(c"a.xm".as_ptr(), &mut sfx)
                    }
                    _ => {
                        (version.close)();
                        false
                    }
                };
                if action == 2 && result {
                    (*sfx.fetcher).freesfx.unwrap()(&mut sfx);
                }
                (result, messages(), oracle_open_libraries() - before)
            };
            let c = run(VERSIONS[0]);
            assert_eq!(c, run(VERSIONS[1]));
            opened += usize::from(c.2 == 1);
            old += usize::from(c.1.contains("incompatible"));
            unwanted += usize::from(action < 2 && !c.0 && c.1.is_empty());
            missing += usize::from(action < 2 && !c.0 && c.1.contains("load"));
        }
        for version in VERSIONS {
            (version.close)();
        }
        console();
        assert_eq!(oracle_open_libraries(), 0);
        oracle_set_sound_file(std::ptr::null(), 0);
        oracle_set_arguments(0, std::ptr::null());
    }
    println!("{opened} opened, {old} too old, {unwanted} unwanted, {missing} missing");
    assert!(opened > 1_000 && old > 500 && unwanted > 500 && missing > 1_000);
}

/// What happens with a sound that was loaded.
#[derive(Clone, Copy, Debug)]
enum Action {
    /// A channel gets samples: the first one, and how many for each side.
    Fetch(usize, c_int, c_int),
    /// The channel stops.
    Stop(usize),
}

/// Everything that can be observed after a file was loaded.
#[derive(Debug, PartialEq)]
struct Outcome {
    loaded: bool,
    messages: String,
    /// The length and the start of the loop.
    lengths: [u32; 2],
    format: Format,
    flags: u32,
    memsize: usize,
    /// The factor and the peak.
    volume: [f32; 2],
    /// What each action has written, as bits, and one more number.
    fetched: Vec<Vec<u32>>,
    /// How many blocks of memory there are after loading.
    blocks: c_int,
    /// How many players weren't freed.
    players: c_int,
}

/// Loads a file and plays it. The library can only make so many players.
fn load(file: &[u8], players: c_int, actions: &[Action], version: Version) -> Outcome {
    let mut sfx = new_sound("test/sound.wav");
    sfx.flags = 0b1001;
    sfx.memsize = 1000;
    sfx.volume_mult = 0.25;
    sfx.volume_peak = 0.75;
    let sfx = &raw mut sfx;
    // SAFETY: a complete sound and channels, which are only used here. There is space for the
    // samples.
    unsafe {
        let before = oracle_allocations();
        let known = oracle_set_tuner(0x04_06_00, players);
        oracle_set_sound_file(file.as_ptr(), file.len());
        let name = c"sound/test/sound.xm".as_ptr();
        let loaded = (version.load)(name, sfx);
        let mut outcome = Outcome {
            loaded,
            messages: messages(),
            lengths: [(*sfx).total_length, (*sfx).loopstart],
            format: (*sfx).format,
            flags: (*sfx).flags,
            memsize: (*sfx).memsize,
            volume: [(*sfx).volume_mult, (*sfx).volume_peak],
            fetched: Vec::new(),
            blocks: oracle_allocations() - before,
            players: 0,
        };
        if loaded {
            // Nothing happens the second time.
            assert!((version.load)(name, sfx) && console().is_empty());
            let fetcher = &*(*sfx).fetcher;
            let mut channels: [Channel; 2] = std::mem::zeroed();
            for action in actions {
                match *action {
                    Action::Fetch(channel, first, count) => {
                        let size = count as usize * usize::from(outcome.format.channels);
                        let mut samples = vec![9.0_f32; size + 1];
                        fetcher.getsamplesfloat.unwrap()(
                            &raw mut channels[channel],
                            sfx,
                            first,
                            count,
                            samples.as_mut_ptr(),
                        );
                        assert_eq!(samples.last(), Some(&9.0));
                        let bits = samples.iter().map(|sample| sample.to_bits());
                        outcome.fetched.push(bits.collect());
                    }
                    Action::Stop(channel) => {
                        fetcher.stopchannel.unwrap()(&raw mut channels[channel]);
                        // The engine does this.
                        channels[channel].fetcher_data = std::ptr::null_mut();
                    }
                }
                outcome.messages += &messages();
            }
            for channel in &mut channels {
                fetcher.stopchannel.unwrap()(channel);
            }
            fetcher.freesfx.unwrap()(sfx);
        } else {
            assert!((*sfx).fetcher.is_null() && (*sfx).fetcher_data.is_null());
        }
        outcome.messages += &messages();
        assert_eq!(oracle_allocations(), before);
        outcome.players = oracle_set_tuner(0x04_06_00, 1 << 30) - known;
        oracle_set_sound_file(std::ptr::null(), 0);
        outcome
    }
}

/// Compares both versions. If a file can't be played, C doesn't free the player.
fn compare(file: &[u8], players: c_int, actions: &[Action], can_play: bool) -> Outcome {
    let [mut c, mut rust] = VERSIONS.map(|version| load(file, players, actions, version));
    assert_eq!(rust.players, 0);
    if !can_play {
        for outcome in [&mut c, &mut rust] {
            let ends = |line: &&str| {
                ["end", "release", "free"]
                    .iter()
                    .any(|word| line.starts_with(word))
            };
            let rest = outcome.messages.lines().filter(|line| !ends(line));
            outcome.messages = rest.map(|line| format!("{line}\n")).collect();
            outcome.players = 0;
        }
    }
    if c != rust {
        // Everything at once would be hard to read.
        for (c, rust) in c.messages.lines().zip(rust.messages.lines()) {
            assert_eq!(c, rust);
        }
        for (i, (c, rust)) in c.fetched.iter().zip(&rust.fetched).enumerate() {
            let place = c.iter().zip(rust).position(|(c, rust)| c != rust);
            assert_eq!(place, None, "different samples in {i}: {actions:?}");
        }
        (c.fetched, rust.fetched) = Default::default();
        assert_eq!(c, rust);
    }
    c
}

/// Which parts a channel plays: mostly one after the other, sometimes with a jump. `size` is how many bytes a frame has.
fn some_actions(rng: &mut Rng, size: i32) -> Vec<Action> {
    let most = BUFFER / size;
    let mut next = [0_i32; 2];
    let mut actions = Vec::new();
    for _ in 0..rng.below(30) {
        let channel = usize::from(rng.below(5) == 0);
        let next = &mut next[channel];
        if rng.below(25) == 0 {
            actions.push(Action::Stop(channel));
            *next = 0;
        }
        if rng.below(8) == 0 {
            *next = match rng.below(3) {
                0 => rng.below(100_000) as i32,
                1 => (*next + rng.below(20) as i32 - 10).max(0),
                _ => 0,
            };
        }
        let count = match rng.below(12) {
            0 => rng.below(3) as i32,
            1 => most - [0, 0, 1, 2][rng.below(4)],
            2 => rng.below(most as usize) as i32,
            _ => most.min(1 + rng.below(4096) as i32),
        };
        actions.push(Action::Fetch(channel, *next, count));
        // The mixer asks for some samples twice.
        *next = (*next + count - rng.below(3) as i32).max(0);
    }
    actions
}

/// Runs `test` while both versions have opened a library. Returns whether it is there.
fn with_library(kind: c_int, test: impl FnOnce()) -> bool {
    // SAFETY: the callers have the lock, and the arguments are constants.
    unsafe {
        oracle_set_arguments(1, PLAIN.as_ptr());
        oracle_set_library(kind);
        oracle_set_encoder(0, -1, 0, false, false);
        oracle_set_tuner(0x04_06_00, 0);
        let opened = VERSIONS.map(|version| (version.open)());
        assert_eq!(opened[0], opened[1]);
        console();
        if opened[0] {
            test();
        }
        for version in VERSIONS {
            (version.close)();
        }
        console();
        oracle_set_mixer(48000, 2, 2);
        oracle_set_arguments(0, std::ptr::null());
        opened[0]
    }
}

#[test]
fn sounds_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(331);
    let mut kinds = std::collections::BTreeMap::new();
    let mut count = |kind: &'static str, happened: bool| {
        *kinds.entry(kind).or_insert(0) += usize::from(happened);
    };
    with_library(4, || {
        for i in 0..12_000 {
            let one_in = |rng: &mut Rng, chance| rng.below(chance) == 0;
            let rate = [8000, 48000, 44100, 49170, 49171, 96000, 3999, 4000][rng.below(8)];
            let width = [2, 2, 2, 4][rng.below(4)];
            let channels = 1 + [0, 1, 1, 1, rng.below(8) as i32][rng.below(5)];
            let failing = if one_in(&mut rng, 20) {
                1 + rng.below(3) as i32
            } else {
                0
            };
            let ends = one_in(&mut rng, 4);
            let parts = if ends { rng.below(6) as i32 } else { -1 };
            let size = rng.below(3000);
            let mut file = tune(rng.bits() as u32, parts, failing, size);
            if one_in(&mut rng, 30) {
                file.truncate(rng.below(17));
            }
            let actions = some_actions(&mut rng, width * channels);
            let players = if one_in(&mut rng, 20) {
                rng.below(3) as c_int
            } else {
                1000
            };
            // SAFETY: only one test uses the settings at a time.
            unsafe {
                oracle_set_loading_messages(i % 4);
                oracle_set_mixer(rate, width, channels);
            }
            // Only this step is left out for some formats.
            let can_play = failing == 0 || (failing == 2 && channels != 2);
            let outcome = compare(&file, players, &actions, can_play);

            let has = |text| outcome.messages.contains(text);
            count("damaged", has("error while trying"));
            count("no player", has("error creating"));
            count("streamed", outcome.loaded);
            count("described", has("Global Volume"));
            count("can't be played", !can_play && outcome.loaded);
            count("four bytes", width == 4 && outcome.fetched.len() > 5);
            count("many channels", channels > 2 && outcome.fetched.len() > 5);
            count("ended", outcome.loaded && has(", 0 left\n"));
            let silent = |samples: &Vec<u32>| samples.len() > 9 && samples[..9] == [0; 9];
            count("silent", outcome.fetched.iter().any(silent));
            let large = |action: &Action| matches!(action, Action::Fetch(_, _, 8000..));
            count("large", outcome.loaded && actions.iter().any(large));
            let is_untouched = |samples: &Vec<u32>| samples[0] == 9.0_f32.to_bits();
            count("untouched", outcome.fetched.iter().any(is_untouched));
            count(
                "limited",
                outcome.loaded && outcome.format.speed != rate as u32,
            );
        }
    });
    // The comparison is only worth something if these happened.
    println!("{kinds:?}");
    assert_eq!(kinds.len(), 12);
    for (kind, count) in kinds {
        assert!(count > 100, "{kind}: {count}");
    }
}

/// A module with four channels, two patterns and two short samples, as ProTracker writes it.
fn module(rng: &mut Rng) -> Vec<u8> {
    let mut file = b"a made-up song\0\0\0\0\0\0".to_vec();
    let lengths = [200_u16, 60];
    for i in 0..31 {
        file.extend([0; 22]);
        let length = lengths.get(i).copied().unwrap_or(0);
        file.extend(length.to_be_bytes());
        // The tuning, the volume, and what is repeated.
        file.extend([0, 64, 0, 0]);
        file.extend((length / 2).max(1).to_be_bytes());
    }
    file.extend([2, 127]);
    file.extend((0..128).map(|i| u8::from(i == 1)));
    file.extend(b"M.K.");
    for _ in 0..2 * 64 * 4 {
        let period = [0, 0, 428, 381, 339, 320, 285, 254_u16][rng.below(8)];
        let sample = if period > 0 { 1 + rng.below(2) } else { 0 } as u8;
        file.extend([(period >> 8) as u8, period as u8, sample << 4, 0]);
    }
    file.extend((0..260 * 2).map(|i| (f64::from(i) * 0.2).sin().mul_add(100.0, 0.0) as i8 as u8));
    file
}

#[test]
fn real_modules_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(332);
    let mut loud = 0;
    let available = with_library(3, || {
        for i in 0..200 {
            let mut file = module(&mut rng);
            if i % 10 == 9 {
                file.truncate(rng.below(1000));
            }
            let (width, channels) = [(2, 2), (2, 1), (2, 6), (4, 2)][rng.below(4)];
            let actions = some_actions(&mut rng, width * channels);
            // SAFETY: only one test uses the settings at a time.
            unsafe {
                oracle_set_loading_messages(i % 4);
                oracle_set_mixer([44100, 48000, 96000][rng.below(3)], width, channels);
            }
            let outcome = compare(&file, 0, &actions, true);
            assert!(outcome.loaded || i % 10 == 9, "{}", outcome.messages);
            let is_loud = |sample: &u32| f32::from_bits(*sample).abs() > 0.05;
            loud += usize::from((outcome.fetched.iter().flatten()).any(is_loud));
        }
    });
    if available {
        println!("{loud} modules can be heard");
        assert!(loud > 100);
    } else {
        println!("this machine has no libxmp");
    }
}

/// Only a string for the console.
#[test]
fn versions_are_named() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    for (version, text) in VERSIONS.into_iter().flat_map(|version| {
        let expected: [&CStr; 2] = [c"version 4.6.0 (0x040600)", c"version 4.6.0, not loading"];
        expected.map(|text| (version, text))
    }) {
        // SAFETY: this has the lock, and the arguments are constants.
        unsafe {
            oracle_set_arguments(1, PLAIN.as_ptr());
            oracle_set_library(4);
            oracle_set_encoder(0, -1, 0, false, false);
            oracle_set_loading_messages(1);
            let is_old = text.to_bytes().ends_with(b"loading");
            oracle_set_tuner(if is_old { 0x04_01_00 } else { 0x04_06_00 }, 0);
            console();
            assert_eq!((version.open)(), !is_old);
            assert!(messages().contains(text.to_str().unwrap()));
            (version.close)();
            oracle_set_arguments(0, std::ptr::null());
        }
    }
}
