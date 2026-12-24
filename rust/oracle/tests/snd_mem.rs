//! `snd_mem.c` against its Rust replacement: the same files in the same order, the same
//! messages, and the same buffers.

use std::ffi::{CString, c_int, c_uint, c_void};
use std::sync::{Mutex, PoisonError};

use dp_ffi::snd_mem::{S_LoadSound, Snd_CreateRingBuffer};
use dp_ffi::snd_wav::wav_fetcher;
use dp_ffi::sound::{Format, RenderBuffer, Sfx};
use dp_oracle::snd_ogg::{MadeUp, open_made_up};
use dp_oracle::{Rng, console, files::with_files, sound::*};

/// The settings are the same for all threads, so only one test uses them at a time.
static ENGINE: Mutex<()> = Mutex::new(());

/// The smallest WAV file with a sample.
const WAVE: &[u8] = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x11\x2b\0\0\x11\x2b\0\0\x01\0\x08\0data\x02\0\0\0\x90\x20";

/// Everything that can be observed after a sound was loaded, or not.
#[derive(Debug, PartialEq)]
struct Outcome {
    loaded: bool,
    messages: String,
    /// The files, the loading screen and the state of the sound at each step are in the
    /// messages. This is its state in the end.
    flags: c_uint,
    peak: u32,
    length: c_uint,
    /// 0 if there is no fetcher, 1 for that of WAV files.
    fetcher: usize,
    has_data: bool,
    blocks: c_int,
}

/// Loads a copy of the sound.
fn load(
    function: unsafe extern "C" fn(*mut Sfx, bool) -> bool,
    sound: &Sfx,
    complain: bool,
) -> Outcome {
    // SAFETY: a complete sound that is only used here. Its data is only freed if it comes
    // from the engine's memory.
    unsafe {
        let mut sfx = std::ptr::read(sound);
        let sfx = &raw mut sfx;
        let before = oracle_allocations();
        let loaded = function(sfx, complain);
        let fetcher = (*sfx).fetcher;
        let is_wave = fetcher == &raw const wav_fetcher || fetcher == &raw const c_wav_fetcher;
        let outcome = Outcome {
            loaded,
            messages: String::from_utf8(console()).unwrap(),
            flags: (*sfx).flags,
            peak: (*sfx).volume_peak.to_bits(),
            length: (*sfx).total_length,
            fetcher: if is_wave { 1 } else { fetcher as usize },
            has_data: !(*sfx).fetcher_data.is_null(),
            blocks: oracle_allocations() - before,
        };
        if is_wave && outcome.blocks > 0 {
            (*fetcher).freesfx.unwrap()(sfx);
        }
        outcome
    }
}

/// Compares both versions, with and without support for modules.
fn compare(sound: &Sfx, complain: bool) -> Outcome {
    // SAFETY: only one test runs at a time.
    unsafe { oracle_set_sound(true, false) };
    let c = load(plain_S_LoadSound, sound, complain);
    assert_eq!(c, load(S_LoadSound, sound, complain));
    assert!(!c.messages.contains("module of"));
    // SAFETY: as above.
    unsafe { oracle_set_sound(true, true) };
    let c = load(c_S_LoadSound, sound, complain);
    assert_eq!(c, load(S_LoadSound, sound, complain));
    c
}

/// A name of up to 127 characters, like those that the engine accepts.
fn some_name(rng: &mut Rng) -> String {
    let mut name = String::new();
    name += ["", "", "", "sound/", "SOUND/", "sOund/", "sound", "soung/"][rng.below(8)];
    let extension = [
        ".wav", ".wav", ".wav", ".WAV", ".wAv", ".ogg", ".OGG", ".Ogg", ".mod", ".wa", "wav",
        "ogg", "", ".wavx", ".owg",
    ][rng.below(15)];
    let length = match rng.below(4) {
        0 => rng.below(4),
        1 => rng.below(128),
        // About as long as possible.
        2 => 127 - rng.below(10),
        _ => rng.below(20),
    };
    while name.len() + extension.len() < length {
        name.push(['a', 'W', '/', '.', '_', ' ', '%', 'é'][rng.below(8)]);
    }
    name += extension;
    while name.len() > 127 {
        name.pop();
    }
    name
}

/// The file names that could be tried for a sound, and some that never are.
fn some_files<'a>(
    rng: &mut Rng,
    name: &str,
    compressed: &'a [u8],
) -> Vec<(CString, Option<&'a [u8]>)> {
    let mut files: Vec<(CString, Option<&[u8]>)> = Vec::new();
    for folder in ["sound/", ""] {
        let place = format!("{folder}{name}");
        let mut places = vec![place.clone()];
        if let Some(start) = place.len().checked_sub(3) {
            if place.is_char_boundary(start) {
                places.push(format!("{}ogg", &place[..start]));
                places.push(format!("{}OGG", &place[..start]));
            }
        }
        for place in places {
            if rng.below(4) == 0 && !files.iter().any(|(name, _)| name.to_str() == Ok(&place)) {
                let contents = [WAVE, WAVE, b"X damaged", compressed][rng.below(4)];
                files.push((CString::new(place).unwrap(), Some(contents)));
            }
        }
    }
    files
}

#[test]
fn sounds_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    open_made_up();
    let compressed = MadeUp::SHORT.file(None);
    let mut rng = Rng(300);
    // Loaded at the first to the fourth attempt, by each of the loaders.
    let mut attempts = [0; 4];
    let mut loaders = [0; 3];
    let (mut missing, mut complaints, mut longest) = (0, 0, 0);
    for i in 0..200_000 {
        let name = some_name(&mut rng);
        let mut sound = new_sound(&name);
        sound.flags = (rng.below(16) as c_uint) & !Sfx::FILEMISSING;
        sound.volume_peak = [0.0, 0.75][rng.below(2)];
        // SAFETY: only one test runs at a time.
        unsafe { oracle_set_loading_messages(i % 3) };
        let files = some_files(&mut rng, &name, &compressed);
        let files: Vec<_> = files
            .iter()
            .map(|(n, data)| (n.as_c_str(), *data))
            .collect();
        let complain = rng.below(2) == 0;
        let outcome = with_files(&files, || compare(&sound, complain));

        // The files that were tried, and what happened after the last one.
        let lines: Vec<_> = outcome.messages.lines().collect();
        let is_file = |line: &str| line.starts_with("file ") || line.starts_with("module of");
        let tried = lines.iter().filter(|line| is_file(line)).count();
        if outcome.loaded {
            attempts[tried - 1] += 1;
            let last = lines.iter().rposition(|line| is_file(line)).unwrap();
            let loader = if lines[last].starts_with("module of") {
                2
            } else {
                // The library says what it is asked for.
                usize::from(lines[last..].contains(&"total -1"))
            };
            loaders[loader] += 1;
        } else {
            missing += 1;
            assert_ne!(outcome.flags & Sfx::FILEMISSING, 0);
            let complained = outcome.messages.contains("Failed to load");
            assert_eq!(complained, complain);
            complaints += usize::from(complained);
        }
        longest += usize::from(name.len() == 127);
    }
    println!("{attempts:?} {loaders:?} {missing} {complaints} {longest}");
    // The comparison is only worth something if these happened.
    assert!(attempts.iter().all(|&count| count > 500), "{attempts:?}");
    assert!(loaders.iter().all(|&count| count > 5_000), "{loaders:?}");
    assert!(missing > 50_000 && complaints > 20_000 && longest > 1_000);
}

/// Sounds for which nothing is done.
#[test]
fn nothing_is_loaded_twice() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut loaded = new_sound("a.wav");
    loaded.volume_peak = 0.75;
    loaded.fetcher = &raw const wav_fetcher;
    // Being loaded counts more than not being found.
    loaded.flags = Sfx::FILEMISSING;
    let mut missing = new_sound("a.wav");
    missing.volume_peak = 0.75;
    missing.flags = Sfx::FILEMISSING;
    let mut new = new_sound("a.wav");
    new.volume_peak = 0.75;
    for (sound, buffer, expected) in [
        (&loaded, true, true),
        (&loaded, false, true),
        (&missing, true, false),
        (&missing, false, false),
        (&new, false, false),
    ] {
        // SAFETY: only one test runs at a time.
        unsafe {
            oracle_set_loading_messages(1);
            oracle_set_sound(buffer, true);
        }
        let c = with_files(&[(c"sound/a.wav", Some(WAVE))], || {
            let c = load(c_S_LoadSound, sound, true);
            assert_eq!(c, load(S_LoadSound, sound, true));
            c
        });
        assert_eq!(c.loaded, expected);
        assert_eq!(c.messages, "");
        assert_eq!(c.peak, 0.75_f32.to_bits());
    }
    // SAFETY: as above.
    unsafe { oracle_set_sound(true, true) };
}

/// The names of the files and what is around them, written down once.
#[test]
fn one_sound_in_detail() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    open_made_up();
    // SAFETY: only one test runs at a time.
    unsafe { oracle_set_loading_messages(1) };
    let outcome = compare(&new_sound("a.wav"), true);
    // On Windows, C prints all digits of these numbers.
    assert_eq!(
        outcome.messages.replace(".0000000000000p", "p"),
        "loading sound a.wav\n\
         loading a.wav, 0x1p+0 {\n\
         file sound/a.wav\n\
         file sound/a.ogg\n\
         file a.wav\n\
         file a.ogg\n\
         ^1Failed to load sound \"a.wav\"\n\
         } redraw 0\n"
    );
}

type Create = unsafe extern "C" fn(*const Format, c_uint, *mut c_void) -> *mut RenderBuffer;

/// What is in a new buffer, the size of its memory, and how many blocks there are.
fn create(function: Create, format: &Format, frames: c_uint, memory: *mut c_void) -> [usize; 9] {
    // SAFETY: nothing here writes to the memory, and what is new is freed.
    unsafe {
        let before = oracle_allocations();
        let ringbuffer = function(format, frames, memory);
        let blocks = (oracle_allocations() - before) as usize;
        if ringbuffer.is_null() {
            return [blocks; 9];
        }
        let new = &*ringbuffer;
        let size = oracle_last_allocation();
        let result = [
            blocks,
            size,
            new.format.speed as usize,
            new.format.width.into(),
            new.format.channels.into(),
            // The address of new memory is always different.
            if memory.is_null() {
                usize::from(!new.ring.is_null())
            } else {
                new.ring as usize
            },
            new.maxframes as usize,
            new.startframe as usize,
            new.endframe as usize,
        ];
        if memory.is_null() {
            _Mem_Free(new.ring.cast(), c"test".as_ptr(), 0);
        }
        _Mem_Free(ringbuffer.cast(), c"test".as_ptr(), 0);
        assert_eq!(oracle_allocations(), before);
        result
    }
}

#[test]
fn buffers_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(301);
    let mut memory = 0_u64;
    let memory = (&raw mut memory).cast::<c_void>();
    let (mut refused, mut empty, mut given) = (0, 0, 0);
    for _ in 0..20_000 {
        let format = Format {
            speed: match rng.below(4) {
                0 => [0, 1, 2, 3, c_uint::MAX][rng.below(5)],
                1 => 8000 + rng.below(190_000) as c_uint,
                _ => [8000, 11025, 22050, 44100, 48000, 96000, 192_000][rng.below(7)],
            },
            width: [1, 2, 4, 0][rng.below(4)],
            channels: rng.below(9) as u16,
        };
        let frames = [0, 0, 1, rng.below(5000) as c_uint][rng.below(4)];
        let memory = if rng.below(3) == 0 {
            memory
        } else {
            std::ptr::null_mut()
        };
        let c = create(c_Snd_CreateRingBuffer, &format, frames, memory);
        let rust = create(Snd_CreateRingBuffer, &format, frames, memory);
        assert_eq!(c, rust, "{format:?} {frames}");
        refused += usize::from(c == [0; 9]);
        empty += usize::from(memory.is_null() && c[5] == 0);
        given += usize::from(!memory.is_null() && c != [0; 9]);
    }
    assert!(
        refused > 1_000 && empty > 1_000 && given > 1_000,
        "{refused} {empty} {given}"
    );
}
