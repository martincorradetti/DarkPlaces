//! `cap_avi.c` against its Rust replacement: the same bytes, written to the same places of the
//! file in the same order, for videos of all kinds. Some don't fit on the disk, some are
//! written to a pipe, and some are so long that they have several parts.

use std::ffi::{CStr, CString, c_int};
use std::mem::offset_of;
use std::sync::{Mutex, PoisonError};

use dp_ffi::cap_avi::*;
use dp_oracle::sound::oracle_allocations;
use dp_oracle::wad::oracle_open_files;
use dp_oracle::{Rng, cap_avi::*, console};

/// There is only one video at a time.
static VIDEO: Mutex<()> = Mutex::new(());

const VERSIONS: [unsafe extern "C" fn(); 2] = [
    c_SCR_CaptureVideo_Avi_BeginVideo,
    SCR_CaptureVideo_Avi_BeginVideo,
];

#[test]
fn layout_matches() {
    let mut c = [0; 64];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_recording_layout(c.as_mut_ptr()) };
    let rust = [
        size_of::<Recording>(),
        offset_of!(Recording, height),
        offset_of!(Recording, frame_rate),
        offset_of!(Recording, frame_step),
        offset_of!(Recording, sound_rate),
        offset_of!(Recording, channels),
        offset_of!(Recording, frame),
        offset_of!(Recording, samples),
        offset_of!(Recording, screen_width),
        offset_of!(Recording, screen_height),
        offset_of!(Recording, name),
        offset_of!(Recording, picture),
        offset_of!(Recording, scale),
        offset_of!(Recording, range),
        offset_of!(Recording, error),
        offset_of!(Recording, format),
        offset_of!(Recording, extension),
        offset_of!(Recording, file),
        offset_of!(Recording, end),
        offset_of!(Recording, add_picture),
        offset_of!(Recording, add_sound),
        offset_of!(Recording, state),
        size_of_val(&FORMAT),
        size_of::<SoundFrame>(),
        SOUND_BLOCK,
        FORMAT as usize,
    ];
    assert_eq!(c[..count], rust);
}

/// A video.
struct Plan {
    name: &'static CStr,
    size: [c_int; 2],
    rate: f64,
    step: c_int,
    sound_rate: c_int,
    screen: [c_int; 2],
    pixel_height: f32,
    version: CString,
    pipe: bool,
    /// Space on the disk. If it is negative, only the write with this number fails.
    left: i64,
    /// How much of the file is compared directly.
    kept: usize,
    gamma: f64,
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
    /// How many blocks of memory there were after each step, and the size of the last one if it
    /// is large.
    blocks: Vec<(c_int, usize)>,
}

unsafe extern "C" {
    fn oracle_last_allocation() -> usize;
}

/// How many more blocks of memory there are than `before`, and the size of the last one if it is
/// large. The smaller ones are what each version remembers.
fn memory(before: c_int) -> (c_int, usize) {
    // SAFETY: only numbers.
    unsafe {
        let last = oracle_last_allocation();
        let size = if last >= 2048 { last } else { 0 };
        (oracle_allocations() - before, size)
    }
}

/// Writes a video.
///
/// # Safety
///
/// The caller must have the lock.
unsafe fn record(begin: unsafe extern "C" fn(), plan: &mut Plan) -> Outcome {
    let (scale, range) = colors(plan.gamma);
    let mut blocks = Vec::new();
    // SAFETY: the caller guarantees this, and the pictures have the right size.
    unsafe {
        let before = oracle_allocations();
        let [width, height] = plan.size;
        oracle_prepare_video(
            plan.name.as_ptr(),
            width,
            height,
            plan.rate,
            plan.step,
            plan.sound_rate,
            plan.screen[0],
            plan.screen[1],
            plan.pixel_height,
            plan.version.as_ptr(),
            plan.pipe,
            plan.left,
            plan.kept,
        );
        oracle_set_colors(&*scale, &*range);
        begin();
        oracle_print_video();
        blocks.push(memory(before));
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
                blocks.push(memory(before));
            }
            oracle_end_video();
            oracle_print_video();
        }
        assert_eq!(oracle_open_files(), 0);
        assert_eq!(oracle_allocations(), before);
        let outcome = Outcome {
            messages: String::from_utf8_lossy(&console()).into_owned(),
            operations: operations().to_vec(),
            data: std::slice::from_raw_parts(oracle_video_data(), plan.kept).to_vec(),
            blocks,
        };
        oracle_free_video();
        outcome
    }
}

/// Writes a video with both versions, and returns what C did.
fn compare(plan: &mut Plan, what: &str) -> Outcome {
    let picture = plan.picture.clone();
    let [c, rust] = VERSIONS.map(|begin| {
        plan.picture.copy_from_slice(&picture);
        // SAFETY: the callers have the lock.
        unsafe { record(begin, plan) }
    });
    assert_eq!(c.messages, rust.messages, "{what}");
    let differs = (c.operations.iter().zip(&rust.operations)).position(|(c, rust)| c != rust);
    if let Some(i) = differs {
        let (c, rust) = (c.operations[i], rust.operations[i]);
        panic!("{what}: operation {i} is {c:?} and {rust:?}");
    }
    assert_eq!(c.operations.len(), rust.operations.len(), "{what}");
    assert!(c.data == rust.data, "{what}: other bytes");
    assert_eq!(c.blocks, rust.blocks, "{what}");
    c
}

/// How large the file is.
fn file_size(outcome: &Outcome) -> i64 {
    let ends = outcome.operations.iter().map(
        |&[kind, place, size, _]| {
            if kind == 0 { place + size } else { 0 }
        },
    );
    ends.max().unwrap_or(0)
}

fn sound(rng: &mut Rng) -> Step {
    let count = [0, 1, 2048, rng.below(2048), rng.below(300), rng.below(300)][rng.below(6)];
    let volume = [0.1, 1.0, 1.0, 40.0][rng.below(4)];
    let sample = |rng: &mut Rng| match rng.below(20) {
        0 => [-1.0, 1.0, 32767.0 / 32768.0, 0.0, -0.0, 1e-30][rng.below(6)],
        _ => (rng.signed() * volume) as f32,
    };
    let frame = |_| std::array::from_fn(|_| sample(rng));
    Step::Sound((0..count).map(frame).collect())
}

fn random_plan(rng: &mut Rng) -> Plan {
    let size = [0; 2].map(|_| match rng.below(4) {
        0 => 2 + rng.below(8),
        1 => 2 * (1 + rng.below(40)),
        _ => 1 + rng.below(90),
    });
    let pixels = size[0] * size[1];
    let steps = match rng.below(8) {
        0 => 0,
        1 => 200 + rng.below(700),
        _ => rng.below(30),
    };
    let has_sound = rng.below(3) > 0;
    let steps: Vec<_> = (0..steps)
        .map(|_| match rng.below(2) {
            0 if has_sound => sound(rng),
            _ => Step::Picture([1, 1, 1, 0, 2, 5, -1][rng.below(7)]),
        })
        .collect();
    let screen = [
        [640, 480],
        [1920, 1080],
        [1280, 1024],
        [1366, 768],
        [1 + rng.below(4000), 1 + rng.below(4000)],
    ][rng.below(5)];
    let length = [0, 1, 12, 13, 40, 126, 127, rng.below(128)][rng.below(8)];
    let size_of_file = 25_000 + steps.len() * pixels * 2;
    Plan {
        name: [c"video/dpvideo001", c"video/a.b c", c"video/", c"locked"][rng.below(40) / 11],
        size: size.map(|size| size as c_int),
        rate: [
            30.0,
            1.0,
            2.0,
            f64::from(29.97_f32),
            1001.0,
            64064.0,
            1.0 + rng.signed().abs() * 200.0,
        ][rng.below(7)],
        step: [1, 1, 1, 2, 7, 64, -1][rng.below(7)],
        sound_rate: match has_sound {
            true => [8000, 11025, 44100, 48000, 192_000][rng.below(5)],
            false => 0,
        },
        screen: screen.map(|size| size as c_int),
        pixel_height: [1.0, 1.0, 1.0, 0.5, 1.0667, 2.0, 1e-4][rng.below(7)],
        version: CString::new(vec![b'v'; length]).unwrap(),
        pipe: rng.below(5) == 0,
        left: match rng.below(5) {
            1 => {
                let most = [20, 220, 400][rng.below(3)];
                -1 - rng.below(most) as i64
            }
            0 => {
                let most = [23_000, size_of_file, size_of_file][rng.below(3)];
                rng.below(most) as i64
            }
            _ => 1 << 40,
        },
        kept: size_of_file * 3,
        gamma: [1.0, 1.0, 2.2, 0.4][rng.below(4)],
        steps,
        picture: (0..pixels * 4).map(|_| rng.bits() as u8).collect(),
    }
}

#[test]
fn files_match() {
    let _video = VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(1);
    let mut once = 0;
    let (mut odd, mut errors, mut pipes, mut locked, mut hints) = (0, 0, 0, 0, 0);
    let (mut indices, mut bytes, mut whole, mut grown) = (0, 0, 0, 0);
    for case in 0..6_000 {
        let mut plan = random_plan(&mut rng);
        let outcome = compare(&mut plan, &format!("case {case}"));
        let size = file_size(&outcome);
        bytes += size;
        whole += u32::from(size > 0 && size <= plan.kept as i64);
        odd += u32::from(plan.size[0] % 2 * plan.size[1] % 2 == 1);
        errors += u32::from(outcome.messages.contains("error 1") && plan.left < 1 << 40);
        once += u32::from(outcome.messages.contains("error 1") && plan.left < 0);
        pipes += u32::from(plan.pipe);
        locked += u32::from(outcome.messages.contains("Failed to open"));
        hints += u32::from(outcome.messages.contains("invalid size hint"));
        indices += u32::from(outcome.data.windows(4).any(|name| name == b"idx1"));
        grown += u32::from(plan.steps.len() > 600);
    }
    println!(
        "{bytes} bytes, {whole} compared directly, {odd} odd, {errors} without space, {once} of them once, \
         {pipes} pipes, {locked} locked, {hints} wrong sizes, {indices} indices, {grown} long"
    );
    assert!(odd > 600 && once > 300 && errors > 900 && pipes > 1000 && locked > 700);
    assert!(hints > 80 && indices > 2500 && grown > 200 && whole > 4000);
}

/// Videos with many large pictures. The bytes of these are only compared in part.
#[test]
fn long_files_match() {
    let _video = VIDEO.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rng = Rng(2);
    let mut most = 0;
    let mut parts = |outcome: &Outcome| {
        let count = outcome.messages.matches("Finishing another chunk").count();
        most = most.max(count);
        count
    };
    let large = |rng: &mut Rng, size: [c_int; 2]| {
        let mut plan = random_plan(rng);
        (plan.name, plan.size, plan.pipe, plan.left) = (c"video/large", size, false, 1 << 42);
        plan.picture = (0..size[0] * size[1] * 4).map(|i| (i / 64) as u8).collect();
        plan.steps.clear();
        plan
    };
    for case in 0..9 {
        let size = [[4096, 2160], [3839, 2159], [5120, 2880]][case % 3];
        let mut plan = large(&mut rng, size);
        for _ in 0..4 {
            if case % 4 > 0 {
                plan.steps.extend((0..3).map(|_| sound(&mut rng)));
            }
            let count = [1, 40, 90, 150][rng.below(4)];
            plan.steps.push(Step::Picture(count));
        }
        plan.steps.push(Step::Picture(100));
        if case % 6 == 5 {
            plan.left = 1_100_000_000;
        }
        let outcome = compare(&mut plan, &format!("case {case}"));
        assert!(parts(&outcome) > 0, "{}", outcome.messages);
    }
    // How much sound fits in the first part after some pictures, to the sample.
    let mut has_two = |samples: usize| {
        let mut plan = large(&mut Rng(3), [1024, 1024]);
        plan.sound_rate = 44100;
        plan.steps.push(Step::Picture(680));
        let sounds = (0..samples).step_by(2048);
        plan.steps
            .extend(sounds.map(|i| Step::Sound(vec![[0.5; 8]; (samples - i).min(2048)])));
        parts(&compare(&mut plan, &format!("{samples} samples"))) > 0
    };
    let (mut fits, mut overflows) = (0, 1 << 20);
    while overflows - fits > 1 {
        let samples = (fits + overflows) / 2;
        *(if has_two(samples) {
            &mut overflows
        } else {
            &mut fits
        }) = samples;
    }
    println!("{fits} samples fit");
    assert!(fits > 0 && has_two(fits + 1));
    // More parts than the header has space for.
    let mut plan = large(&mut rng, [8192, 8192]);
    plan.sound_rate = 48000;
    for _ in 0..4 {
        plan.steps
            .extend([sound(&mut rng), Step::Picture(1610), sound(&mut rng)]);
    }
    let outcome = compare(&mut plan, "a very long video");
    assert!(parts(&outcome) > 640);
    println!("{} GiB", file_size(&outcome) >> 30);
}
