//! `cap_ogg.c` against its Rust replacement: the same calls of the libraries with the same
//! contents, and the same bytes in the file. The libraries are made up, and return something
//! random. If this computer has the real ones, they are also used.

use std::ffi::{CStr, c_int, c_uint, c_void};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};
use std::thread;

use dp_ffi::cap_ogg::*;
use dp_ffi::recording::SoundFrame;
use dp_ffi::snd_ogg::{Block, Comment, DspState, Info, StreamState};
use dp_oracle::cap_avi::*;
use dp_oracle::cd_shared::{oracle_find_setting, srand};
use dp_oracle::snd_ogg::{oracle_open_libraries, oracle_set_library};
use dp_oracle::sound::oracle_allocations;
use dp_oracle::wad::oracle_open_files;
use dp_oracle::{Rng, cap_ogg::*, console};

/// There is only one video at a time.
static VIDEO: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy)]
struct Version {
    init: unsafe extern "C" fn(),
    is_available: unsafe extern "C" fn() -> bool,
    begin: unsafe extern "C" fn(),
    close: unsafe extern "C" fn(),
}

const VERSIONS: [Version; 2] = [
    Version {
        init: c_SCR_CaptureVideo_Ogg_Init,
        is_available: c_SCR_CaptureVideo_Ogg_Available,
        begin: c_SCR_CaptureVideo_Ogg_BeginVideo,
        close: c_SCR_CaptureVideo_Ogg_CloseDLL,
    },
    Version {
        init: SCR_CaptureVideo_Ogg_Init,
        is_available: SCR_CaptureVideo_Ogg_Available,
        begin: SCR_CaptureVideo_Ogg_BeginVideo,
        close: SCR_CaptureVideo_Ogg_CloseDLL,
    },
];

/// The settings, and values that are sensible or not.
const SETTINGS: [(&CStr, &[f32]); 10] = [
    (c"cl_capturevideo_ogg_theora_vp3compat", &[0.0, 1.0, 1.0]),
    (
        c"cl_capturevideo_ogg_theora_quality",
        &[48.0, 0.0, 1.0, 62.0, 63.0, 64.0, -1.0, -1.0],
    ),
    (
        c"cl_capturevideo_ogg_theora_bitrate",
        &[
            -1.0, -1.0, 0.0, 1.0, 44.0, 45.0, 46.0, 1000.0, 2000.0, 2001.0,
        ],
    ),
    (
        c"cl_capturevideo_ogg_theora_keyframe_bitrate_multiplier",
        &[1.5, 1.0, 0.5, -3.0, 1.001, 7.7, 1e6, f32::NAN],
    ),
    (
        c"cl_capturevideo_ogg_theora_keyframe_maxinterval",
        &[64.0, 1.0, 0.0, -5.0, 8.0, 9.0, 1000.0, 1001.0],
    ),
    (
        c"cl_capturevideo_ogg_theora_keyframe_mininterval",
        &[8.0, 1.0, 0.0, -5.0, 64.0, 1000.0, 1001.0],
    ),
    (
        c"cl_capturevideo_ogg_theora_keyframe_auto_threshold",
        &[80.0, 0.0, 100.0, 101.0, -1.0],
    ),
    (
        c"cl_capturevideo_ogg_theora_noise_sensitivity",
        &[1.0, 0.0, 6.0, 7.0, -1.0],
    ),
    (
        c"cl_capturevideo_ogg_theora_sharpness",
        &[0.0, 1.0, 2.0, 3.0, -1.0],
    ),
    (
        c"cl_capturevideo_ogg_vorbis_quality",
        &[3.0, -1.0, -1.1, 10.0, 10.1, 0.0, 4.7, 0.3],
    ),
];

unsafe extern "C" {
    fn oracle_change_value(setting: *mut c_void, value: f32);
    fn oracle_same_setting(a: *const c_void, b: *const c_void) -> bool;
}

#[test]
fn layout_matches() {
    let mut c = [0; 64];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_encoder_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<OggPage>(),
        offset_of!(OggPage, body),
        offset_of!(OggPage, body_len),
        size_of::<Packet>(),
        offset_of!(Packet, e_o_s),
        offset_of!(Packet, granulepos),
        offset_of!(Packet, packetno),
        size_of::<Image>(),
        offset_of!(Image, uv_width),
        offset_of!(Image, y),
        offset_of!(Image, v),
        size_of::<TheoraInfo>(),
        offset_of!(TheoraInfo, colorspace),
        offset_of!(TheoraInfo, quick_p),
        offset_of!(TheoraInfo, codec_setup),
        offset_of!(TheoraInfo, keyframe_mindistance),
        offset_of!(TheoraInfo, pixelformat),
        size_of::<TheoraState>(),
        offset_of!(TheoraState, granulepos),
        offset_of!(TheoraState, internal_decode),
        size_of::<StreamState>(),
        size_of::<DspState>(),
        size_of::<Block>(),
        size_of::<Info>(),
        size_of::<Comment>(),
        FORMAT as usize,
    ];
    assert_eq!(c[..count], rust);
}

struct Plan {
    name: &'static CStr,
    size: [c_int; 2],
    rate: f64,
    step: c_int,
    sound_rate: c_int,
    speakers: c_int,
    pixel_height: f32,
    left: i64,
    kept: usize,
    settings: [f32; SETTINGS.len()],
    seed: c_uint,
    /// Whether the library says something is wrong when a stream is empty.
    errors: bool,
    /// Which function fails, or 0.
    failing: c_int,
    steps: Vec<Step>,
    picture: Vec<u8>,
}

enum Step {
    Picture(c_int),
    Sound(Vec<SoundFrame>),
}

/// What can be observed.
#[derive(PartialEq)]
struct Outcome {
    messages: String,
    operations: Vec<[i64; 4]>,
    data: Vec<u8>,
}

/// Loads the libraries with a version, and returns its settings.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn open(version: Version) -> [*mut c_void; SETTINGS.len()] {
    // SAFETY: the caller guarantees this.
    unsafe {
        (version.init)();
        SETTINGS.map(|(name, _)| oracle_find_setting(name.as_ptr()))
    }
}

/// Writes a video.
///
/// # Safety
///
/// The caller must have the lock, and the libraries must be open.
unsafe fn record(
    version: Version,
    settings: &[*mut c_void; SETTINGS.len()],
    plan: &mut Plan,
) -> Outcome {
    let (scale, range) = colors(1.0);
    let picture = plan.picture.clone();
    // SAFETY: the caller guarantees this, and the pictures have the right size.
    unsafe {
        let before = oracle_allocations();
        for (&setting, &value) in settings.iter().zip(&plan.settings) {
            oracle_change_value(setting, value);
        }
        let ([width, height], name) = (plan.size, plan.name.as_ptr());
        oracle_prepare_video(
            name,
            width,
            height,
            plan.rate,
            plan.step,
            plan.sound_rate,
            640,
            480,
            plan.pixel_height,
            c"DarkPlaces".as_ptr(),
            false,
            plan.left,
            plan.kept,
        );
        oracle_set_speakers(plan.speakers);
        oracle_set_colors(&*scale, &*range);
        oracle_set_encoder(plan.seed, -1, plan.failing, plan.errors, false);
        srand(plan.seed);
        console();
        (version.begin)();
        oracle_print_video();
        if oracle_open_files() > 0 {
            for (i, step) in plan.steps.iter().enumerate() {
                match step {
                    Step::Picture(count) => {
                        if let Some(byte) = plan.picture.get_mut(i * 31) {
                            *byte ^= 0x55;
                        }
                        oracle_add_picture(*count, plan.picture.as_mut_ptr());
                    }
                    Step::Sound(frames) => oracle_add_sound(frames.as_ptr(), frames.len()),
                }
                oracle_print_video();
            }
            oracle_end_video();
        }
        plan.picture = picture;
        assert_eq!(oracle_open_files(), 0);
        assert_eq!(oracle_allocations(), before);
        assert_eq!(oracle_encoder_objects(), 0);
        let outcome = Outcome {
            messages: String::from_utf8_lossy(&console()).into_owned(),
            operations: operations().to_vec(),
            data: std::slice::from_raw_parts(oracle_video_data(), plan.kept).to_vec(),
        };
        oracle_free_video();
        outcome
    }
}

fn compare(settings: &[[*mut c_void; SETTINGS.len()]; 2], plan: &mut Plan, what: &str) -> Outcome {
    let [c, rust] = [0, 1].map(|i| {
        // SAFETY: the callers have the lock, and have opened the libraries.
        unsafe { record(VERSIONS[i], &settings[i], plan) }
    });
    if c.messages != rust.messages {
        let mut lines = c.messages.lines().zip(rust.messages.lines()).enumerate();
        let first = lines.find(|(_, (c, rust))| c != rust);
        panic!("{what}: {first:?}");
    }
    let differs = (c.operations.iter().zip(&rust.operations)).position(|(c, rust)| c != rust);
    if let Some(i) = differs {
        let (c, rust) = (c.operations[i], rust.operations[i]);
        panic!("{what}: operation {i} is {c:?} and {rust:?}");
    }
    assert_eq!(c.operations.len(), rust.operations.len(), "{what}");
    assert!(c.data == rust.data, "{what}: other bytes");
    c
}

fn sound(rng: &mut Rng) -> Step {
    let count = [0, 1, 2048, rng.below(2048), rng.below(300), rng.below(300)][rng.below(6)];
    let frame = |_| std::array::from_fn(|_| rng.signed() as f32);
    Step::Sound((0..count).map(frame).collect())
}

fn random_plan(rng: &mut Rng) -> Plan {
    let size = [0; 2].map(|_| match rng.below(4) {
        0 => 2 + rng.below(8),
        1 => 16 * (1 + rng.below(4)),
        _ => 1 + rng.below(70),
    });
    let has_sound = rng.below(3) > 0;
    let most = [0, 5, 30, 100][rng.below(4)];
    let steps = (0..rng.below(most + 1))
        .map(|_| match rng.below(2) {
            0 if has_sound => sound(rng),
            _ => Step::Picture([1, 1, 1, 0, 2, 5, -1][rng.below(7)]),
        })
        .collect();
    let rates = [30.0, 1.0, 29.97, 1001.0, 1.0 + rng.signed().abs() * 200.0];
    Plan {
        name: [c"video/dpvideo001", c"video/a.b c", c"locked"][rng.below(21) / 10],
        size: size.map(|size| size as c_int),
        rate: rates[rng.below(5)],
        step: [1, 1, 1, 2, 7, 64][rng.below(6)],
        sound_rate: match has_sound {
            true => [8000, 11025, 44100, 48000][rng.below(4)],
            false => 0,
        },
        speakers: 1 + rng.below(8) as c_int,
        pixel_height: match rng.below(3) {
            0 => 1.0,
            1 => [0.5, 1.0667, 2.0, 1e-4][rng.below(4)],
            _ => 0.1 + 2.0 * rng.signed().abs() as f32,
        },
        left: match rng.below(5) {
            0 => rng.below(100_000) as i64,
            1 => -1 - rng.below(50) as i64,
            _ => 1 << 40,
        },
        kept: 200_000,
        settings: SETTINGS.map(|(_, values)| values[rng.below(values.len())]),
        seed: rng.bits() as c_uint,
        errors: rng.below(400) == 0,
        failing: 0,
        steps,
        picture: (0..size[0] * size[1] * 4)
            .map(|_| rng.bits() as u8)
            .collect(),
    }
}

/// Runs `test` with both versions ready to use some kind of libraries. Returns whether they
/// are there.
fn with_libraries(kind: c_int, test: impl FnOnce(&[[*mut c_void; SETTINGS.len()]; 2])) -> bool {
    // SAFETY: the callers have the lock. Each thread only knows the settings that it has
    // registered.
    unsafe {
        oracle_set_library(kind);
        oracle_set_encoder(0, -1, 0, false, false);
        let settings = VERSIONS.map(|version| {
            let settings =
                thread::scope(|scope| scope.spawn(|| open(version).map(|s| s as usize)).join());
            settings.unwrap().map(|setting| setting as *mut c_void)
        });
        for i in 0..SETTINGS.len() {
            let [c, rust] = settings.map(|settings| settings[i]);
            assert!(!c.is_null() && !rust.is_null() && oracle_same_setting(c, rust));
        }
        let available = VERSIONS.map(|version| (version.is_available)());
        assert_eq!(available[0], available[1]);
        if available[0] {
            test(&settings);
        }
        for version in VERSIONS {
            (version.close)();
            assert!(!(version.is_available)());
        }
        assert_eq!(oracle_open_libraries(), 0);
        available[0]
    }
}

#[test]
fn files_match() {
    let _video = VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(1);
    let [mut waited, mut odd, mut locked, mut silent] = [0; 4];
    let [mut largest, mut odd_rates, mut not_vp3, mut bytes] = [0; 4];
    with_libraries(4, |settings| {
        for case in 0..5_000 {
            let mut plan = random_plan(&mut rng);
            let outcome = compare(settings, &mut plan, &format!("case {case}"));
            let has = |text: &str| usize::from(outcome.messages.contains(text));
            waited += has("picture time") * has("sound time");
            odd += usize::from(plan.size[0] % 2 * plan.size[1] % 2 == 1);
            locked += has("Failed to open");
            odd_rates += has("odd bitrate");
            not_vp3 += has("not fully VP3");
            silent += usize::from(plan.sound_rate == 0);
            largest += usize::from(
                outcome
                    .operations
                    .iter()
                    .any(|&[_, _, size, _]| size == 65307),
            );
            bytes += (outcome.operations.iter())
                .map(|&[_, _, size, _]| size as usize)
                .sum::<usize>();
        }
    });
    println!(
        "{bytes} bytes, {waited} with both kinds of pages, {odd} odd, {locked} locked, {silent} silent, \
         {largest} with the largest page, {odd_rates} odd bitrates, {not_vp3} not VP3"
    );
    assert!(waited > 1200 && odd > 500 && locked > 100 && silent > 1000);
    assert!(largest > 300 && odd_rates > 500 && not_vp3 > 500);
}

/// Each library can be missing, and the engine starts anyway.
#[test]
fn missing_libraries_match() {
    let _video = VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    for missing in -1..4 {
        let messages = VERSIONS.map(|version| {
            // SAFETY: this has the lock.
            unsafe {
                oracle_set_library(4);
                oracle_set_encoder(0, missing, 0, false, false);
                console();
                (version.init)();
                assert_eq!((version.is_available)(), missing < 0);
                (version.close)();
                assert_eq!(oracle_open_libraries(), 0);
                String::from_utf8_lossy(&console()).into_owned()
            }
        });
        assert_eq!(messages[0], messages[1]);
        assert_eq!(messages[0].contains("vorbis_encode_init"), {
            missing < 0 || missing == 3
        });
    }
}

/// If a library can't compress a video, recording stops with a message.
#[test]
fn stops_without_encoder() {
    let _video = VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(2);
    with_libraries(4, |settings| {
        for case in 0..60 {
            let mut plan = random_plan(&mut rng);
            plan.name = c"video/a";
            plan.sound_rate = 8000 * (case / 3 % 2);
            if plan.sound_rate == 0 {
                (plan.steps).retain(|step| matches!(step, Step::Picture(_)));
            }
            plan.failing = 1 + case % 3;
            // SAFETY: this has the lock, and the libraries are open.
            let outcome = unsafe { record(VERSIONS[1], &settings[1], &mut plan) };
            let fails = plan.failing == 3 || plan.sound_rate > 0;
            let text = "Failed to compress the video, cancelling video capture.\n";
            assert_eq!(outcome.messages.contains(text), fails);
            assert_eq!(outcome.messages.contains("error 1"), fails);
            assert_eq!(outcome.operations.is_empty(), fails);
        }
    });
}

/// Complete files, made by the real libraries.
#[test]
fn real_files_match() {
    let _video = VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(3);
    let (mut bytes, mut whole) = (0, 0);
    let available = with_libraries(3, |settings| {
        for case in 0..150 {
            let mut plan = random_plan(&mut rng);
            plan.kept = 4_000_000;
            plan.left = 1 << 40;
            if plan.speakers == 7 {
                plan.speakers = 2;
            }
            let outcome = compare(settings, &mut plan, &format!("case {case}"));
            let size: i64 = outcome
                .operations
                .iter()
                .map(|operation| operation[2])
                .sum();
            bytes += size;
            whole += usize::from(size > 0 && size <= plan.kept as i64);
            assert!(size == 0 || outcome.data.starts_with(b"OggS"));
        }
    });
    if available {
        println!("{bytes} bytes, {whole} files compared directly");
        assert!(whole > 100);
    } else {
        println!("this computer doesn't have the libraries");
    }
}
