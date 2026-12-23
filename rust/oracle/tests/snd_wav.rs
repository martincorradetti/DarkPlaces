//! `snd_wav.c` against its Rust replacement: the same sounds, messages and samples for
//! good and damaged files.

use std::ffi::c_int;
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::snd_wav::{S_LoadWavFile, wav_fetcher};
use dp_ffi::sound::{Channel, Fetcher, Format, Sfx};
use dp_oracle::{Rng, console, sound::*};

/// A setting, and where the original code is in a file, are the same for all threads, so
/// only one test uses them at a time.
static ENGINE: Mutex<()> = Mutex::new(());

#[test]
fn layouts_match() {
    let mut c = [0; 40];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_sound_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Sfx>(),
        offset_of!(Sfx, next),
        offset_of!(Sfx, memsize),
        offset_of!(Sfx, format),
        offset_of!(Sfx, flags),
        offset_of!(Sfx, loopstart),
        offset_of!(Sfx, total_length),
        offset_of!(Sfx, fetcher),
        offset_of!(Sfx, fetcher_data),
        offset_of!(Sfx, volume_mult),
        offset_of!(Sfx, volume_peak),
        size_of::<Format>(),
        offset_of!(Format, width),
        offset_of!(Format, channels),
        size_of::<Channel>(),
        offset_of!(Channel, basevolume),
        offset_of!(Channel, flags),
        offset_of!(Channel, entnum),
        offset_of!(Channel, entchannel),
        offset_of!(Channel, origin),
        offset_of!(Channel, distfade),
        offset_of!(Channel, fetcher_data),
        offset_of!(Channel, prologic_invert),
        offset_of!(Channel, basespeed),
        offset_of!(Channel, mixspeed),
        offset_of!(Channel, volume),
        offset_of!(Channel, position),
        size_of::<Fetcher>(),
        offset_of!(Fetcher, getsamplesfloat),
        offset_of!(Fetcher, stopchannel),
        offset_of!(Fetcher, freesfx),
    ];
    assert_eq!(c[..count], rust);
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
    /// How the samples are stored.
    stored: Vec<u8>,
    /// How the mixer gets them, as bits, for a few places.
    fetched: Vec<Vec<u32>>,
    /// How many blocks of memory are left over in the end.
    blocks: c_int,
}

fn load(file: &[u8], fetches: &[[u32; 2]], rust: bool) -> Outcome {
    let mut sfx = new_sound("test/sound.wav");
    sfx.flags = 0b1101;
    sfx.memsize = 1000;
    let sfx = &raw mut sfx;
    // SAFETY: a complete sound, which is only used here. The places are in the sound.
    unsafe {
        let before = oracle_allocations();
        oracle_set_sound_file(file.as_ptr(), file.len());
        let name = c"sound/test/sound.wav".as_ptr();
        let (load, expected) = if rust {
            (
                S_LoadWavFile as unsafe extern "C" fn(_, _) -> _,
                &raw const wav_fetcher,
            )
        } else {
            (
                c_S_LoadWavFile as unsafe extern "C" fn(_, _) -> _,
                &raw const c_wav_fetcher,
            )
        };
        let loaded = load(name, sfx);
        let messages = String::from_utf8(console()).unwrap();
        let mut stored = Vec::new();
        let mut fetched = Vec::new();
        if loaded {
            assert_eq!((*sfx).fetcher, expected);
            // Nothing happens the second time.
            assert!(load(name, sfx));
            let format = (*sfx).format;
            let (length, channels) = ((*sfx).total_length, u32::from(format.channels));
            let size = (length * channels) as usize * usize::from(format.width);
            let data: *const u8 = (*sfx).fetcher_data.cast();
            // The engine gives no memory for nothing.
            assert_eq!(data.is_null(), size == 0);
            assert_eq!(oracle_allocations() - before, c_int::from(size > 0));
            if size > 0 {
                stored = std::slice::from_raw_parts(data, size).to_vec();
            }
            let fetcher = &*(*sfx).fetcher;
            assert!(fetcher.stopchannel.is_none());
            for [first, count] in fetches {
                if length == 0 {
                    break;
                }
                let first = first % length;
                let count = count % (length - first + 1);
                let mut samples = vec![9.0_f32; (count * channels) as usize + 1];
                fetcher.getsamplesfloat.unwrap()(
                    std::ptr::null_mut(),
                    sfx,
                    first as c_int,
                    count as c_int,
                    samples.as_mut_ptr(),
                );
                assert_eq!(samples.last(), Some(&9.0));
                fetched.push(samples.iter().map(|sample| sample.to_bits()).collect());
            }
            fetcher.freesfx.unwrap()(sfx);
        } else {
            assert!((*sfx).fetcher.is_null());
        }
        Outcome {
            loaded,
            messages,
            lengths: [(*sfx).total_length, (*sfx).loopstart],
            format: (*sfx).format,
            flags: (*sfx).flags,
            memsize: (*sfx).memsize,
            stored,
            fetched,
            blocks: oracle_allocations() - before,
        }
    }
}

/// Compares both versions. Returns what they did, or `None` if the Rust version refused a
/// file that C divides by zero for, reads behind, or adds numbers in that are too large.
fn compare(file: &[u8], fetches: &[[u32; 2]]) -> Option<Outcome> {
    let rust = load(file, fetches, true);
    assert_eq!(rust.blocks, 0);
    if rust.messages.contains("is damaged") {
        assert!(!rust.loaded);
        return None;
    }
    let c = load(file, fetches, false);
    // Everything at once would be hard to read.
    let short = |outcome: &Outcome| {
        let Outcome {
            loaded,
            messages,
            lengths,
            format,
            flags,
            memsize,
            ..
        } = outcome;
        format!("{loaded} {messages:?} {lengths:?} {format:?} {flags} {memsize}")
    };
    assert_eq!(short(&c), short(&rust));
    assert!(c == rust, "different samples: {}", short(&c));
    Some(rust)
}

fn chunk(name: &[u8], contents: &[u8]) -> Vec<u8> {
    let mut chunk = [name, &(contents.len() as u32).to_le_bytes(), contents].concat();
    chunk.resize(chunk.len().next_multiple_of(2), 0);
    chunk
}

/// A number that is mostly small.
fn number(rng: &mut Rng) -> u32 {
    match rng.below(12) {
        0 => rng.bits() as u32,
        1 => 0_u32.wrapping_sub(rng.below(50) as u32),
        2 => i32::MAX as u32,
        _ => rng.below(150) as u32,
    }
}

/// A file with the usual parts. Sometimes one is missing, twice there or in the wrong
/// place, or has unusual numbers in it.
fn some_file(rng: &mut Rng) -> Vec<u8> {
    let mut chunks = Vec::new();
    let odd = |rng: &mut Rng| rng.below(25) == 0;

    let kind: u16 = if odd(rng) { rng.below(4) as u16 } else { 1 };
    let channels = if odd(rng) {
        number(rng)
    } else {
        1 + rng.below(2) as u32
    } as u16;
    let bits = if odd(rng) {
        number(rng)
    } else {
        [8, 16, 16, 24, 32][rng.below(5)]
    } as u16;
    let mut format = [&kind.to_le_bytes()[..], &channels.to_le_bytes()].concat();
    let rate = if odd(rng) {
        number(rng)
    } else {
        [8000, 11025, 44100][rng.below(3)]
    };
    format.extend(rate.to_le_bytes());
    format.extend(rng.bytes(6));
    format.extend(bits.to_le_bytes());
    if odd(rng) {
        format.truncate(rng.below(17));
    }
    if !odd(rng) {
        chunks.push(chunk(b"fmt ", &format));
    }
    if rng.below(3) == 0 {
        let mut contents = rng.bytes(24);
        contents.extend(number(rng).to_le_bytes());
        chunks.push(chunk(b"cue ", &contents));
        if odd(rng) {
            let length = rng.below(20);
            chunks.push(chunk(b"junk", &rng.bytes(length)));
        }
        if rng.below(3) > 0 {
            let mut contents = rng.bytes(16);
            contents.extend(number(rng).to_le_bytes());
            contents.extend(if odd(rng) { b"ltxt" } else { b"mark" });
            if odd(rng) {
                contents.truncate(rng.below(24));
            }
            chunks.push(chunk(b"LIST", &contents));
        }
    }
    if !odd(rng) {
        let length = rng.below(400);
        chunks.push(chunk(b"data", &rng.bytes(length)));
    }
    if odd(rng) && !chunks.is_empty() {
        let (from, to) = (rng.below(chunks.len()), rng.below(chunks.len()));
        chunks.swap(from, to);
    }
    if odd(rng) && !chunks.is_empty() {
        chunks.insert(0, chunks[rng.below(chunks.len())].clone());
    }
    chunk(b"RIFF", &[&b"WAVE"[..], &chunks.concat()].concat())
}

/// Changes or removes some bytes.
fn damage(rng: &mut Rng, file: &mut Vec<u8>) {
    if rng.below(2) == 0 {
        file.truncate(rng.below(file.len() + 1));
        if file.len() >= 8 && rng.below(4) > 0 {
            // Otherwise the first chunk alone makes both versions stop.
            let length = rng.below(file.len() - 7) as u32;
            file[4..8].copy_from_slice(&length.to_le_bytes());
        }
    }
    for _ in 0..rng.below(4) {
        if !file.is_empty() {
            let place = rng.below(file.len().min(120));
            file[place] = [0, 1, 0xff, 0x7f, 0x80, rng.bits() as u8][rng.below(6)];
        }
    }
}

fn some_fetches(rng: &mut Rng) -> [[u32; 2]; 3] {
    [(); 3].map(|()| [(); 2].map(|()| rng.bits() as u32 >> 1))
}

#[test]
fn files_match() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(90);
    let (mut loaded, mut looped, mut refused, mut damaged) = (0, 0, 0, 0);
    let mut messages = std::collections::BTreeSet::new();
    for i in 0..300_000 {
        let mut file = some_file(&mut rng);
        if i % 3 == 0 {
            damage(&mut rng, &mut file);
        }
        // SAFETY: only this test uses the setting.
        unsafe { oracle_set_loading_messages((i % 4) as c_int) };
        let fetches = some_fetches(&mut rng);
        let Some(outcome) = compare(&file, &fetches) else {
            damaged += 1;
            continue;
        };
        messages.extend(
            outcome
                .messages
                .lines()
                .map(|line| line.split('(').next().unwrap().to_owned()),
        );
        loaded += usize::from(outcome.loaded);
        refused += usize::from(!outcome.loaded);
        looped += usize::from(outcome.lengths[1] < outcome.lengths[0]);
    }
    // The comparison is only worth something if these happened.
    assert!(loaded > 200_000 && looped > 15_000, "{loaded} {looped}");
    assert!(refused > 30_000 && damaged > 5_000, "{refused} {damaged}");
    assert_eq!(messages.len(), 7, "{messages:?}");
}

/// Files of any contents, which rarely get far.
#[test]
fn noise_matches() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(91);
    for _ in 0..100_000 {
        let length = rng.below(80);
        let mut file = rng.bytes(length);
        for (place, text) in [(0, b"RIFF"), (8, b"WAVE"), (12, b"fmt ")] {
            if rng.below(8) > 0 {
                if let Some(to) = file.get_mut(place..place + 4) {
                    to.copy_from_slice(text);
                }
            }
        }
        for place in [4, 16] {
            if let Some(to) = file.get_mut(place + 1..place + 4) {
                to.fill(0);
            }
        }
        compare(&file, &some_fetches(&mut rng));
    }
    // SAFETY: both versions deal with a missing file.
    unsafe {
        oracle_set_sound_file(std::ptr::null(), 0);
        let mut sfx = new_sound("missing.wav");
        assert!(!c_S_LoadWavFile(c"missing.wav".as_ptr(), &mut sfx));
        let printed = console();
        assert!(!S_LoadWavFile(c"missing.wav".as_ptr(), &mut sfx));
        assert_eq!(console(), printed);
    }
}

/// Damaged files that stop the C version or make it read other memory.
#[test]
fn dangerous_files_are_refused() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let format = |channels: u16, bits: u16| {
        let mut contents = vec![1, 0];
        contents.extend(channels.to_le_bytes());
        contents.extend([0; 10]);
        contents.extend(bits.to_le_bytes());
        chunk(b"fmt ", &contents)
    };
    let cue = chunk(b"cue ", &[0; 28]);
    let mark = chunk(
        b"LIST",
        &[&[0; 16][..], &5000_u32.to_le_bytes(), b"mark"].concat(),
    );
    let data = chunk(b"data", &[0; 40]);
    for chunks in [
        // Samples without a size: a division by zero.
        vec![format(1, 0), data.clone()],
        // Samples with a negative one: more memory than there is.
        vec![format(1, 0xff00), data.clone()],
        // A length that comes only from the mark, because there is no data.
        vec![format(1, 16), cue.clone(), mark.clone()],
        // The same with samples that have no size, which the mixer would then read.
        vec![format(1, 0), cue.clone(), mark.clone()],
    ] {
        let file = chunk(b"RIFF", &[&b"WAVE"[..], &chunks.concat()].concat());
        assert!(compare(&file, &[]).is_none());
    }
    // The same without a mark is an empty sound for both.
    let file = chunk(b"RIFF", &[&b"WAVE"[..], &format(1, 16)].concat());
    let outcome = compare(&file, &[]).unwrap();
    assert!(outcome.loaded && outcome.lengths == [0, 0]);
}
