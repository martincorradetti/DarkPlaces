//! What the Rust version of `zone.c` finds out about the memory, which C doesn't.

use std::alloc::{GlobalAlloc, Layout};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::null_mut;

use dp_ffi::zone::counting::Counting;
use dp_ffi::zone::*;
use dp_oracle::console;
use dp_oracle::zone::*;

const TRACKING: bool = cfg!(feature = "memory_diagnostics");

/// Runs a command and returns what it prints.
fn command(words: &[&CStr]) -> String {
    let texts: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
    // SAFETY: the command is known, and gets strings.
    unsafe {
        let function = oracle_known_command(texts[0]);
        assert!(!oracle_try_command(
            function,
            texts.len() as c_int,
            texts.as_ptr()
        ));
    }
    String::from_utf8(console()).unwrap()
}

fn frame(number: u32) {
    // SAFETY: only this thread uses it.
    unsafe { *Bridge_FrameCounter() = number };
}

fn block(pool: *mut Pool, size: usize, file: &'static CStr, line: c_int) -> *mut c_void {
    // SAFETY: the tests only use pools that exist.
    unsafe { _Mem_Alloc(pool, null_mut(), size, 16, file.as_ptr(), line) }
}

fn free(block: *mut c_void) {
    // SAFETY: the tests only free blocks that exist.
    unsafe { _Mem_Free(block, c"free.c".as_ptr(), 1) };
}

/// The columns of the line for a name, without the name.
fn line<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let end = format!("  {name}");
    let line = text.lines().find(|line| line.ends_with(&end));
    let line = line.unwrap_or_else(|| panic!("no {name} in {text}"));
    line[..line.len() - name.len()].split_whitespace().collect()
}

/// There is only one memory system, so this is one test.
#[test]
fn reports_say_what_was_allocated() {
    let arguments: [*const c_char; 4] = [
        c"darkplaces".as_ptr(),
        c"-memdebug".as_ptr(),
        c"track".as_ptr(),
        std::ptr::null(),
    ];
    frame(0);
    // SAFETY: nothing uses the memory system yet, and the arguments exist until it knows them.
    let (sound, maps) = unsafe {
        oracle_set_arguments(3, arguments.as_ptr());
        Memory_Init();
        Memory_Init_Commands();
        let file = c"setup.c".as_ptr();
        (
            _Mem_AllocPool(c"sound".as_ptr(), 0, null_mut(), file, 1),
            _Mem_AllocPool(c"maps/a.bsp".as_ptr(), 0, null_mut(), file, 2),
        )
    };
    let started = String::from_utf8(console()).unwrap();
    assert_eq!(started.contains("Memory diagnostics: track"), TRACKING);
    assert_eq!(started.contains("only works in builds with"), !TRACKING);

    // The same place in two pools, a place with two lines, and a file for others.
    let first = block(sound, 100_000, c"../../../snd_mem.c", 10);
    block(sound, 2048, c"../../../fs.c", 7);
    block(maps, 1024, c"../../../fs.c", 7);
    let text = command(&[c"memframe"]);
    assert!(text.contains("before the first frame: 0 blocks"), "{text}");
    assert!(text.contains("no frame is over yet"), "{text}");
    frame(1);
    for _ in 0..12 {
        free(block(maps, 5, c"model_shared.c", 20));
    }
    frame(2);
    free(first);
    let last = block(maps, 3 << 20, c"model_shared.c", 21);
    frame(10);

    let text = command(&[c"memtop"]);
    assert_eq!(
        line(&text, "maps and models")[..5],
        ["3.0", "MB", "2", "1.5", "MB"]
    );
    assert_eq!(line(&text, "sound")[..5], ["2.0", "KB", "1", "2.0", "KB"]);
    let columns = line(&text, "sound").len();
    assert_eq!(columns, if TRACKING { 12 } else { 5 });
    let first = text.lines().nth(1).unwrap();
    assert!(first.ends_with("maps and models"), "{text}");

    let text = command(&[c"memtop", c"places"]);
    let all = line(&text, "fs.c:7");
    assert_eq!(all[..5], ["3.0", "KB", "2", "1.5", "KB"]);
    line(&text, "model_shared.c:21");
    assert_eq!(text.contains("model_shared.c:20"), TRACKING);
    if TRACKING {
        assert_eq!(all[5..], ["2", "3.0", "KB", "-", "-"]);
        let freed = line(&text, "model_shared.c:20");
        assert_eq!(freed[..8], ["0", "B", "0", "0", "B", "12", "60", "B"]);
        assert_eq!(freed.len(), 12);
    }
    let text = command(&[c"memtop", c"places", c"1"]);
    assert_eq!(text.lines().count(), 3);
    assert!(text.ends_with(if TRACKING {
        "and 3 more\n"
    } else {
        "and 1 more\n"
    }));
    let text = command(&[c"memtop", c"pools"]);
    assert_eq!(line(&text, "maps/a.bsp")[..3], ["3.0", "MB", "2"]);
    for wrong in [&[c"memtop", c"x"][..], &[c"memreport", c"other.txt"]] {
        assert!(command(wrong).starts_with("usage: mem"));
    }

    let text = command(&[c"memframe"]);
    for part in [
        "before the first frame: 3 blocks, 100.7 KB\n",
        "  9 frames, on average 1.4 blocks and 341.3 KB\n",
        "  7 frames ( 77.8%) without any\n",
        "  1 frames ( 11.1%) with 1 to 9 blocks\n",
        "  1 frames ( 11.1%) with 10 to 99 blocks\n",
        "  most blocks: frame 1 with 12 blocks and 60 B\n",
        "  most memory: frame 2 with 1 blocks and 3.0 MB\n",
    ] {
        assert!(text.contains(part), "{part} {text}");
    }
    frame(14);
    let text = command(&[c"memframe"]);
    let recent = text.split("Since frame 10:\n").nth(1).unwrap();
    assert!(recent.contains("4 frames, on average 0.0"), "{text}");

    let report = command(&[c"memreport"]);
    let mode = if TRACKING { "track" } else { "count" };
    assert!(report.starts_with(&format!("Memory in frame 14, mode {mode}\n")));
    assert!(report.contains(
        "All pools: 3.0 MB in 3 blocks, at most 3.0 MB, 16 blocks with 3.1 MB allocated so far\n"
    ));
    let pools = report.split("\nPools:\n").nth(1).unwrap();
    assert_eq!(
        line(pools, "sound"),
        ["2.0", "KB", "99.7", "KB", "1", "2"],
        "{report}"
    );
    assert_eq!(line(pools, "Zone"), ["0", "B", "0", "B", "0", "0"]);
    // The same as a file. Only what Rust itself uses can be different.
    let printed = command(&[c"memreport", c"file"]);
    assert!(printed.starts_with("create memreport.txt wb 0\n"));
    assert!(printed.ends_with("The report is in memreport.txt.\n"));
    let mut length = 0;
    // SAFETY: the text has this length, and nothing changes it now.
    let written = unsafe {
        let text = oracle_written(&raw mut length);
        std::slice::from_raw_parts(text, length)
    };
    let stable = |text: &str| {
        let lines = text.lines().filter(|line| !line.starts_with("Rust code"));
        lines.collect::<Vec<_>>().join("\n")
    };
    let written = std::str::from_utf8(written).unwrap();
    assert_eq!(stable(written), stable(&report));

    // Emptying and freeing pools counts, too.
    free(last);
    // SAFETY: the pools exist.
    unsafe {
        let mut maps = maps;
        _Mem_EmptyPool(sound, c"end.c".as_ptr(), 1);
        _Mem_FreePool(&raw mut maps, c"end.c".as_ptr(), 1);
    }
    let report = command(&[c"memreport"]);
    assert!(report.contains("All pools: 0 B in 0 blocks, at most 3.0 MB, 16 blocks"));
    assert!(report.contains("  sound\n") && !report.contains("  maps/a.bsp\n"));

    // Three pools, and what the blocks need besides their data. Diagnostic builds need more.
    let blocks = [1, 2].map(|line| block(sound, 10, c"end.c", line));
    let size = 3 * 216 + 2 * (10 + 16 + 60 + if TRACKING { 32 } else { 0 });
    let report = command(&[c"memreport"]);
    let wanted = format!("All pools with headers: {size} B\n");
    assert!(report.contains(&wanted), "no {wanted} in {report}");
    blocks.into_iter().for_each(free);

    // The disk can be full.
    // SAFETY: this has no conditions.
    unsafe { oracle_write_less(true) };
    let printed = command(&[c"memreport", c"file"]);
    // SAFETY: as above.
    unsafe { oracle_write_less(false) };
    assert!(printed.ends_with("^1memreport.txt can't be written.\n"));

    lists_can_change();
}

/// Something that happens when this many texts were printed.
struct Later {
    left: usize,
    call: Box<dyn FnMut()>,
}

/// Does something while something else is printed, after this many texts, and returns all texts.
fn while_printing(left: usize, call: impl FnMut() + 'static, prints: impl FnOnce()) -> String {
    unsafe extern "C" fn run(later: *mut c_void) {
        // SAFETY: the function below passes this.
        let later = unsafe { &mut *later.cast::<Later>() };
        if later.left == 1 {
            (later.call)();
        }
        later.left = later.left.saturating_sub(1);
    }
    let call = Box::new(call);
    let mut later = Later { left, call };
    // SAFETY: this exists until it isn't called anymore.
    unsafe { oracle_while_printing(Some(run), (&raw mut later).cast()) };
    prints();
    // SAFETY: this has no conditions.
    unsafe { oracle_while_printing(None, null_mut()) };
    assert_eq!(later.left, 0);
    String::from_utf8(console()).unwrap()
}

/// Whether something ends the engine.
fn ends<F: FnMut()>(mut call: F) -> bool {
    unsafe extern "C" fn run<F: FnMut()>(call: *mut c_void) {
        // SAFETY: the line below passes its own closure.
        unsafe { (*call.cast::<F>())() }
    }
    // SAFETY: an error only skips frames without destructors.
    unsafe { oracle_catch_with(run::<F>, (&raw mut call).cast()) }
}

/// Blocks and pools can go away while they are listed.
fn lists_can_change() {
    let pool = || {
        // SAFETY: a string.
        unsafe { _Mem_AllocPool(c"busy".as_ptr(), 0, null_mut(), c"busy.c".as_ptr(), 1) }
    };
    let fill = |pool| (0..600).map(move |i| block(pool, 10, c"busy.c", i));
    // The newest pool comes first, after two lines, and its newest block. The list is copied in
    // pieces of 256 blocks.
    let first = pool();
    let blocks: Vec<_> = fill(first).collect();
    let last = blocks[600 - 256];
    let text = while_printing(10, move || free(last), || Mem_PrintList(0));
    let lines = text.lines().filter(|line| line.contains("at busy.c:"));
    let lines: Vec<_> = lines.collect();
    // It continues with the number of blocks, so that one of them is missing.
    assert_eq!(lines.len(), 599);
    assert!(lines[255].ends_with(":344") && lines[256].ends_with(":342"));
    assert!(lines[598].ends_with(":0"));

    let mut second = pool();
    fill(second).for_each(drop);
    let gone = move || {
        // SAFETY: the pool exists.
        unsafe { _Mem_FreePool(&raw mut second, c"busy.c".as_ptr(), 2) };
        // Something else gets its memory.
        let others: Vec<_> = (25..40).map(|words| vec![1_u8; 8 * words]).collect();
        assert_eq!(std::hint::black_box(others).len(), 15);
    };
    let text = while_printing(10, gone, || Mem_PrintList(0));
    let pools: Vec<_> = text.split(" busy (").collect();
    assert_eq!(pools.len(), 3, "{text}");
    let count = |text: &str| text.matches("at busy.c:").count();
    assert_eq!((count(pools[1]), count(pools[2])), (256, 599));

    // If there is no memory left, all is listed twice, but not again if the lists need some.
    let much = move || {
        block(first, usize::MAX / 4, c"much.c", 1);
    };
    let again = move || assert!(ends(much));
    // Windows gets this many more chances to find some.
    let sleeps = if cfg!(windows) { 500 } else { 0 };
    let text = while_printing(sleeps + 10, again, || assert!(ends(much)));
    assert_eq!(text.matches("memory pool list:\n").count(), 2, "{text}");
    assert_eq!(text.matches("out of memory").count(), 2);
}

#[test]
fn memory_of_rust_code_is_counted() {
    let counting = Counting::new();
    let layout = |size| Layout::from_size_align(size, 16).unwrap();
    // SAFETY: each block has the size and alignment that is said when it is changed or freed.
    unsafe {
        let one = counting.alloc(layout(100));
        one.write_bytes(7, 100);
        let two = counting.alloc_zeroed(layout(50));
        assert!((0..50).all(|i| *two.add(i) == 0));
        let one = counting.realloc(one, layout(100), 1000);
        assert!((0..100).all(|i| *one.add(i) == 7));
        let (size, counters) = counting.counters();
        assert_eq!((size, counters.peak, counters.blocks), (1050, 1050, 2));
        assert_eq!((counters.made, counters.made_bytes), (3, 1150));
        counting.dealloc(one, layout(1000));
        counting.dealloc(two, layout(50));
        let (size, counters) = counting.counters();
        assert_eq!((size, counters.peak, counters.blocks), (0, 1050, 0));
    }
}
