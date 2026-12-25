//! What only builds with `DP_ALLOC_DIAG=1` do: they know where each block comes from, and in the
//! modes strict and guard, they find blocks that aren't used as they should be.

use core::cell::Cell;
use core::ffi::{CStr, c_void};
use core::fmt::{self, Write};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::ffi::CString;
use std::io::Write as _;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Instant;

use dp_memory::{
    Damage, EXTRA, Header, KEEP, Kind, Known, Mistake, Moment, Notice, Place, Pool, Strict,
    Tracker, WIDTH,
};

use super::report::{self, By, Origin, Row, Time, arguments, file, name, print, save};
use super::{
    BOTH, Cmd_AddCommand, OwnSetting, argument, developer_memory, engine, free, guard, moment,
    not_linked, say_freed, with,
};

static TRACKING: AtomicBool = AtomicBool::new(false);
/// Also in the guard mode.
static STRICT: AtomicBool = AtomicBool::new(false);
static GUARD: AtomicBool = AtomicBool::new(false);
/// Whether a block should have had pages of its own, but there were no more.
static FULL: AtomicBool = AtomicBool::new(false);
/// The space for the check area behind each block.
static WIDTH_NOW: AtomicUsize = AtomicUsize::new(0);
pub static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// The thread that started the engine.
static MAIN: AtomicU32 = AtomicU32::new(0);
/// Whether a mistake is reported now. That allocates memory, too.
static REPORTING: AtomicBool = AtomicBool::new(false);
static MISTAKES: AtomicU32 = AtomicU32::new(0);
/// Whether settings have their values.
static HAS_SETTINGS: AtomicBool = AtomicBool::new(false);
/// All reports so far, for the file.
static REPORTS: Mutex<String> = Mutex::new(String::new());

/// The files in the directory of the user.
const MISTAKES_FILE: &CStr = c"memmistakes.txt";
const LEAKS_FILE: &CStr = c"memleaks.txt";

/// Pools whose blocks get pages of their own, if nothing else is said: those with many blocks for
/// data from files and the network, that aren't used for each frame.
const GUARDED: &[u8] =
    b"Temporary Memory,client*,server*,network connections,file management,sound,q3shaders,crypto";
/// Megabytes of addresses for them.
const GUARD_SIZE: usize = if cfg!(target_pointer_width = "64") {
    1024
} else {
    128
};
/// How many of them there can be. Each is two parts of the 65530 that a program can have on Linux.
const GUARD_BLOCKS: usize = 25_000;

/// Whether to go on after a mistake.
pub static MEMORY_GO_ON: OwnSetting = OwnSetting::new(
    BOTH,
    c"memory_go_on",
    c"0",
    c"with -memdebug strict or guard: 0 stops the engine if memory isn't used as it should be, 1 only reports it, where that is possible",
);
/// How many mistakes to describe.
pub static MEMORY_REPORTS: OwnSetting = OwnSetting::new(
    BOTH,
    c"memory_reports",
    c"20",
    c"with -memdebug strict or guard: how many mistakes are reported in detail if the engine goes on",
);

/// Which thread this is. The main thread is the first one.
fn thread() -> u32 {
    static THREADS: AtomicU32 = AtomicU32::new(0);
    thread_local! {
        static NUMBER: Cell<u32> = const { Cell::new(0) };
    }
    NUMBER.with(|number| {
        if number.get() == 0 {
            number.set(THREADS.fetch_add(1, Relaxed) + 1);
        }
        number.get()
    })
}

pub fn add_to(moment: &mut Moment) {
    if TRACKING.load(Relaxed) {
        moment.thread = thread();
        moment.time = START.elapsed().as_nanos() as u64;
    }
}

/// Memory with pages of its own for a new block, or null if it should be from the system.
///
/// # Safety
///
/// The pool must exist.
pub unsafe fn guarded_memory(pool: *mut Pool, size: usize, alignment: usize) -> *mut u8 {
    if !GUARD.load(Relaxed) {
        return ptr::null_mut();
    }
    // SAFETY: the caller guarantees this.
    let found = with(|all| unsafe {
        let guard = all.guard.as_mut()?;
        let wanted = guard.wants(&Pool::summary(pool).name);
        wanted.then(|| guard.take(size, alignment))
    });
    let Some(memory) = found else {
        return ptr::null_mut();
    };
    if memory.is_none() && !FULL.swap(true, Relaxed) {
        print(
            "^3Memory guard: a block has no pages of its own, because there are too many or it is too large. This and others are only watched as in the strict mode.\n",
        );
    }
    memory.unwrap_or(ptr::null_mut())
}

/// Which mode this is.
pub fn mode() -> &'static str {
    if GUARD.load(Relaxed) {
        "guard"
    } else if STRICT.load(Relaxed) {
        "strict"
    } else if TRACKING.load(Relaxed) {
        "track"
    } else {
        "count"
    }
}

/// Whether this is the mode strict or guard.
pub fn is_strict() -> bool {
    STRICT.load(Relaxed)
}

/// How much more space each block needs than in other builds, if it has no pages of its own.
pub fn more_space() -> usize {
    EXTRA + width()
}

/// How much more space each block needs behind it.
pub fn width() -> usize {
    WIDTH_NOW.load(Relaxed)
}

/// A number after an argument of the engine.
fn number(name: &CStr, default: usize, largest: usize) -> usize {
    let text = argument(name).and_then(|text| std::str::from_utf8(text).ok());
    let number = text.and_then(|text| text.parse().ok());
    number.unwrap_or(default).min(largest)
}

/// Says that the thread that calls this is the main one.
pub fn set_main_thread() {
    MAIN.store(thread(), Relaxed);
}

/// The mode that the user has chosen. AddressSanitizer only knows about blocks in the strict mode.
fn mode_wanted() -> &'static [u8] {
    argument(c"-memdebug").unwrap_or(if cfg!(feature = "memory_asan") {
        b"strict"
    } else {
        b"track"
    })
}

/// Finds out what the user wants, before anything is allocated.
pub fn start() {
    // COMMANDLINEOPTION: Memory: -memdebug MODE chooses what a diagnostic build does: count, track (default, knows where each block comes from and how long it lives), strict (also finds blocks that aren't used as they should be, slow) or guard (also stops at the instruction that uses memory after the end of a block or after it was freed, slower)
    let mode = mode_wanted();
    let guarded = mode == b"guard";
    let strict = guarded || mode == b"strict";
    let tracking = mode != b"count";
    // COMMANDLINEOPTION: Memory: -memkeep MB is how much freed memory -memdebug strict keeps for a while, to see if something still writes to it (default 64)
    let keep = number(c"-memkeep", KEEP >> 20, 1 << 20).min(usize::MAX >> 20) << 20;
    // COMMANDLINEOPTION: Memory: -memwidth BYTES is how many bytes behind each block -memdebug strict watches (default 32, at least 32)
    let width = number(c"-memwidth", WIDTH, 1 << 16).max(WIDTH);
    // COMMANDLINEOPTION: Memory: -memguard POOLS chooses the memory pools for -memdebug guard: names with commas between them, * at the end of one for all that start like this, or only * for all
    let pools = argument(c"-memguard").unwrap_or(GUARDED);
    // COMMANDLINEOPTION: Memory: -memguardsize MB is how much space -memdebug guard has for blocks and closed pages (default 1024, or 128 in programs for 32 bits)
    let size = number(c"-memguardsize", GUARD_SIZE, 1 << 20).min(isize::MAX as usize >> 20) << 20;
    // COMMANDLINEOPTION: Memory: -memguardblocks NUMBER is how many blocks -memdebug guard watches like this at the same time (default 25000), all others are only watched as with -memdebug strict
    let blocks = blocks_wanted().min(guard::most_blocks());
    LazyLock::force(&START);
    let guard = guarded.then(|| guard::start(size, blocks, pools)).flatten();
    GUARD.store(guard.is_some(), Relaxed);
    FULL.store(false, Relaxed);
    with(|all| {
        all.tracker = tracking.then(Tracker::default);
        all.strict = strict.then(|| Strict::new(keep, width));
        all.guard = guard;
    });
    TRACKING.store(tracking, Relaxed);
    STRICT.store(strict, Relaxed);
    WIDTH_NOW.store(if strict { width } else { 0 }, Relaxed);
    REPORTING.store(false, Relaxed);
    MISTAKES.store(0, Relaxed);
}

/// How many blocks the guard mode should watch at the same time.
fn blocks_wanted() -> usize {
    number(c"-memguardblocks", GUARD_BLOCKS, 1 << 24)
}

/// Says what is chosen, and adds the settings and commands.
pub fn announce() {
    print(match mode_wanted() {
        b"count" => "Memory diagnostics: count\n",
        b"strict" => "Memory diagnostics: strict\n",
        b"guard" if GUARD.load(Relaxed) => "Memory diagnostics: guard\n",
        b"guard" => "^3Memory diagnostics: strict, there is no space for guard\n",
        b"track" => "Memory diagnostics: track\n",
        _ => "^3-memdebug: choose count, track, strict or guard. This is track\n",
    });
    let most = guard::most_blocks();
    if GUARD.load(Relaxed) && blocks_wanted() > most {
        print(&format!(
            "^3Memory guard: the system only has space for {most} blocks with pages of their own\n"
        ));
    }
    MEMORY_GO_ON.register();
    MEMORY_REPORTS.register();
    HAS_SETTINGS.store(true, Relaxed);
    let commands: [(&CStr, unsafe extern "C" fn(*mut c_void), &CStr); 3] = [
        (
            c"memmark",
            mark,
            c"remembers what uses the memory now, for memleaks",
        ),
        (
            c"memleaks",
            leaks,
            c"shows what uses more memory than at the last memmark, and how many lines of it",
        ),
        (
            c"memnotices",
            notices,
            c"shows blocks that another part of the engine freed or that moved to another pool, and pools that several threads used",
        ),
    ];
    for (name, function, description) in commands {
        // SAFETY: C strings, and functions that can always be called for a command.
        unsafe { Cmd_AddCommand(BOTH, name.as_ptr(), function, description.as_ptr()) };
    }
}

/// Without a lock, only the main thread may use the memory.
pub fn check_thread(has_lock: bool) {
    let main = MAIN.load(Relaxed);
    if has_lock || main == 0 || thread() == main || REPORTING.swap(true, Relaxed) {
        return;
    }
    // SAFETY: the format fits.
    unsafe {
        engine::Sys_Error(
            c"Memory is used by thread %u, but without a lock only the main thread can".as_ptr(),
            thread(),
        )
    }
}

/// Reports something that is wrong with a block, and only comes back if the engine can go on or if
/// there is a report already. Returns whether the block can be used now.
fn is_usable_after(mistake: &Mistake, place: Place) -> bool {
    report_mistakes(&[*mistake], 1, place);
    mistake.repaired && !matches!(mistake.kind, Kind::FreedTwice | Kind::NotAllocated)
}

/// Whether a block can be used. If something is wrong with it, this reports it.
pub fn can_use(data: *mut c_void, place: Place) -> bool {
    if !STRICT.load(Relaxed) {
        return true;
    }
    let found = with(|all| all.check_use(data.addr()));
    found.is_none_or(|mistake| is_usable_after(&mistake, place))
}

/// Frees a block in the strict mode, if it can be used. Returns whether that is so. The block is
/// tested and taken out of its pool in one step, because another thread may free it, too.
pub fn free_strictly(data: *mut c_void, place: Place, alone: bool) -> bool {
    let has_message = developer_memory.integer() != 0;
    let now = moment();
    loop {
        let mut mistake = None;
        // SAFETY: if nothing is wrong with the block, it exists.
        let freed = with(|all| unsafe {
            mistake = all.check_use(data.addr());
            if mistake.is_some() {
                return None;
            }
            let block = Header::of(data);
            // Neither the block nor its pool may exist when the message is printed.
            let message = has_message.then(|| {
                let pool = Pool::summary(Header::pool(block)).name;
                (pool, Header::place(block), Header::size(block))
            });
            Some((all.remove(block, place, alone, now), message))
        });
        if let Some(mistake) = mistake {
            if !is_usable_after(&mistake, place) {
                return false;
            }
            // It was repaired, so this tries again.
        }
        let Some((memory, message)) = freed else {
            continue;
        };
        if let Some((pool, allocated, size)) = message {
            // SAFETY: the name ends with a zero, and names of files are constants.
            unsafe { say_freed(pool.as_ptr(), allocated, place, size) };
        }
        match memory {
            // SAFETY: the memory is from `malloc` or null, and nothing knows it anymore.
            Ok(memory) => unsafe { free(memory.cast()) },
            Err(_) => not_linked(place),
        }
        return true;
    }
}

/// Whether a pool can be used, as far as that is known. If its list is damaged, this reports it.
pub fn has_pool(pool: *mut Pool, place: Place) -> bool {
    if !STRICT.load(Relaxed) {
        return true;
    }
    let (exists, mistake) = with(|all| {
        if !all.has_pool(pool) {
            return (false, None);
        }
        // SAFETY: the pool is in the list.
        (true, unsafe { all.check_links(pool) })
    });
    if let Some(mistake) = mistake {
        report_mistakes(&[mistake], 1, place);
        return false;
    }
    exists
}

/// Notices if a block gets another size in another pool.
///
/// # Safety
///
/// Both must exist.
pub unsafe fn note_move(old: *mut c_void, to: *mut Pool, by: Place) {
    if TRACKING.load(Relaxed) {
        // SAFETY: the caller guarantees this.
        with(|all| unsafe { all.note_move(Header::of(old), to, by) });
    }
}

/// Gives freed blocks back to the system, if there are too many or `all` have to go. Returns
/// whether there were any.
pub fn release(all_blocks: bool, place: Place) -> bool {
    if !STRICT.load(Relaxed) {
        return false;
    }
    let mut released = false;
    let next = || {
        with(|all| {
            let seed = all.seed();
            all.strict.as_mut()?.release(all_blocks, seed)
        })
    };
    while let Some((memory, mistake)) = next() {
        // SAFETY: the memory is from `malloc`, and nothing knows it anymore.
        unsafe { free(memory.cast()) };
        released = true;
        if let Some(mistake) = mistake {
            report_mistakes(&[mistake], 1, place);
        }
    }
    released
}

/// Tests all blocks. Returns how many mistakes there are, or `None` if this isn't strict.
pub fn check_all(place: Place) -> Option<usize> {
    if !STRICT.load(Relaxed) {
        return None;
    }
    let most = limit();
    let (found, count) = with(|all| all.check_strictly(most))?;
    if count > 0 {
        report_mistakes(&found, count, place);
    }
    Some(count)
}

/// How many mistakes to report.
fn limit() -> usize {
    if HAS_SETTINGS.load(Relaxed) {
        usize::try_from(MEMORY_REPORTS.integer())
            .unwrap_or(0)
            .max(1)
    } else {
        20
    }
}

/// `by` in words.
fn write_moment(out: &mut String, title: &str, place: Place, moment: Moment) -> fmt::Result {
    let Moment {
        frame,
        thread,
        time,
    } = moment;
    let ago = Time((START.elapsed().as_nanos() as u64).saturating_sub(time));
    let (file, line) = (file(place), place.line);
    writeln!(
        out,
        "  {title} at {file}:{line} in frame {frame} by thread {thread}, {ago} ago"
    )
}

fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::FreedTwice => "a block was freed again",
        Kind::NotAllocated => "there is no block at this address",
        Kind::WrittenInFront => "something was written in front of a block",
        Kind::WrittenPastEnd => "something was written past the end of a block",
        Kind::WrittenAfterFree => "something was written into a freed block",
        Kind::DamagedPool => "the list of blocks of a pool is damaged",
    }
}

/// Everything about one mistake.
fn write_mistake(out: &mut String, mistake: &Mistake, pool: &str, place: Place) -> fmt::Result {
    writeln!(out, "Memory mistake: {}", title(mistake.kind))?;
    if let Some(Known {
        address,
        size,
        place: made,
        origin,
        freed,
    }) = mistake.block
    {
        writeln!(
            out,
            "  block {} of {size} bytes at {address:#x} in the pool {pool}",
            origin.sequence
        )?;
        if mistake.kind == Kind::NotAllocated {
            let inside = mistake.address - address;
            writeln!(
                out,
                "  the address {:#x} is {inside} bytes inside of it",
                mistake.address
            )?;
        }
        write_moment(out, "allocated", made, origin.moment)?;
        if let Some((by, moment)) = freed {
            write_moment(out, "freed", by, moment)?;
        }
        if let Some(Damage {
            offset,
            count,
            found,
            shown,
        }) = mistake.damage
        {
            write!(out, "  {count} bytes changed, the first one ")?;
            if offset < 0 {
                write!(out, "{} bytes in front of the data", -offset)?;
            } else if offset as usize >= size {
                write!(out, "{} bytes after the end", offset as usize - size)?;
            } else {
                write!(out, "at place {offset}")?;
            }
            write!(out, ". Now there:")?;
            for byte in &found[..shown] {
                write!(out, " {byte:02x}")?;
            }
            writeln!(out)?;
        }
    } else if mistake.kind == Kind::DamagedPool {
        writeln!(out, "  pool {pool} at {:#x}", mistake.address)?;
    } else {
        writeln!(out, "  address {:#x}", mistake.address)?;
    }
    if !mistake.repaired {
        writeln!(
            out,
            "  the list of the pool is damaged, so the engine can't go on"
        )?;
    }
    write_moment(out, "noticed", place, moment())
}

/// Reports some of `count` mistakes, and ends the engine if it shouldn't or can't go on.
fn report_mistakes(found: &[Mistake], count: usize, place: Place) {
    let before = MISTAKES.fetch_add(count as u32, Relaxed) as usize;
    if REPORTING.swap(true, Relaxed) {
        return;
    }
    let go_on = HAS_SETTINGS.load(Relaxed) && MEMORY_GO_ON.integer() != 0;
    let go_on = go_on && found.iter().all(|mistake| mistake.repaired);
    let most = if go_on {
        limit().saturating_sub(before)
    } else {
        usize::MAX
    };
    let mut text = String::new();
    for mistake in found.iter().take(most) {
        let pool = with(|all| {
            let Some(block) = mistake.block else {
                let pool = all.pools().find(|pool| pool.addr() == mistake.address)?;
                // SAFETY: pools in the list exist.
                return Some(unsafe { Pool::summary(pool) }.name);
            };
            let tracker = all.tracker.as_ref()?;
            let record = tracker.records().get(block.origin.place as usize)?;
            Some(tracker.names()[record.name as usize])
        });
        let pool = pool.map_or_else(|| String::from("?"), |pool| name(&pool));
        if write_mistake(&mut text, mistake, &pool, place).is_err() {
            break;
        }
    }
    if count > found.len() {
        _ = writeln!(text, "and {} more", count - found.len());
    }
    if go_on && before < limit() && before + count >= limit() {
        text.push_str("That is as many as memory_reports allows. Others are only counted.\n");
    }
    if !text.is_empty() {
        print(&text);
        let lock = || REPORTS.lock().unwrap_or_else(PoisonError::into_inner);
        lock().push_str(&text);
        // Files can only be written after the start.
        if moment().frame > 0 {
            let all = lock().clone();
            save(MISTAKES_FILE, &all);
        }
    }
    if !go_on {
        let first = found.first().map_or("", |mistake| title(mistake.kind));
        let first = CString::new(first).unwrap_or_default();
        // SAFETY: the format fits, and names of files are constants.
        unsafe {
            engine::Sys_Error(
                c"Memory mistake: %s (noticed at %s:%i)".as_ptr(),
                first.as_ptr(),
                if place.file.is_null() {
                    c"unknown".as_ptr()
                } else {
                    place.file
                },
                place.line,
            )
        }
    }
    REPORTING.store(false, Relaxed);
}

/// A line for `memreport`.
pub fn summary() -> Option<String> {
    let (count, size) = with(|all| Some(all.strict.as_ref()?.kept()))?;
    let mistakes = MISTAKES.load(Relaxed);
    let size = report::Size(size as u64);
    let mut text =
        format!("Strict: {mistakes} mistakes so far, {count} freed blocks with {size} are kept\n");
    if let Some((now, all)) = with(|all| Some(all.guard.as_ref()?.counts())) {
        _ = writeln!(
            text,
            "Guard: {now} blocks have pages of their own, {all} had them"
        );
    }
    Some(text)
}

/// What there is more than at the mark, or than nothing.
fn grown(since_mark: bool) -> Option<(u32, Vec<Origin>)> {
    let (frame, records, names) = with(|all| {
        let tracker = all.tracker.as_ref()?;
        let frame = if since_mark { tracker.mark()? } else { 0 };
        Some((frame, tracker.records().to_vec(), tracker.names().to_vec()))
    })?;
    let mut origins = Vec::new();
    for record in &records {
        let (blocks, size) = if since_mark { record.marked } else { (0, 0) };
        if record.blocks > blocks || record.size > size {
            origins.push(Origin {
                file: file(record.place),
                line: record.place.line,
                pool: name(&names[record.name as usize]),
                row: Row {
                    blocks: record.blocks.saturating_sub(blocks),
                    size: record.size.saturating_sub(size),
                    ..Row::default()
                },
            });
        }
    }
    Some((frame, origins))
}

/// `memmark`.
unsafe extern "C" fn mark(_command: *mut c_void) {
    let frame = moment().frame;
    let done = with(|all| all.tracker.as_mut().map(|tracker| tracker.set_mark(frame)));
    print(&match done {
        Some(()) => format!("memleaks will show what is added after frame {frame}.\n"),
        None => String::from("This doesn't work with -memdebug count.\n"),
    });
}

/// `memleaks`.
unsafe extern "C" fn leaks(command: *mut c_void) {
    // SAFETY: the engine calls this for a command.
    let arguments = unsafe { arguments(command) };
    let lines = match &arguments[..] {
        [] => Some(report::LINES),
        [word] => word.parse().ok(),
        _ => None,
    };
    let Some(lines) = lines else {
        return print("usage: memleaks [lines]\n");
    };
    let Some((frame, origins)) = grown(true) else {
        return print("Use memmark first. This doesn't work with -memdebug count.\n");
    };
    let blocks: usize = origins.iter().map(|origin| origin.row.blocks).sum();
    print(&format!("More than in frame {frame}: {blocks} blocks\n"));
    for by in [By::Subsystem, By::Place] {
        print(&report::text_of_rows(&origins, by, lines));
    }
}

/// `memnotices`.
unsafe extern "C" fn notices(_command: *mut c_void) {
    let found = with(|all| {
        let tracker = all.tracker.as_ref()?;
        let notices: Vec<_> = tracker.notices().collect();
        Some((
            notices,
            tracker.records().to_vec(),
            tracker.names().to_vec(),
        ))
    });
    let Some((mut notices, records, names)) = found else {
        return print("This doesn't work with -memdebug count.\n");
    };
    let mut lines: Vec<(u64, String)> = Vec::new();
    for (notice, count) in notices.drain(..) {
        let from = |record: u32| {
            let record = &records[record as usize];
            let (file, line) = (file(record.place), record.place.line);
            let pool = name(&names[record.name as usize]);
            format!("{file}:{line} ({}, pool {pool})", record.subsystem)
        };
        let at = |by: Place| format!("{}:{}", file(by), by.line);
        let text = match notice {
            Notice::FreedElsewhere { record, by } => {
                format!("from {} freed at {}", from(record), at(by))
            }
            Notice::Moved { record, by, to } => {
                let to = name(&names[to as usize]);
                format!("from {} moved to the pool {to} at {}", from(record), at(by))
            }
            Notice::Shared {
                pool,
                first,
                second,
            } => {
                let pool = name(&names[pool as usize]);
                format!("uses of the pool {pool} of thread {first} by thread {second}")
            }
        };
        lines.push((count, text));
    }
    lines.sort_by(|a, b| (b.0, &a.1).cmp(&(a.0, &b.1)));
    if lines.is_empty() {
        print("Nothing was noticed.\n");
    }
    for (count, text) in lines {
        print(&format!("{count:>9} {text}\n"));
    }
}

/// Files that keep some memory until the end, because the system frees it faster: settings,
/// commands, the lists for blocks of the same size, and maps and models.
const KEPT_UNTIL_THE_END: [&str; 5] = ["cmd.c", "collision.", "cvar.", "model_", "zone.rs"];

/// What is left at the end, if the user wants to know.
pub fn at_end() {
    // COMMANDLINEOPTION: Memory: -memleaks shows at the end what wasn't freed, in builds with DP_ALLOC_DIAG=1, and writes it to memleaks.txt
    // SAFETY: a string.
    if unsafe { engine::Sys_CheckParm(c"-memleaks".as_ptr()) } == 0 {
        return;
    }
    let Some((_, origins)) = grown(false) else {
        return;
    };
    let is_known = |origin: &Origin| {
        KEPT_UNTIL_THE_END
            .iter()
            .any(|name| origin.file.starts_with(name))
    };
    let (known, others): (Vec<_>, Vec<_>) = origins.into_iter().partition(is_known);
    let [known_blocks, left] =
        [&known, &others].map(|part| part.iter().map(|origin| origin.row.blocks).sum::<usize>());
    let mut text = format!(
        "Not freed at the end: {left} blocks, and {known_blocks} from places that are known for it\n"
    );
    text += &report::text_of_rows(&others, By::Place, usize::MAX);
    // The console is gone already.
    _ = std::io::stderr().write_all(text.as_bytes());
    text += "\nFrom places that are known for it:\n";
    text += &report::text_of_rows(&known, By::Place, usize::MAX);
    save(LEAKS_FILE, &text);
}
