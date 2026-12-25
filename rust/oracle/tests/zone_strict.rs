//! The strict mode of the memory system has to find mistakes that are made here on purpose.
#![cfg(feature = "memory_diagnostics")]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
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

/// Does something once while something else is printed.
fn while_printing<F: FnMut()>(call: F, prints: impl FnOnce()) {
    unsafe extern "C" fn run<F: FnMut()>(call: *mut c_void) {
        // SAFETY: the function below passes its own closure, for the last time.
        unsafe {
            if let Some(mut call) = (*call.cast::<Option<F>>()).take() {
                call();
            }
        }
    }
    let mut call = Some(call);
    fn start<F: FnMut()>(call: &mut Option<F>) {
        // SAFETY: the closure exists until this is ended.
        unsafe { oracle_while_printing(Some(run::<F>), (&raw mut *call).cast()) };
    }
    start(&mut call);
    prints();
    // SAFETY: this has no conditions.
    unsafe { oracle_while_printing(None, null_mut()) };
    assert!(call.is_none(), "nothing was printed");
}

/// The links of a block to its neighbours: the previous one and the next one.
fn links(data: *mut u8) -> *mut *mut u8 {
    let layout = memory_layout();
    // SAFETY: the header is in front of the data.
    unsafe { data.sub(layout[0] - layout[1]).cast() }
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
    unsafe { *block(24, 3).add(26) ^= 1 };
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

        // Nothing follows the wrong links, also not while the engine ends.
        for (i, wrong) in [(0, 64), (1, 64), (0, 0), (1, 0x1234_5678)] {
            for value in [0, 1] {
                start(&[c"-memdebug", c"strict"]);
                go_on(value);
                let [before, data, after] = [1, 3, 2].map(|line| block(24, line));
                links(data)
                    .add(i)
                    .write(std::ptr::without_provenance_mut(wrong));
                let (ended, text) = caught(|| free(data, 4));
                assert!(ended);
                expect(
                    &text,
                    &[
                        "error: system: Memory mistake: something was written in front of a block",
                        "  allocated at made.c:3",
                        "  the list of the pool is damaged, so the engine can't go on\n",
                    ],
                );
                let place = c"end.c".as_ptr();
                for data in [data, before, after] {
                    let (ended, text) = caught(|| free(data, 5));
                    assert!(!ended && text.is_empty(), "{text}");
                }
                let (ended, text) = caught(|| _Mem_CheckSentinelsGlobal(place, 6));
                assert!(!ended && text.is_empty(), "{text}");
                let (ended, text) = caught(|| _Mem_EmptyPool(zonemempool, place, 7));
                assert!(ended);
                expect(&text, &["The list of blocks of a pool is damaged"]);
            }
        }

        // They are reported first if there are too many mistakes.
        start(&[c"-memdebug", c"strict"]);
        go_on(1);
        MEMORY_REPORTS.change(1.0);
        let blocks: Vec<_> = (0..20).map(|i| block(24, i)).collect();
        for &data in &blocks {
            *data.add(26) ^= 1;
        }
        *links(blocks[10]) = null_mut();
        let (ended, text) = caught(|| _Mem_CheckSentinelsGlobal(c"end.c".as_ptr(), 8));
        MEMORY_REPORTS.change(20.0);
        assert!(ended);
        expect(&text, &["so the engine can't go on\n", "and 19 more\n"]);

        // The links of the pool itself.
        for i in [0, 1] {
            for has_block in [false, true] {
                for what in 0..5 {
                    start(&[c"-memdebug", c"strict"]);
                    go_on(1);
                    let place = c"pool.c".as_ptr();
                    let pool = _Mem_AllocPool(c"broken".as_ptr(), 0, null_mut(), place, 1);
                    if has_block {
                        _Mem_Alloc(pool, null_mut(), 5, 16, place, 2);
                    }
                    let ring = pool.byte_add(memory_layout()[8]).cast::<*mut u8>();
                    *ring.add(i) = std::ptr::without_provenance_mut(64);
                    // What only prints leaves the blocks out.
                    let (ended, text) = command(&[c"memlist", c"0"]);
                    assert!(!ended);
                    expect(&text, &[" broken ("]);
                    assert!(!text.contains("pool.c:2"), "{text}");
                    let (ended, text) = match what {
                        0 => command(&[c"memcheck"]),
                        1 => caught(|| {
                            _Mem_Alloc(pool, null_mut(), 5, 16, place, 3);
                        }),
                        2 => caught(|| _Mem_EmptyPool(pool, place, 3)),
                        3 => caught(|| {
                            let mut pool = pool;
                            _Mem_FreePool(&raw mut pool, place, 3);
                        }),
                        _ => {
                            developer_memorydebug.change(1.0);
                            let result = caught(|| {
                                _Mem_AllocPool(c"".as_ptr(), 0, null_mut(), place, 3);
                            });
                            developer_memorydebug.change(0.0);
                            result
                        }
                    };
                    assert!(ended, "{text}");
                    expect(
                        &text,
                        &[
                            "Memory mistake: the list of blocks of a pool is damaged\n",
                            "  pool broken at 0x",
                            "error: system: Memory mistake: ",
                        ],
                    );
                }
            }
        }

        // All of the pool, with the way to the next one.
        for has_block in [false, true] {
            start(&[c"-memdebug", c"strict"]);
            let place = c"pool.c".as_ptr();
            let pool = _Mem_AllocPool(c"broken".as_ptr(), 0, null_mut(), place, 1);
            if has_block {
                _Mem_Alloc(pool, null_mut(), 5, 16, place, 2);
            }
            pool.cast::<u8>().write_bytes(0x41, 100);
            let (ended, text) = caught(|| _Mem_CheckSentinelsGlobal(place, 6));
            assert!(ended, "{text}");
            expect(&text, &["error: system: "]);
        }
    }
    go_on(0);
}

/// What the engine says about each block is the same as in other modes, and the space is counted.
#[test]
fn messages_and_sizes_are_as_always() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict", c"-memwidth", c"100"]);
    let data = block(10, 3);
    // Two pools, and what the block needs besides its data.
    let (_, text) = command(&[c"memreport"]);
    let size = 2 * 216 + 10 + 16 + 60 + 32 + 100;
    expect(&text, &[&format!("All pools with headers: {size} B\n")]);
    developer_memory.change(1.0);
    free(data, 4);
    developer_memory.change(0.0);
    let wanted = "Mem_Free: pool Zone, alloc made.c:3, free freed.c:4, size 10 bytes\n";
    expect(&printed(), &[wanted]);
}

/// Mistakes during a report are only counted.
#[test]
fn reports_dont_start_others() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    let [data, other] = [1, 2].map(|line| block(24, line));
    free(data, 3);
    let twice = || {
        free(other, 4);
        free(other, 5);
    };
    while_printing(twice, || free(data, 6));
    let text = printed();
    assert_eq!(text.matches("Memory mistake: ").count(), 1, "{text}");
    expect(&text, &["noticed at freed.c:6"]);
    let (_, text) = command(&[c"memreport"]);
    expect(&text, &["Strict: 2 mistakes so far, 2 freed blocks"]);
    // The next one is reported again.
    let (_, text) = caught(|| free(data, 7));
    expect(&text, &["noticed at freed.c:7"]);
    go_on(0);
}

/// `memmistakes.txt` has all reports, but it can only be written after the start.
#[test]
fn reports_are_in_a_file() {
    let _guard = lock();
    let mut length = 0;
    let mut written = || {
        // SAFETY: the text has this length, and nothing changes it now.
        unsafe {
            let text = oracle_written(&raw mut length);
            let text = std::slice::from_raw_parts(text, length);
            String::from_utf8_lossy(text).into_owned()
        }
    };
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    let data = block(24, 1);
    free(data, 2);
    // SAFETY: only this test uses it now.
    unsafe { *Bridge_FrameCounter() = 0 };
    let (_, text) = caught(|| free(data, 3));
    expect(&text, &["noticed at freed.c:3 in frame 0"]);
    assert!(!text.contains("create"), "{text}");
    // SAFETY: as above.
    unsafe { *Bridge_FrameCounter() = 1 };
    for line in [4, 5] {
        let (_, text) = caught(|| free(data, line));
        expect(&text, &["create memmistakes.txt wb 0\n"]);
        if line == 4 {
            written();
        }
    }
    let text = written();
    let parts = [
        "noticed at freed.c:3 in frame 0",
        "noticed at freed.c:4 in frame 1",
        "noticed at freed.c:5 in frame 1",
    ];
    expect(&text, &parts);
    go_on(0);
}

/// If there is no memory left, the freed blocks that are kept go first.
#[test]
fn kept_blocks_are_given_back() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    let data = block(24, 1);
    free(data, 2);
    free(block(24, 1), 2);
    let (_, text) = command(&[c"memreport"]);
    expect(&text, &[" 2 freed blocks with 48 B are kept"]);
    // SAFETY: the block is kept, and there is never so much memory.
    let (ended, text) = unsafe {
        *data = 1;
        let file = c"large.c".as_ptr();
        caught(|| {
            _Mem_Alloc(zonemempool, null_mut(), usize::MAX / 4, 16, file, 3);
        })
    };
    assert!(ended);
    let parts = [
        "written into a freed block\n",
        "noticed at large.c:3",
        "Mem_Alloc: out of memory",
    ];
    expect(&text, &parts);
    let (_, text) = command(&[c"memreport"]);
    expect(&text, &[" 0 freed blocks with 0 B are kept"]);

    // Tiny blocks need more than their size, above all with a wide area.
    start(&[
        c"-memdebug",
        c"strict",
        c"-memkeep",
        c"4",
        c"-memwidth",
        c"65536",
    ]);
    for _ in 0..200 {
        free(block(1, 1), 2);
    }
    let (_, text) = command(&[c"memreport"]);
    expect(&text, &[" 63 freed blocks with 63 B are kept"]);
    // There is always some area.
    start(&[c"-memdebug", c"strict", c"-memwidth", c"1"]);
    go_on(1);
    let data = block(24, 1);
    // SAFETY: the check value, a byte and the area are behind the data.
    unsafe { *data.add(24 + 5 + 31) ^= 1 };
    let (_, text) = caught(|| free(data, 2));
    expect(&text, &["the first one 36 bytes after the end"]);
    go_on(0);
}

/// Nothing uses what isn't a block, and nobody says that all is right after a mistake.
#[test]
fn others_know_of_the_mistakes() {
    let _guard = lock();
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    let data = block(24, 1);
    // SAFETY: the strict mode finds out that this isn't a block.
    let (ended, text) =
        caught(|| unsafe { _Mem_CheckSentinels(data.add(8).cast(), c"looked.c".as_ptr(), 2) });
    assert!(!ended, "{text}");
    expect(&text, &["there is no block at this address\n"]);
    // SAFETY: the area behind a block belongs to it.
    unsafe { *data.add(26) ^= 1 };
    let (ended, text) = command(&[c"memcheck"]);
    assert!(!ended && !text.contains("as they should be"), "{text}");
    expect(&text, &["past the end of a block\n"]);
    let (_, text) = command(&[c"memcheck"]);
    expect(&text, &["1 blocks in 2 pools are as they should be.\n"]);
    free(data, 3);

    // The other checks don't come first.
    developer_memorydebug.change(1.0);
    let (ended, text) = caught(|| free(data, 4));
    assert!(!ended, "{text}");
    expect(&text, &["a block was freed again\n", "freed at freed.c:3"]);
    go_on(0);
    developer_memorydebug.change(1.0);
    let (ended, text) = caught(|| free(data, 5));
    assert!(ended);
    expect(&text, &["a block was freed again\n"]);
    developer_memorydebug.change(0.0);

    // Without a pool, nobody knows where the new block belongs to.
    start(&[c"-memdebug", c"strict"]);
    go_on(1);
    let data = block(24, 1);
    free(data, 2);
    let (ended, text) = caught(|| {
        // SAFETY: the strict mode finds out that the block is gone.
        unsafe { _Mem_Alloc(null_mut(), data.cast(), 5, 16, c"new.c".as_ptr(), 3) };
    });
    assert!(ended);
    expect(
        &text,
        &["a block was freed again\n", "Mem_Alloc: pool == NULL"],
    );
    go_on(0);
}

/// Two threads free the same block. One of them is right, whether the block is kept or not.
#[test]
fn threads_free_the_same_block() {
    const BLOCKS: usize = 5000;
    let _guard = lock();
    for arguments in [
        &[c"-memdebug", c"strict"][..],
        &[c"-memdebug", c"strict", c"-memkeep", c"0"],
    ] {
        start(arguments);
        go_on(1);
        // Both threads have to be as fast as possible.
        MEMORY_REPORTS.change(1.0);
        console();
        let blocks: Vec<_> = (0..BLOCKS)
            .map(|_| block(24, 1).expose_provenance())
            .collect();
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for line in 0..2 {
                let (blocks, next) = (&blocks, &next);
                scope.spawn(move || {
                    for (i, &data) in blocks.iter().enumerate() {
                        next.fetch_add(1, SeqCst);
                        while next.load(SeqCst) < 2 * i + 2 {
                            std::thread::yield_now();
                        }
                        let data = std::ptr::with_exposed_provenance_mut(data);
                        let (ended, text) = caught(|| free(data, line));
                        assert!(!ended, "{text}");
                    }
                });
            }
        });
        let (_, text) = command(&[c"memreport"]);
        expect(&text, &[&format!("Strict: {BLOCKS} mistakes so far")]);
        expect(&text, &["All pools: 0 B in 0 blocks"]);
        let (ended, _) = command(&[c"memcheck"]);
        assert!(!ended);
    }
    MEMORY_REPORTS.change(20.0);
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
        // Blocks that are freed with their pool don't count.
        let mut other = _Mem_AllocPool(c"sound".as_ptr(), 0, null_mut(), sound, 1);
        _Mem_Alloc(other, null_mut(), 10, 16, sound, 2);
        _Mem_FreePool(&raw mut other, c"gl_draw.c".as_ptr(), 3);
        assert_eq!(command(&[c"memnotices"]).1, text);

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
        // The same number of blocks can need more.
        let data = _Mem_Alloc(zonemempool, null_mut(), 10, 16, sound, 10);
        command(&[c"memmark"]);
        _Mem_Free(data, sound, 7);
        _Mem_Alloc(zonemempool, null_mut(), 1010, 16, sound, 10);
        let (_, text) = command(&[c"memleaks"]);
        expect(
            &text,
            &["0 blocks\n", "  1000 B         0", "  snd_mix.c:10\n"],
        );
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
        let (text, known) = text
            .split_once("\nFrom places that are known for it:\n")
            .unwrap();
        expect(known, &["  cmd.c:8\n"]);
        assert_eq!(known.lines().count(), 2, "{known}");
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
