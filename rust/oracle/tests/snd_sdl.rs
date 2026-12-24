//! `snd_sdl.c` against its Rust replacement: the same sound for a made-up device, and the
//! same calls and messages.

use std::ffi::{c_int, c_uint};
use std::sync::{Mutex, PoisonError};

use dp_ffi::snd_sdl::*;
use dp_ffi::sound::{Channel, Fetcher, Format, Sfx};
use dp_oracle::sound::{new_sound, oracle_allocations};
use dp_oracle::{Rng, console, mixer::*, snd_sdl::*};

/// Everything here is the same for all threads, so only one test uses it at a time.
static ENGINE: Mutex<()> = Mutex::new(());

unsafe extern "C" fn get_samples(
    _: *mut Channel,
    sfx: *mut Sfx,
    first: c_int,
    count: c_int,
    out: *mut f32,
) {
    // SAFETY: a sound of this test, and there is space for the samples.
    unsafe {
        let channels = c_int::from((*sfx).format.channels);
        for i in 0..count * channels {
            let sample = ((first * channels + i) as f32 * 0.7).sin();
            out.add(i as usize).write(sample);
        }
    }
}

static FETCHER: Fetcher = Fetcher {
    getsamplesfloat: Some(get_samples),
    stopchannel: None,
    freesfx: None,
};

/// A version of the file.
struct Version {
    init: unsafe extern "C" fn(*mut Format) -> bool,
    shutdown: unsafe extern "C" fn(),
    submit: unsafe extern "C" fn(),
    time: unsafe extern "C" fn() -> c_uint,
    lock: unsafe extern "C" fn() -> bool,
    unlock: unsafe extern "C" fn(),
    keys: unsafe extern "C" fn(),
}

const VERSIONS: [Version; 2] = [
    Version {
        init: c_SndSys_Init,
        shutdown: c_SndSys_Shutdown,
        submit: c_SndSys_Submit,
        time: c_SndSys_GetSoundTime,
        lock: c_SndSys_LockRenderBuffer,
        unlock: c_SndSys_UnlockRenderBuffer,
        keys: c_SndSys_SendKeyEvents,
    },
    Version {
        init: SndSys_Init,
        shutdown: SndSys_Shutdown,
        submit: SndSys_Submit,
        time: SndSys_GetSoundTime,
        lock: SndSys_LockRenderBuffer,
        unlock: SndSys_UnlockRenderBuffer,
        keys: SndSys_SendKeyEvents,
    },
];

#[derive(Clone, Copy, Debug)]
enum Action {
    /// Asks for frames, and some more bytes.
    Play(u32, u32),
    /// Puts frames into the ring: the first one, and behind the last one.
    Mix(u32, u32),
    /// Whether the device's thread mixes, and is silent.
    Mode(bool, bool),
    /// Whether to complain, and whether the player uses the window.
    Messages(bool, bool),
    Lock,
    Unlock,
    Restart,
}

/// How a device is opened, and what it is.
#[derive(Clone, Debug)]
struct Start {
    device: Device,
    format: Format,
    length: f32,
    layout: c_int,
}

/// Does everything with one version. Returns what can be observed after each step.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn run(version: &Version, start: &Start, actions: &[Action]) -> Vec<String> {
    let mut steps = Vec::new();
    let mut sfx = new_sound("test");
    sfx.format = Format {
        speed: 8000,
        width: 2,
        channels: 1,
    };
    sfx.total_length = 100_000;
    sfx.loopstart = 100_000;
    sfx.fetcher = &raw const FETCHER;
    // SAFETY: the caller guarantees this. The sound is there until the end.
    unsafe {
        let before = oracle_allocations();
        *oracle_render_buffer() = std::ptr::null_mut();
        let buffer = || *oracle_render_buffer();
        let settings = |blocked, insane, active| {
            oracle_set_audio(start.length, start.layout, blocked, insane, active);
        };
        let channel = oracle_channels(1);
        channel.write(std::mem::zeroed());
        (*channel).sfx = &raw mut sfx;
        (*channel).mixspeed = 1.0;
        (*channel).volume = [0.5; 8];
        let mut state = (false, false, false, false);
        let mut format = start.format;
        let mut open = |steps: &mut Vec<String>| {
            oracle_audio_device().write(start.device);
            settings(false, false, false);
            oracle_set_effects(0, 0.0, false, false);
            let opened = (version.init)(&mut format);
            oracle_set_output(&format, &speakers(format.channels.into()));
            let ring = buffer().as_ref();
            assert_eq!(opened, ring.is_some());
            steps.push(format!(
                "{opened} {format:?} {} {:?} {}",
                oracle_audio_is_threaded(),
                ring.map(|ring| (ring.format, ring.maxframes, ring.startframe, ring.endframe)),
                String::from_utf8(console()).unwrap()
            ));
            opened
        };
        if open(&mut steps) {
            for (step, action) in actions.iter().enumerate() {
                let ring = buffer();
                let frame = (*ring).format.width as usize * (*ring).format.channels as usize;
                let mut left = false;
                let mut stream = Vec::new();
                match *action {
                    Action::Play(frames, more) => {
                        let length = frames as usize * frame + more as usize;
                        // What is behind the end must stay as it is.
                        stream = vec![0xa5; length + 64];
                        left = oracle_ask_for_sound(stream.as_mut_ptr(), length as c_int);
                    }
                    Action::Mix(start, end) => {
                        let size = (*ring).maxframes as usize * frame;
                        let mut rng = Rng(step as u64 + 1);
                        for i in 0..size {
                            (*ring).ring.add(i).write(rng.bits() as u8);
                        }
                        ((*ring).startframe, (*ring).endframe) = (start, end);
                    }
                    Action::Mode(threaded, blocked) => (state.0, state.1) = (threaded, blocked),
                    Action::Messages(insane, active) => (state.2, state.3) = (insane, active),
                    Action::Lock => left = (version.lock)(),
                    Action::Unlock => (version.unlock)(),
                    Action::Restart => {
                        (version.shutdown)();
                        assert!(buffer().is_null());
                        // Without a device, it does nothing.
                        (version.shutdown)();
                        open(&mut steps);
                    }
                }
                let ring = buffer();
                oracle_set_effects(0, 0.0, state.0, false);
                settings(state.1, state.2, state.3);
                (version.submit)();
                (version.keys)();
                steps.push(format!(
                    "{left} {} {} {} {} {stream:x?} {}",
                    (*ring).startframe,
                    (*ring).endframe,
                    (version.time)(),
                    (*channel).position,
                    String::from_utf8(console()).unwrap()
                ));
            }
        }
        (version.shutdown)();
        assert!(buffer().is_null());
        assert_eq!(oracle_allocations(), before);
        steps.push(String::from_utf8(console()).unwrap());
    }
    steps
}

/// Compares both versions, and returns what C did.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn compare(start: &Start, actions: &[Action]) -> Vec<String> {
    // SAFETY: the caller guarantees this.
    let [c, rust] = VERSIONS.map(|version| unsafe { run(&version, start, actions) });
    for (step, (c, rust)) in c.iter().zip(&rust).enumerate() {
        assert!(
            c == rust,
            "step {step} of {start:?} {actions:?}\n{c}\n{rust}"
        );
    }
    assert_eq!(c.len(), rust.len());
    c
}

fn start(rng: &mut Rng) -> Start {
    let speed = [8000, 11025, 22050, 44100, 48000, 96000][rng.below(6)];
    Start {
        device: Device {
            fails: [0, 0, 0, 0, 0, 0, 1, 2][rng.below(8)],
            number: 2 + rng.below(3) as c_int,
            // So that the ring is small.
            speed: 20 + rng.below(600) as c_int,
            channels: [1, 2, 4, 6, 8][rng.below(5)],
            block: 1 << rng.below(14),
            callback: std::ptr::null(),
        },
        format: Format {
            speed,
            width: [1, 2, 4][rng.below(3)],
            channels: 1 + rng.below(8) as u16,
        },
        length: match rng.below(8) {
            0 => 0.0,
            1 => f32::NAN,
            2 => -1.0,
            3 => f32::INFINITY,
            4 => 20.0,
            5 => 1024.0 * 1000.0 / speed as f32,
            _ => (rng.signed().abs() * 300.0) as f32,
        },
        layout: rng.below(3) as c_int,
    }
}

#[test]
fn sound_matches() {
    let _lock = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(85);
    let mut seen = [0; 8];
    let (mut wrapped, mut linear, mut backwards) = (0, 0, 0);
    for _ in 0..20_000 {
        let start = start(&mut rng);
        // As in `Snd_CreateRingBuffer`.
        let capacity = (start.device.speed as u32).div_ceil(2);
        let mut threaded = false;
        let actions: Vec<_> = (0..1 + rng.below(20))
            .map(|_| match rng.below(20) {
                0 => {
                    threaded = rng.below(3) == 0;
                    Action::Mode(threaded, rng.below(4) == 0)
                }
                1 => Action::Messages(rng.below(3) > 0, rng.below(3) > 0),
                2 => Action::Lock,
                3 => Action::Unlock,
                4 => Action::Restart,
                5..11 => {
                    let first = rng.below(5000) as u32;
                    let count = rng.below(capacity as usize) as u32;
                    // The main thread can change both without the lock, so that the first is
                    // behind the last for a moment.
                    let last = if rng.below(10) == 0 {
                        first.saturating_sub(count)
                    } else {
                        first + count
                    };
                    match (last < first, (first % capacity) + count > capacity) {
                        (true, _) => backwards += 1,
                        (_, true) => wrapped += 1,
                        _ => linear += 1,
                    }
                    Action::Mix(first, last)
                }
                kind => {
                    let more = if kind == 11 { rng.below(6) as u32 } else { 0 };
                    // Less than the ring has space for.
                    Action::Play(rng.below(capacity as usize - 6) as u32, more)
                }
            })
            .collect();
        // SAFETY: this thread has the lock.
        let steps = unsafe { compare(&start, &actions) };
        for (count, what) in seen.iter_mut().zip([
            "error: system: SDL sound: invalid buffer length",
            "sample frames missing",
            "Failed to open the audio device! (no such device)",
            "Initializing the SDL Audio subsystem failed!",
            "snd_channellayout to 1.0",
            "true",
            "Samples   : 8192",
            "Samples   : 1024",
        ]) {
            *count += steps.iter().filter(|step| step.contains(what)).count();
        }
    }
    assert!(seen.iter().all(|&count| count > 1_000), "{seen:?}");
    assert!(
        wrapped > 5_000 && linear > 5_000 && backwards > 1_000,
        "{wrapped} {linear} {backwards}"
    );
}
