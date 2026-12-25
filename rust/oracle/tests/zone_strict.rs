//! The strict mode of the memory system has to find mistakes that are made here on purpose.
#![cfg(feature = "memory_diagnostics")]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::zone::*;
use dp_oracle::console;
use dp_oracle::zone::*;

/// There is only one memory system.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

fn printed() -> String {
    String::from_utf8(console()).unwrap()
}

/// Starts the memory system with these arguments, which have to be constants.
fn start(arguments: &'static [&'static CStr]) {
    let mut all = vec![c"darkplaces".as_ptr()];
    all.extend(arguments.iter().map(|argument| argument.as_ptr()));
    let count = all.len() as c_int;
    all.push(std::ptr::null());
    // SAFETY: nothing uses the memory system now, and the list stays.
    unsafe {
        *Bridge_FrameCounter() = 5;
        oracle_set_arguments(count, all.leak().as_ptr());
        Memory_Init();
        Memory_Init_Commands();
    }
    console();
}

fn go_on(value: c_int) {
    MEMORY_GO_ON.change(value as f32);
    console();
}

/// Calls something that may end the engine. Returns whether it did, and what was printed.
fn caught<F: FnMut()>(mut call: F) -> (bool, String) {
    unsafe extern "C" fn run<F: FnMut()>(call: *mut c_void) {
        // SAFETY: the function below passes its own closure.
        unsafe { (*call.cast::<F>())() }
    }
    // SAFETY: an error only skips frames without destructors that matter.
    let ended = unsafe { oracle_catch_with(run::<F>, (&raw mut call).cast()) };
    (ended, printed())
}

fn block(size: usize, line: c_int) -> *mut u8 {
    // SAFETY: the pool exists.
    unsafe { _Mem_Alloc(zonemempool, null_mut(), size, 16, c"made.c".as_ptr(), line) }.cast()
}

fn free(data: *mut u8, line: c_int) {
    // SAFETY: the strict mode finds out whether the block exists.
    unsafe { _Mem_Free(data.cast(), c"freed.c".as_ptr(), line) };
}

fn command(words: &[&CStr]) -> (bool, String) {
    let texts: Vec<*const c_char> = words.iter().map(|word| word.as_ptr()).collect();
    // SAFETY: the command is known, and gets strings.
    let ended = unsafe {
        let function = oracle_known_command(texts[0]);
        oracle_try_command(function, texts.len() as c_int, texts.as_ptr())
    };
    (ended, printed())
}

#[track_caller]
fn expect(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no {part:?} in {text}");
    }
}

/// Makes a mistake in a fresh memory system that stops, and in one that goes on, and returns what
/// both print. The second has to work afterwards.
fn both_ways(mistake: impl Fn()) -> [String; 2] {
    start(&[c"-memdebug", c"strict"]);
    go_on(0);
    let (ended, stopped) = caught(&mistake);
    assert!(ended, "{stopped}");
    expect(&stopped, &["error: system: Memory mistake: "]);
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    let (ended, went_on) = caught(&mistake);
    assert!(!ended, "{went_on}");
    let (ended, text) = command(&[c"memcheck"]);
    assert!(!ended);
    expect(&text, &["blocks in 2 pools are as they should be."]);
    go_on(0);
    [stopped, went_on]
}

#[test]
fn wrong_frees_are_found() {
    let _guard = lock();
    for text in both_ways(|| {
        let data = block(24, 3);
        free(data, 4);
        free(data, 5);
    }) {
        expect(
            &text,
            &[
                "Memory mistake: a block was freed again\n",
                " of 24 bytes at 0x",
                " in the pool Zone\n",
                "  allocated at made.c:3 in frame 5 by thread ",
                "  freed at freed.c:4 in frame 5",
                "  noticed at freed.c:5 in frame 5",
                "create memmistakes.txt wb 0",
            ],
        );
    }
    for text in both_ways(|| {
        let data = block(24, 3);
        free(data.wrapping_add(8), 5);
        free(data, 4);
    }) {
        expect(
            &text,
            &[
                "there is no block at this address\n",
                " is 8 bytes inside of it\n",
                "  allocated at made.c:3",
                "  noticed at freed.c:5",
            ],
        );
    }
    for text in both_ways(|| {
        let mut own = [0_u64; 40];
        free((&raw mut own[20]).cast(), 6);
    }) {
        expect(&text, &["there is no block at this address\n  address 0x"]);
        assert!(!text.contains("allocated at"));
    }
    // Another size for a block that is gone gives a new one.
    for text in both_ways(|| {
        let data = block(24, 3);
        free(data, 4);
        // SAFETY: as in `free`.
        let new = unsafe {
            let file = c"resized.c".as_ptr();
            _Mem_Alloc(zonemempool, data.cast(), 8, 16, file, 9).cast::<u8>()
        };
        // SAFETY: the new block has this size.
        assert!((0..8).all(|i| unsafe { *new.add(i) } == 0));
        free(new, 7);
    }) {
        expect(&text, &["freed again\n", "noticed at resized.c:9"]);
    }
}

#[test]
fn wrong_writes_are_found() {
    let _guard = lock();
    for (offset, count, parts) in [
        (
            24,
            1,
            [
                "past the end of a block\n",
                "  1 bytes changed, the first one 0 bytes after the end. Now there: ",
            ],
        ),
        (
            30,
            2,
            [
                "past the end of a block\n",
                "  2 bytes changed, the first one 6 bytes after the end. Now there: 07 07",
            ],
        ),
        (
            60,
            1,
            [
                "past the end of a block\n",
                "  1 bytes changed, the first one 36 bytes after the end. Now there: 07\n",
            ],
        ),
        (
            -9,
            2,
            [
                "in front of a block\n",
                " bytes in front of the data. Now there: ",
            ],
        ),
        (
            -70,
            3,
            [
                "in front of a block\n",
                " bytes in front of the data. Now there: ",
            ],
        ),
    ] {
        for when in 0..4 {
            let texts = both_ways(|| {
                let data = block(24, 3);
                // SAFETY: all of this is in the memory of the block.
                unsafe {
                    data.offset(offset).write_bytes(7, count);
                    let place = c"looked.c".as_ptr();
                    match when {
                        0 => free(data, 4),
                        1 => _Mem_CheckSentinels(data.cast(), place, 4),
                        2 => _Mem_CheckSentinelsGlobal(place, 4),
                        _ => _Mem_EmptyPool(zonemempool, place, 4),
                    }
                }
            });
            for text in texts {
                expect(&text, &parts);
                expect(&text, &["  allocated at made.c:3", "c:4 in frame 5"]);
            }
        }
    }
}

#[test]
fn writes_into_freed_blocks_are_found() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict", c"-memkeep", c"1"]);
    let data = block(24, 3);
    free(data, 4);
    // SAFETY: the block is kept.
    unsafe { data.add(5).write_bytes(1, 3) };
    let (ended, text) = command(&[c"memcheck"]);
    assert!(ended);
    let parts = [
        "something was written into a freed block\n",
        "  allocated at made.c:3",
        "  freed at freed.c:4",
        "  3 bytes changed, the first one at place 5. Now there: 01 01 01 dd",
    ];
    expect(&text, &parts);
    // Also when it isn't kept any longer.
    start(&[c"-memdebug", c"strict", c"-memkeep", c"1"]);
    go_on(1);
    let data = block(24, 3);
    free(data, 4);
    // SAFETY: as above.
    unsafe { data.add(5).write_bytes(1, 3) };
    let (ended, text) = caught(|| {
        for _ in 0..300 {
            free(block(10_000, 8), 9);
        }
    });
    assert!(!ended);
    expect(&text, &parts);
    let (_, report) = command(&[c"memreport"]);
    expect(&report, &["mode strict\n", "Strict: 1 mistakes so far, "]);
    go_on(0);
}

#[test]
fn only_some_mistakes_are_reported() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict", c"-memwidth", c"100"]);
    go_on(1);
    MEMORY_REPORTS.change(3.0);
    console();
    let blocks: Vec<_> = (0..5).map(|i| block(24, i)).collect();
    for &data in &blocks {
        // SAFETY: the check area is that wide.
        unsafe { *data.add(24 + 104) = 1 };
    }
    let (ended, text) = command(&[c"memcheck"]);
    assert!(!ended);
    assert_eq!(text.matches("Memory mistake: ").count(), 3, "{text}");
    expect(&text, &["and 2 more\n", "as many as memory_reports allows"]);
    let (ended, text) = caught(|| free(blocks[0], 1));
    assert!(!ended && text.is_empty());
    let (ended, text) = caught(|| free(blocks[0], 1));
    assert!(!ended && text.is_empty(), "{text}");
    go_on(0);
    MEMORY_REPORTS.change(20.0);
}

/// Pools that don't exist, and a list that is damaged. The engine can't go on after these.
#[test]
fn mistakes_are_found_at_the_end() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict"]);
    go_on(0);
    // SAFETY: the area behind a block belongs to it.
    unsafe { block(24, 3).add(26).write(1) };
    let (ended, text) = caught(|| {
        // SAFETY: nothing uses the memory system afterwards.
        unsafe { Memory_Shutdown() }
    });
    assert!(ended, "{text}");
    expect(
        &text,
        &[
            "  1 bytes changed, the first one 2 bytes after the end",
            "noticed at zone.rs:",
        ],
    );
}

#[test]
fn damaged_lists_end_the_engine() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    // SAFETY: only the address of the pool is used, and the damage is in the memory of a block.
    unsafe {
        let mut pool = _Mem_AllocPool(c"gone".as_ptr(), 0, null_mut(), c"pool.c".as_ptr(), 1);
        let gone = pool;
        _Mem_FreePool(&raw mut pool, c"pool.c".as_ptr(), 2);
        let (ended, text) = caught(|| {
            _Mem_Alloc(gone, null_mut(), 5, 16, c"made.c".as_ptr(), 3);
        });
        assert!(ended);
        expect(
            &text,
            &["Mem_Alloc: there is no such pool (alloc at made.c:3)"],
        );
        let (ended, text) = caught(|| _Mem_EmptyPool(gone, c"pool.c".as_ptr(), 4));
        assert!(ended);
        expect(
            &text,
            &["Mem_EmptyPool: pool is already free (emptypool at pool.c:4)"],
        );

        let data = block(24, 3);
        let link = data.sub(48).cast::<usize>();
        *link ^= 64;
        let (ended, text) = caught(|| free(data, 4));
        *link ^= 64;
        assert!(ended);
        expect(&text, &["the list of the pool is damaged"]);
    }
    go_on(0);
}

/// Without a lock, only one thread may use the memory.
#[test]
fn threads_without_a_lock_are_found() {
    let _guard = lock();
    start(&[]);
    // SAFETY: this removes the lock.
    unsafe { Memory_Shutdown() };
    let data = block(5, 1).addr();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let data = std::ptr::with_exposed_provenance_mut(data);
            let (ended, text) = caught(|| free(data, 2));
            assert!(ended);
            expect(&text, &["without a lock only the main thread can"]);
        });
    });
}

#[test]
fn notices_and_leaks_are_listed() {
    let _guard = lock();
    start(&[c"-memleaks", c"-memdebug", c"track"]);
    let sound = c"snd_mix.c".as_ptr();
    // SAFETY: the pools and blocks exist.
    unsafe {
        let mut pool = _Mem_AllocPool(c"sound".as_ptr(), 0, null_mut(), sound, 1);
        let mut data = null_mut();
        for _ in 0..3 {
            data = _Mem_Alloc(pool, null_mut(), 10, 16, sound, 2);
            _Mem_Free(data, c"gl_draw.c".as_ptr(), 3);
            data = _Mem_Alloc(pool, null_mut(), 10, 16, sound, 2);
            _Mem_Free(data, c"snd_main.c".as_ptr(), 3);
        }
        assert!(!data.is_null());
        data = _Mem_Alloc(pool, null_mut(), 10, 16, sound, 4);
        data = _Mem_Alloc(zonemempool, data, 20, 16, sound, 5);
        let pointer = pool.addr();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let pool = std::ptr::with_exposed_provenance_mut(pointer);
                _Mem_Alloc(pool, null_mut(), 1, 1, c"snd_mix.c".as_ptr(), 6);
            });
        });
        let (_, text) = command(&[c"memnotices"]);
        expect(
            &text,
            &[
                "        3 from snd_mix.c:2 (sound, pool sound) freed at gl_draw.c:3\n",
                "        1 from snd_mix.c:4 (sound, pool sound) moved to the pool Zone at snd_mix.c:5\n",
                "        1 uses of the pool sound of thread ",
            ],
        );
        assert_eq!(text.lines().count(), 3, "{text}");

        let (_, text) = command(&[c"memleaks"]);
        expect(&text, &["Use memmark first."]);
        let (_, text) = command(&[c"memmark"]);
        expect(&text, &["after frame 5"]);
        // Only what is more counts.
        _Mem_Free(data, sound, 7);
        _Mem_Alloc(zonemempool, null_mut(), 20, 16, sound, 5);
        _Mem_Alloc(zonemempool, null_mut(), 300, 16, c"host.c".as_ptr(), 8);
        _Mem_Alloc(zonemempool, null_mut(), 300, 16, c"host.c".as_ptr(), 8);
        let (_, text) = command(&[c"memleaks"]);
        expect(
            &text,
            &[
                "More than in frame 5: 2 blocks\n",
                "  host.c:8\n",
                "  600 B         2      300 B  engine\n",
            ],
        );
        assert!(!text.contains("snd_mix"), "{text}");
        let (_, text) = command(&[c"memleaks", c"x"]);
        expect(&text, &["usage: memleaks [lines]"]);

        // Commands are known to be kept.
        _Mem_Alloc(zonemempool, null_mut(), 300, 16, c"cmd.c".as_ptr(), 8);

        _Mem_FreePool(&raw mut pool, sound, 9);
        // The report at the end is a file.
        Memory_Shutdown();
        let mut length = 0;
        let written = oracle_written(&raw mut length);
        let text = std::slice::from_raw_parts(written, length);
        let text = std::str::from_utf8(text).unwrap();
        expect(
            text,
            &[
                "Not freed at the end: ",
                " blocks, and 1 from places that are known for it\n",
                "  host.c:8\n",
                "  snd_mix.c:5\n",
            ],
        );
        assert!(!text.contains("snd_mix.c:2"));
        assert!(!text.contains("cmd.c"));
    }
}

#[test]
fn the_mode_decides_what_is_known() {
    let _guard = lock();
    for (mode, tracks) in [(c"count", false), (c"track", true), (c"other", true)] {
        start(match mode.to_bytes() {
            b"count" => &[c"-memdebug", c"count"],
            b"track" => &[c"-memdebug", c"track"],
            _ => &[c"-memdebug", c"other"],
        });
        let data = block(10, 1);
        std::thread::sleep(std::time::Duration::from_millis(30));
        free(data, 2);
        let kept = block(20, 3);
        let (_, text) = command(&[c"memtop", c"places"]);
        assert_eq!(text.contains("lifetime"), tracks, "{text}");
        let old = text.lines().find(|line| line.ends_with(":1"));
        assert_eq!(old.is_some(), tracks, "{text}");
        if let Some(line) = old {
            // The lifetime of the only block, twice.
            let words: Vec<_> = line.split_whitespace().rev().skip(1).collect();
            let time: f64 = words[1].parse().unwrap();
            assert_eq!((words[0], words[1]), ("ms", words[3]), "{text}");
            assert!((30.0..900.0).contains(&time), "{text}");
        } else {
            // Nothing in front of the data can be trusted if the check value there is wrong.
            // SAFETY: the block belongs to this test, and gets its check value back.
            unsafe {
                let check = kept.cast::<u32>().sub(1);
                *check ^= 1;
                let (_, text) = command(&[c"memtop", c"places"]);
                assert!(text.contains("  unknown:0\n"), "{text}");
                *check ^= 1;
            }
        }
        free(kept, 4);
    }
}
