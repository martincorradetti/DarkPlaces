//! The memory and buffers for one frame of `gl_rmain.c` against their Rust replacement: how much is
//! allocated and when, what is printed and counted, and that nothing overwrites other data.

use std::ffi::{c_int, c_void};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::gl_rmain_framedata::*;
use dp_oracle::{Rng, console, gl_rmain_framedata::*};
use dp_render::stats::COUNT;

type Action = unsafe extern "C" fn();

/// A version of the file.
struct Version {
    is_c: bool,
    reset: Action,
    new_frame: Action,
    set_mark: Action,
    return_to_mark: Action,
    allocate: unsafe extern "C" fn(usize) -> *mut c_void,
    store: unsafe extern "C" fn(usize, *const c_void) -> *mut c_void,
    reset_buffers: Action,
    new_frame_of_buffers: Action,
    store_in_buffer:
        unsafe extern "C" fn(usize, *const c_void, c_int, *mut c_int) -> *mut MeshBuffer,
}

const VERSIONS: [Version; 2] = [
    Version {
        is_c: true,
        reset: c_R_FrameData_Reset,
        new_frame: c_R_FrameData_NewFrame,
        set_mark: c_R_FrameData_SetMark,
        return_to_mark: c_R_FrameData_ReturnToMark,
        allocate: c_R_FrameData_Alloc,
        store: c_R_FrameData_Store,
        reset_buffers: c_R_BufferData_Reset,
        new_frame_of_buffers: c_R_BufferData_NewFrame,
        store_in_buffer: c_R_BufferData_Store,
    },
    Version {
        is_c: false,
        reset: R_FrameData_Reset,
        new_frame: R_FrameData_NewFrame,
        set_mark: R_FrameData_SetMark,
        return_to_mark: R_FrameData_ReturnToMark,
        allocate: R_FrameData_Alloc,
        store: R_FrameData_Store,
        reset_buffers: R_BufferData_Reset,
        new_frame_of_buffers: R_BufferData_NewFrame,
        store_in_buffer: R_BufferData_Store,
    },
];

/// All threads use the same memory for frames.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does the same with both versions. What they print, count and allocate has to be the same, too.
fn both<T>(mut run: impl FnMut(&Version) -> T) -> ([T; 2], String) {
    let mut seen = Vec::new();
    let results = [0, 1].map(|i| {
        let version = &VERSIONS[i];
        // SAFETY: these have no conditions.
        let before = unsafe { oracle_allocations() };
        let result = run(version);
        // SAFETY: the list has this many numbers, and nothing changes them now.
        let (statistics, blocks, last) = unsafe {
            let list = oracle_frame_statistics(version.is_c).cast::<[c_int; COUNT]>();
            (
                *list,
                oracle_allocations() - before,
                oracle_last_allocation(),
            )
        };
        let text = String::from_utf8(console()).unwrap();
        seen.push((text, statistics.to_vec(), blocks, last));
        result
    });
    assert_eq!(seen[0], seen[1]);
    (results, seen.swap_remove(0).0)
}

/// Starts without any memory, and with these settings for the memory and the kinds of buffers.
fn start(sizes: [f32; KINDS + 1]) {
    // SAFETY: nothing uses the memory now.
    unsafe {
        for (i, size) in sizes.into_iter().enumerate() {
            oracle_set_frame_size(i as c_int - 1, size);
        }
        both(|version| {
            (version.reset)();
            (version.reset_buffers)();
        });
        for is_c in [false, true] {
            oracle_frame_statistics(is_c).write_bytes(0, COUNT);
        }
    }
}

fn bytes(rng: &mut Rng, size: usize) -> Vec<u8> {
    let first = rng.below(256) as u8;
    (0..size)
        .map(|i| first.wrapping_add((i * 7) as u8))
        .collect()
}

/// A size that is small most of the time.
fn size(rng: &mut Rng, largest: usize) -> usize {
    let largest = match rng.below(40) {
        0 => largest,
        1..5 => largest / 16,
        _ => 3000,
    };
    rng.below(largest + 1)
}

#[test]
fn memory_matches() {
    let _guard = lock();
    let mut counts = [0; 9];
    for seed in 0..60 {
        let rng = &mut Rng(seed);
        start([[0.0, 0.1, 0.5, 3.0][seed as usize % 4], 4.0, 1.0, 1.0, 0.25]);
        // The memory of this frame, with what has to be there, and how many there were at the mark.
        let mut parts: Vec<([*mut u8; 2], Vec<u8>)> = Vec::new();
        let mut mark = 0;
        // SAFETY: only parts that were not taken back are used, and they have these sizes.
        unsafe {
            for _ in 0..400 {
                let mut text = String::new();
                match rng.below(60) {
                    0..3 => {
                        text = both(|version| (version.new_frame)()).1;
                        parts.clear();
                        mark = 0;
                        counts[0] += 1;
                    }
                    3 => {
                        both(|version| (version.reset)());
                        parts.clear();
                        mark = 0;
                        counts[1] += 1;
                    }
                    4 => {
                        let size = [0.0, 0.07, 0.2, 1.0, 2.5, -0.0][rng.below(6)];
                        oracle_set_frame_size(-1, size);
                    }
                    5..9 => {
                        both(|version| (version.set_mark)());
                        mark = parts.len();
                    }
                    9..13 => {
                        both(|version| (version.return_to_mark)());
                        parts.truncate(mark);
                        counts[2] += 1;
                    }
                    kind => {
                        let size = size(rng, 3 << 20);
                        let data = bytes(rng, size);
                        let source = if kind % 8 == 0 {
                            std::ptr::null()
                        } else {
                            data.as_ptr().cast()
                        };
                        let (places, printed) = both(|version| {
                            if kind % 2 == 0 {
                                (version.store)(size, source)
                            } else {
                                (version.allocate)(size)
                            }
                        });
                        let places = places.map(|place| place.cast::<u8>());
                        for place in places {
                            assert_eq!(place.addr() % 16, 0);
                            if kind % 2 == 0 && kind % 8 != 0 {
                                assert!(std::slice::from_raw_parts(place, size) == data);
                                counts[3] += 1;
                            } else {
                                place.copy_from_nonoverlapping(data.as_ptr(), size);
                            }
                        }
                        text = printed;
                        // After the mark, all of the new memory is taken back at once.
                        if !text.is_empty() {
                            mark = mark.min(parts.len());
                            counts[4] += 1;
                        }
                        parts.push((places, data));
                    }
                }
                counts[5] += text.lines().count().saturating_sub(1);
            }
            for (places, data) in &parts {
                for &place in places {
                    assert!(std::slice::from_raw_parts(place, data.len()) == data);
                    counts[6] += 1;
                }
            }
        }
    }
    assert!(counts[..7].iter().all(|&count| count > 10), "{counts:?}");
    start([0.5; 5]);
}

#[test]
fn buffers_match() {
    let _guard = lock();
    let mut counts = [0; 6];
    for seed in 0..60 {
        let rng = &mut Rng(seed);
        start([0.5, 0.25, 0.3, 1.0, [0.25, 0.0][seed as usize % 2]]);
        // SAFETY: the buffers exist until the next frame but one.
        unsafe {
            r_uniformbufferalignment = [1, 16, 32, 64, 256][rng.below(5)];
            let mut parts = Vec::new();
            for _ in 0..300 {
                match rng.below(60) {
                    0..4 => {
                        let (_, text) = both(|version| (version.new_frame_of_buffers)());
                        parts.clear();
                        counts[0] += 1;
                        counts[1] += text.matches("free a buffer").count();
                    }
                    4 => {
                        both(|version| (version.reset_buffers)());
                        parts.clear();
                        counts[2] += 1;
                    }
                    5 => {
                        let kind = rng.below(KINDS) as c_int;
                        let size = [0.0, 0.25, 0.7, 2.0, 1000.0, -3.0][rng.below(6)];
                        // The largest ones only sometimes, because they are slow.
                        if size < 1000.0 || rng.below(8) == 0 {
                            oracle_set_frame_size(kind, size);
                        }
                    }
                    _ => {
                        let kind = rng.below(KINDS) as c_int;
                        let size = size(rng, 2 << 20);
                        let data = bytes(rng, size);
                        let (places, text) = both(|version| {
                            let mut offset = -1;
                            let data = data.as_ptr().cast();
                            let buffer = (version.store_in_buffer)(size, data, kind, &mut offset);
                            (buffer, offset)
                        });
                        assert_eq!(places[0].1, places[1].1);
                        let alignment = if kind == 3 {
                            r_uniformbufferalignment
                        } else {
                            16
                        };
                        assert_eq!(places[0].1 % alignment, 0);
                        counts[3] += text.matches("new buffer").count();
                        counts[4] += text.matches(" to ").count();
                        parts.push((places, data));
                    }
                }
            }
            for (places, data) in &parts {
                for &(buffer, offset) in places {
                    let place = oracle_buffer_data(buffer).add(offset as usize);
                    assert!(std::slice::from_raw_parts(place, data.len()) == data);
                    counts[5] += 1;
                }
            }
        }
    }
    assert!(counts.iter().all(|&count| count > 10), "{counts:?}");
    start([0.5; 5]);
}

/// Data that is as large as a buffer still fits.
#[test]
fn sizes_can_be_equal() {
    let _guard = lock();
    for (megabytes, size) in [
        (0.25, 1 << 20),
        (1.0, 1 << 20),
        (1.0, 2 << 20),
        (3.0, 256 << 20),
    ] {
        start([0.5, megabytes, 1.0, 1.0, 0.25]);
        let data = vec![7_u8; size];
        both(|version| {
            let mut offset = -1;
            // SAFETY: the data has this size.
            unsafe { (version.store_in_buffer)(size, data.as_ptr().cast(), 0, &mut offset) };
            offset
        });
    }
    start([0.5; 5]);
}

/// Nothing is larger than 256 MB.
#[test]
fn too_much_ends_the_engine() {
    let _guard = lock();
    start([0.5, 200.0, 1.0, 1.0, 1.0]);
    unsafe extern "C" fn store<const IS_C: bool>() {
        let mut offset = 0;
        let version = &VERSIONS[usize::from(!IS_C)];
        // SAFETY: this ends before it looks at the data.
        unsafe { (version.store_in_buffer)((256 << 20) + 1, std::ptr::null(), 0, &mut offset) };
    }
    // SAFETY: nothing is in use when this leaves the functions.
    let (ended, text) = both(|version| unsafe {
        oracle_catch_call(if version.is_c {
            store::<true>
        } else {
            store::<false>
        })
    });
    assert_eq!(ended, [true; 2]);
    let wanted =
        "error: system: R_BufferData_Store: failed to create a new buffer of sufficient size";
    assert!(text.contains(wanted), "{text}");
    start([0.5; 5]);
}
