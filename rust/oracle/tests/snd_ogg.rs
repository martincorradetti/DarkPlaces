//! `snd_ogg.c` against its Rust replacement: the same sounds, messages and samples, and the
//! same calls to the library, which is made up, or the real one if this machine has it.

use std::ffi::{CStr, c_char, c_int};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_audio::ogg::Window;
use dp_ffi::snd_ogg::*;
use dp_ffi::snd_wav::wav_fetcher;
use dp_ffi::sound::{Channel, Format, Sfx};
use dp_oracle::files::oracle_set_arguments;
use dp_oracle::{Rng, console, snd_ogg::*, sound::*};

/// The settings and the library are the same for all threads, so only one test uses them at
/// a time.
static ENGINE: Mutex<()> = Mutex::new(());

#[test]
fn layouts_match() {
    let mut c = [0; 120];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_ogg_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Callbacks>(),
        offset_of!(Callbacks, read),
        offset_of!(Callbacks, seek),
        offset_of!(Callbacks, close),
        offset_of!(Callbacks, tell),
        size_of::<SyncState>(),
        offset_of!(SyncState, storage),
        offset_of!(SyncState, fill),
        offset_of!(SyncState, returned),
        offset_of!(SyncState, unsynced),
        offset_of!(SyncState, headerbytes),
        offset_of!(SyncState, bodybytes),
        size_of::<Info>(),
        offset_of!(Info, channels),
        offset_of!(Info, rate),
        offset_of!(Info, bitrate_upper),
        offset_of!(Info, bitrate_nominal),
        offset_of!(Info, bitrate_lower),
        offset_of!(Info, bitrate_window),
        offset_of!(Info, codec_setup),
        size_of::<StreamState>(),
        offset_of!(StreamState, body_storage),
        offset_of!(StreamState, body_fill),
        offset_of!(StreamState, body_returned),
        offset_of!(StreamState, lacing_vals),
        offset_of!(StreamState, granule_vals),
        offset_of!(StreamState, lacing_storage),
        offset_of!(StreamState, lacing_fill),
        offset_of!(StreamState, lacing_packet),
        offset_of!(StreamState, lacing_returned),
        offset_of!(StreamState, header),
        offset_of!(StreamState, header_fill),
        offset_of!(StreamState, e_o_s),
        offset_of!(StreamState, b_o_s),
        offset_of!(StreamState, serialno),
        offset_of!(StreamState, pageno),
        offset_of!(StreamState, packetno),
        offset_of!(StreamState, granulepos),
        size_of::<DspState>(),
        offset_of!(DspState, vi),
        offset_of!(DspState, pcm),
        offset_of!(DspState, pcmret),
        offset_of!(DspState, pcm_storage),
        offset_of!(DspState, pcm_current),
        offset_of!(DspState, pcm_returned),
        offset_of!(DspState, preextrapolate),
        offset_of!(DspState, eofflag),
        offset_of!(DspState, lW),
        offset_of!(DspState, W),
        offset_of!(DspState, nW),
        offset_of!(DspState, centerW),
        offset_of!(DspState, granulepos),
        offset_of!(DspState, sequence),
        offset_of!(DspState, glue_bits),
        offset_of!(DspState, time_bits),
        offset_of!(DspState, floor_bits),
        offset_of!(DspState, res_bits),
        offset_of!(DspState, backend_state),
        size_of::<PackBuffer>(),
        offset_of!(PackBuffer, endbit),
        offset_of!(PackBuffer, buffer),
        offset_of!(PackBuffer, ptr),
        offset_of!(PackBuffer, storage),
        size_of::<Block>(),
        offset_of!(Block, opb),
        offset_of!(Block, lW),
        offset_of!(Block, W),
        offset_of!(Block, nW),
        offset_of!(Block, pcmend),
        offset_of!(Block, mode),
        offset_of!(Block, eofflag),
        offset_of!(Block, granulepos),
        offset_of!(Block, sequence),
        offset_of!(Block, vd),
        offset_of!(Block, localstore),
        offset_of!(Block, localtop),
        offset_of!(Block, localalloc),
        offset_of!(Block, totaluse),
        offset_of!(Block, reap),
        offset_of!(Block, glue_bits),
        offset_of!(Block, time_bits),
        offset_of!(Block, floor_bits),
        offset_of!(Block, res_bits),
        offset_of!(Block, internal),
        size_of::<Comment>(),
        offset_of!(Comment, comment_lengths),
        offset_of!(Comment, comments),
        offset_of!(Comment, vendor),
        size_of::<VorbisFile>(),
        offset_of!(VorbisFile, seekable),
        offset_of!(VorbisFile, offset),
        offset_of!(VorbisFile, end),
        offset_of!(VorbisFile, oy),
        offset_of!(VorbisFile, links),
        offset_of!(VorbisFile, offsets),
        offset_of!(VorbisFile, dataoffsets),
        offset_of!(VorbisFile, serialnos),
        offset_of!(VorbisFile, pcmlengths),
        offset_of!(VorbisFile, vi),
        offset_of!(VorbisFile, vc),
        offset_of!(VorbisFile, pcm_offset),
        offset_of!(VorbisFile, ready_state),
        offset_of!(VorbisFile, current_serialno),
        offset_of!(VorbisFile, current_link),
        offset_of!(VorbisFile, bittrack),
        offset_of!(VorbisFile, samptrack),
        offset_of!(VorbisFile, os),
        offset_of!(VorbisFile, vd),
        offset_of!(VorbisFile, vb),
        offset_of!(VorbisFile, callbacks),
        size_of::<Source>(),
        size_of::<StreamedSound>(),
        size_of::<StreamedChannel>(),
    ];
    assert_eq!(c[..count], rust);
    // The buffer has 16,384 frames of 4 bytes.
    assert_eq!(size_of::<Window>(), 8 + 65536);
}

/// A version of the file.
#[derive(Clone, Copy)]
struct Version {
    open: unsafe extern "C" fn() -> bool,
    close: unsafe extern "C" fn(),
    load: unsafe extern "C" fn(*const c_char, *mut Sfx) -> bool,
}

const C: Version = Version {
    open: c_OGG_OpenLibrary,
    close: c_OGG_CloseLibrary,
    load: c_OGG_LoadVorbisFile,
};
const RUST: Version = Version {
    open: OGG_OpenLibrary,
    close: OGG_CloseLibrary,
    load: OGG_LoadVorbisFile,
};

fn messages() -> String {
    String::from_utf8(console()).unwrap()
}

/// Opening and closing the libraries, whether they are there or not.
#[test]
fn libraries_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let programs = [
        &[c"darkplaces".as_ptr(), std::ptr::null()][..],
        &[
            c"darkplaces".as_ptr(),
            c"-novorbis".as_ptr(),
            std::ptr::null(),
        ],
    ];
    let mut rng = Rng(320);
    let (mut opened, mut failed, mut unwanted) = (0, 0, 0);
    // SAFETY: only this test uses the library now, and the arguments exist until they are
    // replaced.
    unsafe {
        for version in [C, RUST] {
            (version.close)();
        }
        console();
        assert_eq!(oracle_open_libraries(), 0);
        for _ in 0..20_000 {
            let program = programs[usize::from(rng.below(4) == 0)];
            oracle_set_arguments(program.len() as c_int - 1, program.as_ptr());
            oracle_set_library([0, 1, 2, 2][rng.below(4)]);
            let file = MadeUp::SHORT.file(None);
            oracle_set_sound_file(file.as_ptr(), file.len());
            let action = rng.below(5);
            let run = |version: Version| {
                let before = oracle_open_libraries();
                let mut sfx = new_sound("a.ogg");
                oracle_set_openings(1);
                let result = match action {
                    0 | 1 => (version.open)(),
                    2 => (version.load)(c"a.ogg".as_ptr(), &mut sfx),
                    3 => {
                        // It only counts whether the library is there.
                        sfx.fetcher = &raw const wav_fetcher;
                        (version.load)(c"a.ogg".as_ptr(), &mut sfx)
                    }
                    _ => {
                        (version.close)();
                        false
                    }
                };
                if action == 2 {
                    _Mem_Free(sfx.fetcher_data, c"test".as_ptr(), 0);
                }
                (result, messages(), oracle_open_libraries() - before)
            };
            let c = run(C);
            assert_eq!(c, run(RUST));
            opened += usize::from(c.2 == 2);
            failed += usize::from(c.2 == 1);
            unwanted += usize::from(action < 2 && !c.0 && c.1.is_empty());
        }
        oracle_set_sound_file(std::ptr::null(), 0);
        oracle_set_arguments(0, std::ptr::null());
    }
    println!("{opened} {failed} {unwanted}");
    assert!(opened > 1_000 && failed > 500 && unwanted > 1_000);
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
    is_streamed: bool,
    /// The length and the start of the loop.
    lengths: [u32; 2],
    format: Format,
    flags: u32,
    memsize: usize,
    /// The factor and the peak, as bits.
    volume: [u32; 2],
    /// The samples, if all are in memory.
    stored: Vec<u8>,
    /// What each action has written, as bits, and one more number.
    fetched: Vec<Vec<u32>>,
    /// How many blocks of memory there are after loading, after the actions and in the end.
    blocks: [c_int; 3],
}

/// Loads a file and plays it. It can only be opened so many times.
fn load(file: &[u8], openings: c_int, actions: &[Action], version: Version) -> Outcome {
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
        assert_eq!(oracle_set_openings(openings), 0);
        oracle_set_sound_file(file.as_ptr(), file.len());
        let name = c"sound/test/sound.ogg".as_ptr();
        let loaded = (version.load)(name, sfx);
        let mut outcome = Outcome {
            loaded,
            messages: messages(),
            is_streamed: false,
            lengths: [(*sfx).total_length, (*sfx).loopstart],
            format: (*sfx).format,
            flags: (*sfx).flags,
            memsize: (*sfx).memsize,
            volume: [(*sfx).volume_mult.to_bits(), (*sfx).volume_peak.to_bits()],
            stored: Vec::new(),
            fetched: Vec::new(),
            blocks: [oracle_allocations() - before; 3],
        };
        if loaded {
            // Nothing happens the second time.
            assert!((version.load)(name, sfx) && console().is_empty());
            let fetcher = &*(*sfx).fetcher;
            let data: *const u8 = (*sfx).fetcher_data.cast();
            outcome.is_streamed = fetcher.stopchannel.is_some();
            if !outcome.is_streamed {
                let size = outcome.memsize - 1000;
                assert_eq!(data.is_null(), size == 0);
                if size > 0 {
                    assert_eq!(size, oracle_last_allocation());
                    outcome.stored = std::slice::from_raw_parts(data, size).to_vec();
                }
            }

            let mut channels: [Channel; 2] = std::mem::zeroed();
            for action in actions.iter().filter(|_| outcome.is_streamed) {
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
                        // How much memory the last channel needed.
                        outcome.messages += &format!("{} bytes\n", oracle_last_allocation());
                        fetcher.stopchannel.unwrap()(&raw mut channels[channel]);
                        // The engine does this.
                        channels[channel].fetcher_data = std::ptr::null_mut();
                    }
                }
                outcome.messages += &messages();
            }
            outcome.blocks[1] = oracle_allocations() - before;
            if let Some(stop) = fetcher.stopchannel {
                stop(&raw mut channels[0]);
                stop(&raw mut channels[1]);
            }
            fetcher.freesfx.unwrap()(sfx);
        } else {
            assert!((*sfx).fetcher.is_null() && (*sfx).fetcher_data.is_null());
        }
        outcome.messages += &messages();
        outcome.blocks[2] = oracle_allocations() - before;
        oracle_set_sound_file(std::ptr::null(), 0);
        assert_eq!(oracle_set_openings(0), 0);
        outcome
    }
}

/// Compares both versions.
fn compare(file: &[u8], openings: c_int, actions: &[Action]) -> Outcome {
    let c = load(file, openings, actions, C);
    let rust = load(file, openings, actions, RUST);
    if c != rust {
        // Everything at once would be hard to read.
        for (c, rust) in c.messages.lines().zip(rust.messages.lines()) {
            assert_eq!(c, rust);
        }
        for (i, (c, rust)) in c.fetched.iter().zip(&rust.fetched).enumerate() {
            let place = c.iter().zip(rust).position(|(c, rust)| c != rust);
            assert_eq!(place, None, "different samples in {i}: {actions:?}");
        }
        let short = |outcome: Outcome| Outcome {
            stored: Vec::new(),
            fetched: Vec::new(),
            ..outcome
        };
        assert_eq!(short(c), short(rust));
        panic!("different samples in memory");
    }
    assert_eq!(c.blocks[2], 0);
    c
}

/// A number as in a tag, or something else.
fn some_number(rng: &mut Rng, length: u32) -> String {
    match rng.below(12) {
        0 => [
            "", "abc", "nan", "-nan", "inf", "-inf", "1e400", " 7", "0x10", "-0",
        ][rng.below(10)]
        .to_owned(),
        1 => format!("-{}", rng.below(1000)),
        2 => format!("{}", rng.bits()),
        3 => format!("{:.3}", f64::from(length) + rng.signed() * 2.0),
        _ => format!("{:.2}", rng.below(length as usize + 10) as f64 * 1.05),
    }
}

fn some_tags(rng: &mut Rng, length: u32) -> Vec<String> {
    let mut tags = Vec::new();
    for tag in [
        "LOOP_START",
        "LOOP_END",
        "LOOP_LENGTH",
        "LOOPSTART",
        "LOOPEND",
        "LOOPLENGTH",
        "LOOPPOINT",
    ] {
        if rng.below(3) == 0 {
            tags.push(format!("{tag}={}", some_number(rng, length)));
        }
    }
    for (tag, most) in [
        ("REPLAYGAIN_TRACK_PEAK", 1.2),
        ("REPLAYGAIN_TRACK_GAIN", 14.0),
        ("TITLE", 1e10),
    ] {
        match rng.below(8) {
            0..4 => {}
            4 => tags.push(format!("{tag}={}", some_number(rng, length))),
            _ => {
                let number = rng.signed() * most;
                let number = if tag.ends_with('K') {
                    number.abs()
                } else {
                    number
                };
                tags.push(format!("{tag}={number:.6} dB"));
            }
        }
    }
    let swap = rng.below(tags.len() + 1);
    tags.rotate_left(swap);
    tags
}

/// Which parts a channel plays: mostly one after the other, sometimes with a jump.
fn some_actions(rng: &mut Rng, frames: u32) -> Vec<Action> {
    let mut next = [0_i64; 2];
    let mut actions = Vec::new();
    for _ in 0..rng.below(30) {
        let channel = usize::from(rng.below(5) == 0);
        let next = &mut next[channel];
        if rng.below(25) == 0 {
            actions.push(Action::Stop(channel));
            *next = 0;
        }
        if rng.below(8) == 0 {
            *next = match rng.below(4) {
                0 => rng.below(frames as usize + 1) as i64,
                1 => i64::from(frames) - rng.below(3000) as i64,
                2 => *next + rng.below(20) as i64 - 10,
                _ => 0,
            };
        }
        let count = match rng.below(12) {
            0 => rng.below(3),
            1 => [16384, 32768, 16385, 32769][rng.below(4)],
            2 => rng.below(80_000),
            _ => 1 + rng.below(4096),
        };
        let first = (*next).clamp(0, i64::from(frames) + 100);
        actions.push(Action::Fetch(channel, first as c_int, count as c_int));
        // The mixer asks for some samples twice.
        *next = first + count as i64 - rng.below(3) as i64;
    }
    actions
}

#[test]
fn sounds_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    open_made_up();
    let mut rng = Rng(321);
    let mut kinds = std::collections::BTreeMap::new();
    let mut count = |kind: &'static str, happened: bool| {
        *kinds.entry(kind).or_insert(0) += usize::from(happened);
    };
    for i in 0..12_000 {
        let one_in = |rng: &mut Rng, chance| rng.below(chance) == 0;
        let frames = match rng.below(4) {
            0 => rng.below(50) * rng.below(2),
            1 => rng.below(3000),
            _ => rng.below(150_000),
        } as u32;
        let error = |rng: &mut Rng| [0, 0, 0, 2 + rng.below(40) as u32][rng.below(4)];
        let streaming = rng.below(4) as c_int;
        let made_up = MadeUp {
            seed: rng.bits() as u32,
            channels: if one_in(&mut rng, 30) {
                rng.below(9) as u32
            } else {
                1 + rng.below(2) as u32
            },
            rate: [8000, 22050, 44100, 48000, rng.bits() as u32][rng.below(5)],
            frames,
            seek_errors: error(&mut rng),
            read_errors: error(&mut rng),
            odd_sizes: error(&mut rng),
            total: match rng.below(12) {
                0 => rng.below(150_000) as i64,
                // The library's errors, and more than 32 bits.
                1 if streaming >= 2 => {
                    [-131, -1, 1 << 32, i64::MAX, (1 << 33) + 70_000][rng.below(5)]
                }
                _ => frames.into(),
            },
        };
        let tags = some_tags(&mut rng, frames);
        let mut file = made_up.file((!one_in(&mut rng, 10)).then_some(&tags));
        if one_in(&mut rng, 30) {
            // Something else than a sound.
            let length = rng.below(47);
            file.truncate(length);
        } else if one_in(&mut rng, 30) {
            file[0] = 0;
        }
        let actions = some_actions(&mut rng, frames);
        // Usually it can be opened by each channel, too.
        let openings = if one_in(&mut rng, 20) {
            rng.below(3) as c_int
        } else {
            1000
        };
        let length = [0.0, 1.0, 1.0, 3.0, -1.0, f32::NAN][rng.below(6)];
        // SAFETY: only one test uses the settings at a time.
        unsafe {
            oracle_set_loading_messages(i % 4);
            oracle_set_streaming(streaming, length);
        }
        let outcome = compare(&file, openings, &actions);

        let has = |text| outcome.messages.contains(text);
        count("refused", has("an unsupported number of channels"));
        count("damaged", has("error while opening"));
        count("in memory", outcome.loaded && !outcome.is_streamed);
        count("streamed", outcome.is_streamed && streaming == 1);
        count("always streamed", outcome.is_streamed && streaming > 1);
        count("empty", outcome.loaded && outcome.memsize == 1000);
        count("looped", outcome.lengths[1] < outcome.lengths[0]);
        count("no tags", has("comment -1\n") && !has("tag "));
        count("peak", has("ReplayGain (gain") && !has("peak not"));
        count("only gain", has("peak not defined"));
        let mut seeks = outcome
            .messages
            .lines()
            .filter(|line| line.starts_with("seek"));
        count("sought", seeks.clone().any(|line| line.ends_with(": 0")));
        count("lost", seeks.any(|line| !line.ends_with(": 0")));
        count("holes", has(": -3\n"));
        count("ended", outcome.is_streamed && has(": 0\n"));
        count(
            "refused later",
            outcome.is_streamed && has("can't open") && !has("error while"),
        );
        let two = outcome.blocks[1] == 4;
        count("two channels", two);
        let large = |action: &Action| matches!(action, Action::Fetch(_, _, 32769..));
        count("large", outcome.is_streamed && actions.iter().any(large));
        let is_untouched = |samples: &Vec<u32>| samples[0] == 9.0_f32.to_bits();
        count("untouched", outcome.fetched.iter().any(is_untouched));
    }
    // The comparison is only worth something if these happened.
    println!("{kinds:?}");
    assert_eq!(kinds.len(), 18);
    for (kind, count) in kinds {
        assert!(count > 100, "{kind}: {count}");
    }
}

/// The sound of `smoke.py`, which has a tone for each side, and the same tone for 3.6 seconds.
const SOUNDS: [&[u8]; 2] = [
    include_bytes!("../../smoke/sounds/circle.ogg"),
    include_bytes!("../../smoke/sounds/tone.ogg"),
];

/// With the real library, if there is one.
#[test]
fn real_sounds_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: only one test uses the library at a time.
    unsafe {
        for version in [C, RUST] {
            (version.close)();
        }
        oracle_set_library(3);
        if !(c_OGG_OpenLibrary() && OGG_OpenLibrary()) {
            println!("this machine has no libvorbisfile");
            return;
        }
        oracle_set_loading_messages(2);
    }
    console();
    let mut rng = Rng(322);
    let (mut streamed, mut stored, mut refused) = (0, 0, 0);
    for i in 0..600 {
        // SAFETY: as above.
        unsafe { oracle_set_streaming([1, 2, 2, 0][i % 4], 1.0) };
        let mut file = SOUNDS[i / 4 % 2].to_vec();
        let is_good = rng.below(3) > 0;
        if !is_good {
            // The library notices that a page is damaged, and goes on after it.
            for _ in 0..1 + rng.below(3) {
                let place = rng.below(file.len());
                file[place] ^= 1 << rng.below(8);
            }
        }
        let actions = some_actions(&mut rng, if i / 4 % 2 == 0 { 8000 } else { 79_380 });
        let outcome = compare(&file, 0, &actions);
        if is_good {
            assert!(outcome.loaded);
            let expected = if i / 4 % 2 == 0 {
                [8000, 3000]
            } else {
                [79_380; 2]
            };
            assert_eq!(outcome.lengths, expected);
        }
        streamed += usize::from(outcome.is_streamed);
        stored += usize::from(!outcome.stored.is_empty());
        refused += usize::from(!outcome.loaded);
    }
    println!("{streamed} {stored} {refused}");
    assert!(streamed > 200 && stored > 100 && refused > 10);
}

/// What is printed, written down once.
#[test]
fn one_sound_in_detail() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    open_made_up();
    // SAFETY: only one test uses the settings at a time.
    unsafe {
        oracle_set_loading_messages(2);
        oracle_set_streaming(2, 1.0);
    }
    let tags = ["LOOP_START=10", "REPLAYGAIN_TRACK_GAIN=-6.0 dB"].map(str::to_owned);
    let file = MadeUp::SHORT.file(Some(&tags));
    let actions = [Action::Fetch(0, 0, 10), Action::Fetch(0, 90, 10)];
    let outcome = compare(&file, 2, &actions);
    let lines: Vec<_> = outcome
        .messages
        .lines()
        .filter(|line| !line.starts_with("clear") && !line.starts_with("open"))
        .collect();
    assert_eq!(
        lines,
        [
            "Loading Ogg Vorbis file \"sound/test/sound.ogg\"",
            "info -1",
            "total -1",
            "Ogg sound file \"sound/test/sound.ogg\" will be streamed",
            "comment -1",
            "tag REPLAYGAIN_TRACK_PEAK 0",
            "tag REPLAYGAIN_TRACK_GAIN 0",
            "tag LOOP_START 0",
            "tag LOOP_END 0",
            "tag LOOP_LENGTH 0",
            "Ogg sound file \"sound/test/sound.ogg\" uses ReplayGain (gain 0.501187, peak not \
             defined and assumed to be 1.000000)",
            "read 65536, bitstream 0: 200",
            "read 65336, bitstream 0: 0",
        ]
    );
    assert_eq!(outcome.lengths, [100, 10]);
    let missing: &CStr = c"missing.ogg";
    // SAFETY: both versions deal with a missing file.
    unsafe {
        let mut sfx = new_sound("missing.ogg");
        assert!(!c_OGG_LoadVorbisFile(missing.as_ptr(), &mut sfx));
        let printed = console();
        assert!(!printed.is_empty());
        assert!(!OGG_LoadVorbisFile(missing.as_ptr(), &mut sfx));
        assert_eq!(console(), printed);
    }
}
