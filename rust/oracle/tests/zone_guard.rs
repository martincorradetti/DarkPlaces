//! The guard mode of the memory system has to stop the program where it uses memory that it
//! shouldn't, and say what it was. Each mistake is made in a process of its own.
#![cfg(feature = "memory_diagnostics")]

use std::ffi::{CStr, CString, c_int};
use std::process::Command;
use std::ptr::null_mut;

use dp_ffi::zone::*;
use dp_oracle::console;
use dp_oracle::zone::*;

/// What the other process does, or nothing.
const MISTAKE: &str = "ORACLE_MEMORY_MISTAKE";

/// Whether the system can tell what was wrong, see `zone/guard.rs` in `dp-ffi`.
const HAS_REPORTS: bool = cfg!(windows)
    || cfg!(all(
        target_os = "linux",
        any(
            target_arch = "x86",
            target_arch = "x86_64",
            target_arch = "aarch64"
        )
    ));

/// Starts the memory system in the guard mode.
fn start(more: &[&CStr]) {
    let mut all = vec![c"darkplaces", c"-memdebug", c"guard"];
    all.extend(more);
    let mut all: Vec<_> = all
        .into_iter()
        .map(|text| CString::from(text).into_raw().cast_const())
        .collect();
    let count = all.len() as c_int;
    all.push(std::ptr::null());
    // SAFETY: nothing uses the memory system now, and the list stays.
    unsafe {
        *Bridge_FrameCounter() = 5;
        oracle_set_arguments(count, all.leak().as_ptr());
        Memory_Init();
        Memory_Init_Commands();
    }
}

fn printed() -> String {
    String::from_utf8(console()).unwrap()
}

fn block(size: usize, alignment: usize) -> *mut u8 {
    let file = c"made.c".as_ptr();
    // SAFETY: the pool exists.
    unsafe { _Mem_Alloc(zonemempool, null_mut(), size, alignment, file, 3) }.cast()
}

fn free(data: *mut u8) {
    // SAFETY: the guard mode finds out whether the block exists.
    unsafe { _Mem_Free(data.cast(), c"freed.c".as_ptr(), 4) };
}

/// Does what the name says. Only the first letters of the results matter.
fn make(mistake: &str) {
    start(&[c"-memguard", c"other,Zon*"]);
    let data = block(24, 16);
    let small = block(21, 1);
    let large = block(10_000, 16);
    // The compiler must not know what is there.
    let read = |place: *mut u8| {
        // SAFETY: this is a mistake, and the process ends here.
        let byte = unsafe { place.read_volatile() };
        println!("not stopped, {byte}");
    };
    let write = |place: *mut u8| {
        // SAFETY: as above.
        unsafe { place.write_volatile(1) };
        println!("not stopped");
    };
    match mistake {
        "read past" => read(small.wrapping_add(24)),
        "read behind" => read(large.wrapping_add(200_000)),
        "write past" => write(large.wrapping_add(10_100)),
        "read freed" => {
            free(data);
            read(data.wrapping_add(7));
        }
        "write freed" => {
            free(large);
            write(large.wrapping_add(5000));
        }
        "write moved" => {
            // SAFETY: the block exists.
            unsafe {
                let file = c"freed.c".as_ptr();
                _Mem_Alloc(zonemempool, large.cast(), 20_000, 16, file, 4);
            }
            write(large);
        }
        "in a thread" => {
            let place = small.addr() + 24;
            std::thread::spawn(move || {
                // SAFETY: as above.
                unsafe { std::ptr::with_exposed_provenance_mut::<u8>(place).write_volatile(1) };
            })
            .join()
            .unwrap();
        }
        // Not in a block.
        "elsewhere" => write(std::ptr::without_provenance_mut(64)),
        #[cfg(unix)]
        "handled" => {
            read(small.wrapping_add(24));
        }
        #[cfg(unix)]
        "sent" => {
            // SAFETY: this ends the process.
            unsafe { raise(11) };
        }
        #[cfg(target_os = "linux")]
        "other signal" => {
            // SAFETY: as above.
            unsafe { raise(7) };
        }
        _ => unreachable!("{mistake}"),
    }
}

#[cfg(unix)]
unsafe extern "C" {
    fn signal(number: c_int, handler: extern "C" fn(c_int)) -> usize;
    fn raise(number: c_int) -> c_int;
    fn _exit(code: c_int) -> !;
}

/// Stands for what the engine does when it crashes.
#[cfg(unix)]
extern "C" fn crash(number: c_int) {
    // SAFETY: this has no conditions.
    unsafe { _exit(40 + number) };
}

/// The same for the other signal, to see which function is called.
#[cfg(target_os = "linux")]
extern "C" fn other_crash(number: c_int) {
    // SAFETY: this has no conditions.
    unsafe { _exit(60 + number) };
}

/// Not a test by itself: the other processes run this.
#[test]
fn mistake() {
    let Ok(name) = std::env::var(MISTAKE) else {
        return;
    };
    #[cfg(target_os = "linux")]
    {
        // SAFETY: the function only ends the process.
        unsafe { signal(7, other_crash) };
        // Where the program starts, to compare the place of the instruction.
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        println!("\nstart {}", maps.split('-').next().unwrap());
    }
    #[cfg(unix)]
    if ["handled", "sent", "other signal"].contains(&&name[..]) {
        // SAFETY: the function only ends the process.
        unsafe { signal(11, crash) };
    }
    make(&name);
}

/// Makes a mistake in another process. Returns its exit code and what it wrote.
fn result(name: &str) -> (Option<i32>, String) {
    let (code, text, _) = results(name);
    (code, text)
}

/// The same, and what it printed.
fn results(name: &str) -> (Option<i32>, String, String) {
    let program = std::env::current_exe().unwrap();
    let mut command = Command::new(program);
    command.args(["mistake", "--exact", "--nocapture", "--test-threads=1"]);
    let output = command.env(MISTAKE, name).output().unwrap();
    assert!(!output.status.success(), "{name} doesn't end the process");
    let text = String::from_utf8_lossy(&output.stderr).into_owned();
    let all = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!all.contains("not stopped"), "{name}: {all}");
    (output.status.code(), text, all)
}

#[test]
fn wrong_accesses_are_reported() {
    let read = if cfg!(target_arch = "aarch64") {
        "read or written"
    } else {
        "read"
    };
    let written = if read == "read" { "written" } else { read };
    let freed = "  freed at freed.c:4 in frame 5 by thread 1, ";
    for (name, what, place, block, more) in [
        (
            "read past",
            read,
            "past the end of a block",
            "of 21 bytes",
            "3 bytes after the end",
        ),
        (
            "write past",
            written,
            "past the end of a block",
            "of 10000 bytes",
            "100 bytes after the end",
        ),
        ("read freed", read, "in a freed block", "of 24 bytes", freed),
        ("read freed", read, "in a freed block", "", "at place 7\n"),
        (
            "write freed",
            written,
            "in a freed block",
            "of 10000 bytes",
            freed,
        ),
        ("write moved", written, "in a freed block", "", freed),
        (
            "in a thread",
            written,
            "past the end of a block",
            "of 21 bytes",
            "3 bytes after the end",
        ),
    ] {
        let (_, text) = result(name);
        if !HAS_REPORTS {
            continue;
        }
        for part in [
            format!("Memory mistake: something was {what} {place}\n"),
            format!("{block} at 0x"),
            String::from(" in the pool Zone\n"),
            String::from("  allocated at made.c:3 in frame 5 by thread 1, "),
            String::from("  by the instruction at 0x"),
            String::from("  which is zone_guard-"),
            String::from(more),
        ] {
            assert!(text.contains(&part), "{name}: no {part:?} in {text}");
        }
    }
}

/// Where no block has been, the nearest one is named.
#[test]
fn pages_without_a_block_are_reported() {
    let (_, text) = result("read behind");
    if !HAS_REPORTS {
        return;
    }
    let what = if cfg!(target_arch = "aarch64") {
        "read or written"
    } else {
        "read"
    };
    for part in [
        format!("Memory mistake: something was {what} where no block is\n"),
        String::from("  the nearest one in front of it is\n"),
        String::from("of 10000 bytes at 0x"),
        String::from(" is 190000 bytes after the end\n"),
        String::from("  by the instruction at 0x"),
    ] {
        assert!(text.contains(&part), "no {part:?} in {text}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_instruction_can_be_found() {
    if !HAS_REPORTS {
        return;
    }
    let (_, text, printed) = results("read past");
    let number = |text: &str, before: &str| {
        let start = text.find(before).expect(before) + before.len();
        let digits = text[start..].split(|c: char| !c.is_ascii_hexdigit());
        usize::from_str_radix(digits.into_iter().next().unwrap(), 16).unwrap()
    };
    let start = number(&printed, "\nstart ");
    let instruction = number(&text, "by the instruction at 0x");
    let place = &text[text.find("  which is ").unwrap()..];
    assert_eq!(number(place, "+0x"), instruction - start, "{text}");
}

/// The report comes first, and then whatever was there before.
#[test]
fn others_get_the_crash() {
    let (code, text) = result("elsewhere");
    assert!(!text.contains("Memory mistake"), "{text}");
    #[cfg(windows)]
    assert_eq!(code, Some(0xc000_0005_u32 as i32), "{text}");
    #[cfg(unix)]
    {
        assert_eq!(code, None, "{text}");
        let (code, text) = result("handled");
        assert_eq!(code, Some(51));
        assert_eq!(text.contains("Memory mistake"), HAS_REPORTS, "{text}");
        let (code, text) = result("sent");
        assert_eq!(code, Some(51));
        assert!(!text.contains("Memory mistake"), "{text}");
    }
    #[cfg(target_os = "linux")]
    assert_eq!(result("other signal").0, Some(67));
}

/// How many bytes of memory the program has.
#[cfg(target_os = "linux")]
fn memory_used() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|line| line.starts_with("VmRSS:"));
    let number = line.unwrap().split_whitespace().nth(1).unwrap();
    number.parse::<usize>().unwrap() << 10
}

/// More blocks than can have their own pages, and many more that come and go.
#[test]
fn there_are_limits() {
    start(&[c"-memguard", c"Zone", c"-memguardblocks", c"50"]);
    let text = printed();
    assert!(text.contains("Memory diagnostics: guard\n"), "{text}");
    let blocks: Vec<_> = (0..50).map(|_| block(5000, 16)).collect();
    assert_eq!(printed(), "");
    let more: Vec<_> = (0..50).map(|_| block(5000, 16)).collect();
    let text = printed();
    assert_eq!(text.matches("Memory guard: ").count(), 1, "{text}");
    for data in blocks.iter().chain(&more) {
        // SAFETY: the blocks exist, and those without their own pages have a check area.
        unsafe { data.write_bytes(1, 5000) };
    }
    // SAFETY: the area belongs to the block.
    unsafe { *more[7].add(5003) ^= 1 };
    MEMORY_GO_ON.change(1.0);
    for data in blocks.into_iter().chain(more) {
        free(data);
    }
    let text = printed();
    assert_eq!(
        text.matches("written past the end of a block").count(),
        1,
        "{text}"
    );
    // Linux allows 65530 parts with different rights. Closed pages next to each other are one.
    start(&[c"-memguard", c"Zone", c"-memguardsize", c"300"]);
    printed();
    let mut blocks: Vec<_> = (0..1000).map(|i| block(1 + i * 7, 16)).collect();
    #[cfg(target_os = "linux")]
    let used = memory_used();
    for i in 0..200_000 {
        let place = i * 7919 % blocks.len();
        free(std::mem::replace(
            &mut blocks[place],
            block(1 + i % 9000, 16),
        ));
    }
    // The system has back what the freed ones needed. All pages together are 300 MB. The table for
    // them takes 18, and what this test notes about locks 47.
    #[cfg(target_os = "linux")]
    assert!(memory_used() < used + (150 << 20));
    // SAFETY: this only writes a list.
    let text = unsafe {
        let words = [c"memreport".as_ptr()];
        oracle_try_command(oracle_known_command(words[0]), 1, words.as_ptr());
        printed()
    };
    let wanted = "Guard: 1000 blocks have pages of their own, 201000 had them\n";
    assert!(text.contains(wanted), "{text}");
    assert!(text.contains("mode guard\n"), "{text}");
    // Freed ones are still known.
    MEMORY_GO_ON.change(1.0);
    let data = block(100, 16);
    free(data);
    free(data);
    let text = printed();
    assert!(text.contains("a block was freed again\n"), "{text}");
    // The system needs some parts for other things, whatever the user wants.
    start(&[
        c"-memguard",
        c"Zone",
        c"-memguardblocks",
        c"9999999",
        c"-memguardsize",
        if cfg!(target_pointer_width = "64") {
            c"1024"
        } else {
            c"128"
        },
    ]);
    let text = printed();
    let is_limited = text.contains("Memory guard: the system only has space for ");
    assert_eq!(is_limited, cfg!(target_os = "linux"), "{text}");
    // Windows has no limit, but Wine has that of Linux and doesn't say so.
    let count = if cfg!(windows) { 20_000 } else { 40_000 };
    let blocks: Vec<_> = (0..count).map(|_| block(24, 16)).collect();
    #[cfg(target_os = "linux")]
    {
        let read = |path| std::fs::read_to_string(path).unwrap();
        let most: usize = read("/proc/sys/vm/max_map_count").trim().parse().unwrap();
        assert!(read("/proc/self/maps").lines().count() < most - 10_000);
    }
    std::thread::spawn(|| vec![1_u8; 1 << 24].len())
        .join()
        .unwrap();
    blocks.into_iter().for_each(free);
    assert!(!printed().contains("Memory mistake"));
}
