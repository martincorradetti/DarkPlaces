//! `snd_mix.c` against its Rust replacement: the same output, bit for bit, the same
//! positions and the same reads from the same channels.

use std::ffi::{c_int, c_uint};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::snd_mix::{S_MixToBuffer, S_SetUnderwaterIntensity};
use dp_ffi::sound::{Channel, Fetcher, Format, RenderBuffer, Sfx, Speaker, SpeakerLayout};
use dp_oracle::{Rng, mixer::*, sound::new_sound};

/// Everything here is the same for all threads, so only one test uses it at a time.
static ENGINE: Mutex<()> = Mutex::new(());

/// What was read: the channel's number, the first sample, and how many.
static READS: Mutex<Vec<[c_int; 3]>> = Mutex::new(Vec::new());

unsafe extern "C" fn get_samples(
    channel: *mut Channel,
    sfx: *mut Sfx,
    first: c_int,
    count: c_int,
    out: *mut f32,
) {
    // SAFETY: a channel and a sound of this test, and there is space for the samples.
    unsafe {
        READS
            .lock()
            .unwrap()
            .push([(*channel).entnum, first, count]);
        let channels = c_int::from((*sfx).format.channels);
        assert!(first >= 0 && count > 0 && first + count <= (*sfx).total_length as c_int);
        for i in 0..count * channels {
            // Different for each place and sound, and not only whole parts of 65536.
            let sample = ((first * channels + i + (*sfx).memsize as c_int) as f32 * 0.7).sin();
            out.add(i as usize).write(sample);
        }
    }
}

static FETCHER: Fetcher = Fetcher {
    getsamplesfloat: Some(get_samples),
    stopchannel: None,
    freesfx: None,
};

#[test]
fn layouts_match() {
    let mut c = [0; 20];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_mixer_layout(c.as_mut_ptr()) };
    let rust = [
        dp_audio::mix::BLOCK,
        size_of::<dp_audio::mix::Frame>(),
        offset_of!(RenderBuffer, format),
        size_of::<Speaker>(),
        offset_of!(Speaker, channel_unswapped),
        offset_of!(Speaker, yawangle),
        offset_of!(Speaker, dotscale),
        offset_of!(Speaker, dotbias),
        offset_of!(Speaker, ambientvolume),
        size_of::<SpeakerLayout>(),
        offset_of!(SpeakerLayout, name),
        offset_of!(SpeakerLayout, channels),
        offset_of!(SpeakerLayout, listeners),
    ];
    assert_eq!(c[..count], rust);
}

/// What one call changes.
#[derive(PartialEq)]
struct Outcome {
    output: Vec<u8>,
    positions: Vec<u64>,
    stopped: Vec<c_uint>,
    reads: Vec<[c_int; 3]>,
    captured: Vec<[u32; 8]>,
}

impl Outcome {
    /// Panics with the first difference, since everything at once would be hard to read.
    fn compare(&self, rust: &Self, what: &str) {
        assert_eq!(self.reads, rust.reads, "reads, {what}");
        assert_eq!(self.stopped, rust.stopped, "stopped, {what}");
        assert_eq!(self.positions, rust.positions, "positions, {what}");
        let first = |a: &[u8], b: &[u8]| a.iter().zip(b).position(|(a, b)| a != b);
        assert_eq!(first(&self.output, &rust.output), None, "output, {what}");
        let mut captured = self.captured.iter().zip(&rust.captured);
        assert_eq!(captured.find(|(a, b)| a != b), None, "video, {what}");
        assert!(self == rust, "{what}");
    }
}

const CHANNELS: usize = 12;

/// Mixes with one version. The space for the output is not cleared before.
///
/// # Safety
///
/// The channels must be complete, and nothing else may use the mixer.
unsafe fn mix(
    function: unsafe extern "C" fn(*mut std::ffi::c_void, c_uint),
    frames: usize,
    size: usize,
) -> Outcome {
    let mut output = vec![0x55; frames * size + 8];
    // SAFETY: the caller guarantees this, and there is enough space.
    unsafe {
        READS.lock().unwrap().clear();
        function(output.as_mut_ptr().cast(), frames as c_uint);
        assert_eq!(output[frames * size..], [0x55; 8]);
        let channels = std::slice::from_raw_parts(oracle_channels(CHANNELS as c_uint), CHANNELS);
        let mut stopped = vec![0; 64];
        let count = oracle_stopped(stopped.as_mut_ptr());
        stopped.truncate(count as usize);
        let mut length = 0;
        let captured = oracle_captured(&mut length);
        Outcome {
            output,
            positions: channels.iter().map(|ch| ch.position.to_bits()).collect(),
            stopped,
            reads: READS.lock().unwrap().clone(),
            captured: std::slice::from_raw_parts(captured, length)
                .iter()
                .map(|frame| frame.map(f32::to_bits))
                .collect(),
        }
    }
}

/// How often something happened that the comparison is about.
#[derive(Debug, Default)]
struct Seen {
    ended: usize,
    repeated: usize,
    late: usize,
    captured: usize,
    skipped_end: usize,
    several_fetches: usize,
}

/// A sound of any length, sometimes a very short one, that may be repeated.
fn some_sound(rng: &mut Rng, number: usize) -> Sfx {
    let mut sfx = new_sound("test.wav");
    let length = match rng.below(12) {
        0 => rng.below(4),
        1..4 => rng.below(200),
        _ => rng.below(30_000),
    };
    sfx.format = Format {
        speed: [8000, 11025, 22050, 44100, 48000, 96000][rng.below(6)],
        width: 2,
        channels: 1 + (rng.below(3) == 0) as u16,
    };
    sfx.total_length = length as c_uint;
    sfx.loopstart = match rng.below(3) {
        0 => rng.below(length + 1) as c_uint,
        _ => length as c_uint,
    };
    sfx.memsize = number * 1000;
    if rng.below(30) > 0 {
        sfx.fetcher = &FETCHER;
    }
    sfx
}

/// Something for a channel to do.
fn some_channel(rng: &mut Rng, sounds: &mut [Sfx], entity: usize) -> Channel {
    // SAFETY: only numbers and pointers.
    let mut channel: Channel = unsafe { std::mem::zeroed() };
    channel.entnum = entity as c_int;
    let sfx = &mut sounds[rng.below(sounds.len())];
    let length = sfx.total_length as usize;
    channel.position = match rng.below(8) {
        0 => rng.signed() * 5000.0,
        1 => -(rng.below(3000) as f64),
        2 => (length.max(20) - rng.below(20)) as f64,
        3 => rng.below(length + 40) as f64 + rng.signed().abs(),
        _ => 0.0,
    };
    if rng.below(10) > 0 {
        channel.sfx = sfx;
    }
    channel.flags = match rng.below(10) {
        0 => Channel::PAUSED,
        1 | 2 => Channel::FORCELOOP,
        3 => 1 << 2 | 1 << 4,
        _ => 0,
    };
    channel.prologic_invert = [1, 1, 1, -1, 0][rng.below(5)];
    channel.mixspeed = match rng.below(20) {
        0 => 0.0,
        1 => 60.0 * rng.signed().abs() as f32,
        2..9 => 1.5 + rng.signed() as f32,
        9 => 1e-6,
        _ => 1.0,
    };
    if channel.mixspeed < 0.01 {
        // From before the start, it would take more frames than an `int` can hold. A
        // repeated sound gets there from its end too.
        if length < 3 {
            channel.mixspeed = 1.0;
        } else {
            channel.position = channel.position.clamp(0.0, (length - 3) as f64);
        }
    }
    let loud = [0.0, 1e-14, 1e-5, 0.01, 1.0, 1.0, 1.0, 40.0][rng.below(8)];
    for volume in &mut channel.volume {
        *volume = match rng.below(6) {
            0 => 0.0,
            _ => (rng.signed().abs() * loud) as f32,
        };
    }
    if rng.below(8) == 0 {
        // Around the volume that is too low to be mixed.
        let limit = [1.0 / 256.0, 1.0 / 65536.0, 1e-13][rng.below(3)];
        let factor = [0.7, 1.0, 1.3][rng.below(3)];
        channel.volume = [(limit * factor) as f32; 8];
    }
    channel
}

#[test]
fn mixing_matches() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(100);
    let mut seen = Seen::default();
    for round in 0..800 {
        let mut sounds: Vec<Sfx> = (0..6).map(|i| some_sound(&mut rng, i)).collect();
        let speakers_count = [1, 2, 2, 2, 4, 6, 8, 3][rng.below(8)];
        let format = Format {
            speed: [8000, 22050, 44100, 48000, 192_000][rng.below(5)],
            width: [1, 2, 4][rng.below(3)],
            channels: speakers_count as u16,
        };
        let mut layout = speakers(speakers_count);
        if rng.below(2) == 0 {
            // Swapped, as some settings do.
            for i in (0..speakers_count - speakers_count % 2).step_by(2) {
                layout.listeners.swap(i, i + 1);
            }
        }
        let frame_size = usize::from(format.width) * speakers_count;
        // SAFETY: the sounds and channels are only used here, and are complete.
        unsafe {
            oracle_set_output(&format, &layout);
            let channels =
                std::slice::from_raw_parts_mut(oracle_channels(CHANNELS as c_uint), CHANNELS);
            for (i, channel) in channels.iter_mut().enumerate() {
                *channel = some_channel(&mut rng, &mut sounds, i);
            }
            for step in 0..20 {
                if rng.below(4) == 0 {
                    let capture = rng.below(2) == 0;
                    let softclip = [0, 0, 1, 2][rng.below(4)];
                    let water = [0.0, 0.3, 1.0, 2.0, 7.0, -1.0, f32::NAN][rng.below(7)];
                    oracle_set_effects(softclip, water, rng.below(3) == 0, capture);
                    oracle_set_underwater(rng.below(3) > 0, [0.0, 0.01, 0.1, 0.5][rng.below(4)]);
                }
                if rng.below(2) == 0 {
                    c_S_SetUnderwaterIntensity();
                    S_SetUnderwaterIntensity();
                }
                let replaced = rng.below(CHANNELS);
                channels[replaced] = some_channel(&mut rng, &mut sounds, replaced);
                let frames = match rng.below(6) {
                    0 => rng.below(4),
                    1 => 2048,
                    2 => 2000 + rng.below(3000),
                    _ => rng.below(1500),
                };

                let before: Vec<Channel> = channels.iter().map(|ch| std::ptr::read(ch)).collect();
                let c = mix(c_S_MixToBuffer, frames, frame_size);
                for (channel, before) in channels.iter_mut().zip(&before) {
                    *channel = std::ptr::read(before);
                }
                let rust = mix(S_MixToBuffer, frames, frame_size);
                c.compare(
                    &rust,
                    &format!("round {round}, step {step}, {format:?}, {frames}"),
                );

                seen.ended += c.stopped.len();
                seen.captured += c.captured.len();
                let mut last = [-1; 3];
                for read in &c.reads {
                    if read[0] == last[0] {
                        seen.repeated += usize::from(read[1] < last[1]);
                        seen.several_fetches += usize::from(read[1] > last[1]);
                    }
                    last = *read;
                }
                for (before, after) in before.iter().zip(&*channels) {
                    seen.late += usize::from(before.position < 0.0 && !before.sfx.is_null());
                    if !after.sfx.is_null() && after.position > before.position {
                        let sfx = &*after.sfx;
                        seen.skipped_end += usize::from(
                            sfx.loopstart == sfx.total_length
                                && after.position > f64::from(sfx.total_length) + 1.0,
                        );
                    }
                }
            }
            oracle_channels(0);
        }
    }
    // The comparison is only worth something if these happened.
    let Seen {
        ended,
        repeated,
        late,
        captured,
        skipped_end,
        several_fetches,
    } = seen;
    println!("{seen:?}");
    assert!(
        ended > 2_000 && repeated > 5_000 && late > 5_000,
        "{seen:?}"
    );
    assert!(captured > 1_000_000 && several_fetches > 5_000, "{seen:?}");
    // Sounds that are over without being noticed, because of a bug.
    assert!(skipped_end > 100, "{seen:?}");
}

/// Speeds for which the C version never returns or writes out of bounds, from a file with
/// a damaged rate for example.
#[test]
fn any_speed_is_safe() {
    let _guard = ENGINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut sfx = new_sound("test.wav");
    sfx.format = Format {
        speed: 1,
        width: 2,
        channels: 2,
    };
    sfx.total_length = 5000;
    sfx.loopstart = 5000;
    sfx.fetcher = &FETCHER;
    let format = Format {
        speed: 48000,
        width: 2,
        channels: 2,
    };
    // SAFETY: as above.
    unsafe {
        oracle_set_output(&format, &speakers(2));
        oracle_set_effects(0, 0.0, false, false);
        // The other channels must be silent: another test's sounds are gone.
        let channels = oracle_channels(CHANNELS as c_uint);
        channels.write_bytes(0, CHANNELS);
        let channel = &mut *channels;
        for rate in [48000, 48000 * 3000, c_uint::MAX] {
            sfx.format.speed = rate;
            for speed in [1.0, -1.0, 0.0, 1e30, -1e30, f32::NAN, f32::INFINITY] {
                *channel = std::mem::zeroed();
                channel.sfx = &mut sfx;
                channel.mixspeed = speed;
                channel.volume = [1.0; 8];
                for position in [0.0, 100.5, -5.0, 1e12] {
                    channel.position = position;
                    mix(S_MixToBuffer, 3000, 4);
                }
            }
        }
        oracle_channels(0);
    }
}
