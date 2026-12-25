//! The commands that show how the memory is used, `memreport`, `memtop` and `memframe`, and
//! `memcheck`.
//!
//! Everything is copied while the pools are locked, and written as text afterwards.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::fmt::{self, Write};
use std::collections::HashMap;
use std::ffi::CString;

use dp_memory::{
    Blocks, Counters, Frames, GROUPS, Header, NAME, Place, Pool, Side, Span, Summary, Usage, short,
    subsystem,
};

use super::{
    _Mem_CheckSentinelsGlobal, BOTH, Bridge_Argument, Bridge_ArgumentCount, Cmd_AddCommand, FILE,
    UNKNOWN, diagnostics, frame, with,
};
use crate::engine;
use crate::zone::counting::RUST_MEMORY;

unsafe extern "C" {
    fn FS_OpenRealFile(path: *const c_char, mode: *const c_char, quiet: bool) -> *mut c_void;
    fn FS_Write(file: *mut c_void, data: *const c_void, size: usize) -> i64;
    fn FS_Close(file: *mut c_void) -> c_int;
}

/// The only file that `memreport` writes, in the directory of the user.
const REPORT: &CStr = c"memreport.txt";
/// How many lines a list has, if the user doesn't say.
pub const LINES: usize = 20;

/// What tracking knows about some places.
#[derive(Clone, Copy, Default)]
pub struct History {
    made: u64,
    made_bytes: u64,
    freed: u64,
    /// Nanoseconds, for all that were freed and for the oldest one.
    time: u64,
    longest: u64,
}

/// Blocks with something in common.
#[derive(Clone, Default)]
pub struct Row {
    pub name: String,
    pub blocks: usize,
    pub size: usize,
    pub history: History,
}

/// Blocks from one place in the code in pools with one name.
pub struct Origin {
    pub file: String,
    pub line: c_int,
    pub pool: String,
    pub row: Row,
}

/// Bytes, with a unit that fits.
pub struct Size(pub u64);

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut value = self.0 as f64 / 1024.0;
        if value < 1.0 {
            return f.pad(&format!("{} B", self.0));
        }
        let mut unit = "KB";
        for larger in ["MB", "GB"] {
            if value < 1024.0 {
                break;
            }
            value /= 1024.0;
            unit = larger;
        }
        f.pad(&format!("{value:.1} {unit}"))
    }
}

/// Nanoseconds, with a unit that fits.
pub struct Time(pub u64);

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let milliseconds = self.0 as f64 / 1e6;
        f.pad(&if milliseconds < 1000.0 {
            format!("{milliseconds:.1} ms")
        } else {
            format!("{:.1} s", milliseconds / 1000.0)
        })
    }
}

pub fn name(name: &[c_char; NAME]) -> String {
    let bytes: Vec<u8> = name.iter().map(|&c| c as u8).collect();
    let end = bytes.iter().position(|&byte| byte == 0);
    String::from_utf8_lossy(&bytes[..end.unwrap_or(NAME)]).into_owned()
}

/// The name of a file in the source.
pub fn file(place: Place) -> String {
    if place.file.is_null() {
        return String::from("unknown");
    }
    // SAFETY: names of files are constants of the program.
    let text = unsafe { CStr::from_ptr(place.file) };
    short(&text.to_string_lossy()).to_owned()
}

/// All blocks by place and pool, from the tracker or by looking at each block.
fn origins() -> Vec<Origin> {
    #[cfg(feature = "memory_diagnostics")]
    if let Some(origins) = tracked() {
        return origins;
    }
    let (found, pools) = with(|all| {
        let mut found: HashMap<_, (usize, usize)> = HashMap::new();
        let mut pools = HashMap::new();
        for pool in all.pools() {
            // SAFETY: pools in the list exist, and so do their blocks.
            unsafe {
                pools.insert(pool, Pool::summary(pool).name);
                for block in Blocks::of(pool) {
                    let damaged = Header::damage(block, all.seed()) == Some(Side::Front);
                    let (place, size) = if damaged {
                        (UNKNOWN, 0)
                    } else {
                        (Header::place(block), Header::size(block))
                    };
                    let entry = found.entry((place.file, place.line, pool)).or_default();
                    entry.0 += 1;
                    entry.1 += size;
                }
            }
        }
        (found, pools)
    });
    let origins = found.into_iter().map(|((path, line, pool), row)| Origin {
        file: file(Place { file: path, line }),
        line,
        pool: name(&pools[&pool]),
        row: Row {
            blocks: row.0,
            size: row.1,
            ..Row::default()
        },
    });
    origins.collect()
}

/// The same with their history, if blocks are tracked.
#[cfg(feature = "memory_diagnostics")]
fn tracked() -> Option<Vec<Origin>> {
    let (records, names) = with(|all| {
        let tracker = all.tracker.as_ref()?;
        Some((tracker.records().to_vec(), tracker.names().to_vec()))
    })?;
    let origins = records.iter().map(|record| Origin {
        file: file(record.place),
        line: record.place.line,
        pool: name(&names[record.name as usize]),
        row: Row {
            name: String::new(),
            blocks: record.blocks,
            size: record.size,
            history: History {
                made: record.made,
                made_bytes: record.made_bytes,
                freed: record.made - record.blocks as u64,
                time: record.time,
                longest: record.longest,
            },
        },
    });
    Some(origins.collect())
}

/// Whether there is a history.
fn is_tracking() -> bool {
    #[cfg(feature = "memory_diagnostics")]
    return with(|all| all.tracker.is_some());
    #[cfg(not(feature = "memory_diagnostics"))]
    false
}

/// By what to add blocks together.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum By {
    Place,
    Subsystem,
    Pool,
}

/// Adds together what has the same name, the largest first.
fn rows(origins: &[Origin], by: By) -> Vec<Row> {
    let mut rows: HashMap<String, Row> = HashMap::new();
    for origin in origins {
        let name = match by {
            By::Place => format!("{}:{}", origin.file, origin.line),
            By::Subsystem => subsystem(&origin.file, &origin.pool).to_owned(),
            By::Pool => origin.pool.clone(),
        };
        let row = rows.entry(name).or_default();
        let (all, one) = (&mut row.history, &origin.row.history);
        all.made += one.made;
        all.made_bytes += one.made_bytes;
        all.freed += one.freed;
        all.time = all.time.saturating_add(one.time);
        all.longest = all.longest.max(one.longest);
        row.blocks += origin.row.blocks;
        row.size += origin.row.size;
    }
    let named = rows.into_iter().map(|(name, row)| Row { name, ..row });
    let mut rows: Vec<_> = named.collect();
    rows.sort_by(|a, b| (b.size, &a.name).cmp(&(a.size, &b.name)));
    rows
}

/// The largest rows as text.
#[cfg(feature = "memory_diagnostics")]
pub fn text_of_rows(origins: &[Origin], by: By, most: usize) -> String {
    let mut text = String::new();
    // Text can always be written to a string.
    _ = write_rows(&mut text, &rows(origins, by), most, false);
    text
}

/// Writes the first rows.
fn write_rows(out: &mut String, rows: &[Row], most: usize, tracking: bool) -> fmt::Result {
    write!(out, "{:>10} {:>9} {:>10}", "size", "blocks", "average")?;
    if tracking {
        write!(out, " {:>10} {:>10}", "allocated", "bytes")?;
        write!(out, " {:>10} {:>10}", "lifetime", "longest")?;
    }
    writeln!(out, "  name")?;
    let size = |size: usize| Size(size as u64);
    for row in rows.iter().take(most) {
        let average = row.size.checked_div(row.blocks).unwrap_or(0);
        let (all, each) = (size(row.size), size(average));
        write!(out, "{all:>10} {:>9} {each:>10}", row.blocks)?;
        if tracking {
            let History { made, freed, .. } = row.history;
            let bytes = Size(row.history.made_bytes);
            write!(out, " {made:>10} {bytes:>10}")?;
            // Nothing is known about those that still exist.
            if let Some(average) = row.history.time.checked_div(freed) {
                let (average, longest) = (Time(average), Time(row.history.longest));
                write!(out, " {average:>10} {longest:>10}")?;
            } else {
                write!(out, " {:>10} {:>10}", "-", "-")?;
            }
        }
        writeln!(out, "  {}", row.name)?;
    }
    if rows.len() > most {
        writeln!(out, "and {} more", rows.len() - most)?;
    }
    Ok(())
}

fn write_counters(out: &mut String, title: &str, size: usize, counters: Counters) -> fmt::Result {
    writeln!(
        out,
        "{title}: {} in {} blocks, at most {}, {} blocks with {} allocated so far",
        Size(size as u64),
        counters.blocks,
        Size(counters.peak as u64),
        counters.made,
        Size(counters.made_bytes),
    )
}

fn write_span(out: &mut String, span: &Span, now: u32) -> fmt::Result {
    let (frames, empty) = span.frames(now);
    if frames == 0 {
        return writeln!(out, "  no frame is over yet");
    }
    let per_frame = |value: u64| value as f64 / f64::from(frames);
    let percent = |count: u32| 100.0 * f64::from(count) / f64::from(frames);
    let blocks = per_frame(span.all.blocks);
    let bytes = Size(per_frame(span.all.bytes) as u64);
    writeln!(
        out,
        "  {frames} frames, on average {blocks:.1} blocks and {bytes}"
    )?;
    writeln!(
        out,
        "  {empty:>9} frames ({:>5.1}%) without any",
        percent(empty)
    )?;
    for (i, &count) in span.groups.iter().enumerate() {
        let range = match GROUPS.get(i + 1) {
            Some(next) => format!("{} to {}", GROUPS[i], next - 1),
            None => format!("{} or more", GROUPS[i]),
        };
        let part = percent(count);
        writeln!(
            out,
            "  {count:>9} frames ({part:>5.1}%) with {range} blocks"
        )?;
    }
    let mut most = |title, (frame, Usage { blocks, bytes })| {
        let bytes = Size(bytes);
        writeln!(
            out,
            "  {title}: frame {frame} with {blocks} blocks and {bytes}"
        )
    };
    most("most blocks", span.most)?;
    most("most memory", span.largest)
}

/// What `memframe` shows.
fn write_frames(out: &mut String, frames: &Frames, recent: bool) -> fmt::Result {
    let now = frames.number();
    let Usage { blocks, bytes } = frames.start;
    writeln!(
        out,
        "Allocated before the first frame: {blocks} blocks, {}",
        Size(bytes)
    )?;
    writeln!(out, "Allocated for each frame since the start:")?;
    write_span(out, &frames.whole, now)?;
    if recent && frames.recent.start != frames.whole.start {
        writeln!(out, "Since frame {}:", frames.recent.start)?;
        write_span(out, &frames.recent, now)?;
    }
    Ok(())
}

/// The counters of the current frame.
fn frames(restart: bool) -> Frames {
    let number = frame();
    with(|all| {
        all.frames.advance(number);
        let frames = all.frames;
        if restart {
            all.frames.restart();
        }
        frames
    })
}

/// All of `memreport`.
fn write_report(out: &mut String) -> fmt::Result {
    let tracking = is_tracking();
    let frames = frames(false);
    writeln!(
        out,
        "Memory in frame {}, mode {}",
        frames.number(),
        match tracking {
            false => "count",
            true if diagnostics::width() > 0 => "strict",
            true => "track",
        }
    )?;
    // The pools can grow while this makes room for the list.
    let ((size, counters), real_size, mut pools) = with(|all| {
        // SAFETY: pools in the list exist.
        let pools = all.pools().map(|pool| unsafe { Pool::summary(pool) });
        (all.counters(), all.total(), pools.collect::<Vec<Summary>>())
    });
    write_counters(out, "All pools", size, counters)?;
    writeln!(out, "All pools with headers: {}", Size(real_size as u64))?;
    let (size, counters) = RUST_MEMORY.counters();
    write_counters(out, "Rust code outside of pools", size, counters)?;
    if let Some(line) = diagnostics::summary() {
        out.push_str(&line);
    }
    writeln!(out)?;
    write_frames(out, &frames, false)?;

    writeln!(out, "\nPools:")?;
    let columns = ["size", "at most", "blocks", "allocated"];
    let [size, peak, blocks, made] = columns;
    writeln!(out, "{size:>10} {peak:>10} {blocks:>9} {made:>10}  name")?;
    pools.sort_by_key(|pool| core::cmp::Reverse(pool.size));
    for pool in &pools {
        let Counters {
            peak, blocks, made, ..
        } = pool.counters;
        let (size, peak) = (Size(pool.size as u64), Size(peak as u64));
        let name = name(&pool.name);
        writeln!(out, "{size:>10} {peak:>10} {blocks:>9} {made:>10}  {name}")?;
    }

    let origins = origins();
    for (title, by) in [("Subsystems", By::Subsystem), ("Places", By::Place)] {
        writeln!(out, "\n{title}:")?;
        write_rows(out, &rows(&origins, by), LINES, tracking)?;
    }
    Ok(())
}

/// Prints each line by itself, because the console cuts off long texts.
pub fn print(text: &str) {
    for line in text.split_inclusive('\n') {
        if let Ok(line) = CString::new(line) {
            // SAFETY: a string.
            unsafe { engine::Con_Print(line.as_ptr()) };
        }
    }
}

/// The arguments of a command.
///
/// # Safety
///
/// The engine must have called a command with this.
pub unsafe fn arguments(command: *mut c_void) -> Vec<String> {
    // SAFETY: the caller guarantees this, and the arguments are strings.
    unsafe {
        (1..Bridge_ArgumentCount(command))
            .map(|i| CStr::from_ptr(Bridge_Argument(command, i)))
            .map(|text| text.to_string_lossy().into_owned())
            .collect()
    }
}

/// Writes a file in the directory of the user. Returns whether that worked.
pub fn save(path: &CStr, text: &str) -> bool {
    // SAFETY: strings, and the file is only used if it is open.
    let written = unsafe {
        let file = FS_OpenRealFile(path.as_ptr(), c"wb".as_ptr(), false);
        if file.is_null() {
            return false;
        }
        let written = FS_Write(file, text.as_ptr().cast(), text.len());
        FS_Close(file);
        written
    };
    usize::try_from(written) == Ok(text.len())
}

/// `memcheck`, which tests all blocks.
unsafe extern "C" fn check(_command: *mut c_void) {
    let line = line!() as c_int;
    let place = Place {
        file: FILE.as_ptr(),
        line,
    };
    if diagnostics::check_all(place).is_some_and(|count| count > 0) {
        return;
    }
    // This ends the engine if something is wrong.
    // SAFETY: a constant.
    unsafe { _Mem_CheckSentinelsGlobal(FILE.as_ptr(), line) };
    let (pools, blocks) = with(|all| (all.pools().count(), all.counters().1.blocks));
    print(&format!(
        "{blocks} blocks in {pools} pools are as they should be.\n"
    ));
}

/// `memreport`, which can also write a file.
unsafe extern "C" fn report(command: *mut c_void) {
    // SAFETY: the engine calls this for a command.
    let arguments = unsafe { arguments(command) };
    let to_file = match &arguments[..] {
        [] => false,
        [word] if word == "file" => true,
        _ => return print("usage: memreport [file]\n"),
    };
    let mut text = String::new();
    if write_report(&mut text).is_err() {
        return;
    }
    if !to_file {
        return print(&text);
    }
    print(if save(REPORT, &text) {
        "The report is in memreport.txt.\n"
    } else {
        "^1memreport.txt can't be written.\n"
    });
}

/// `memtop`, the largest subsystems, pools or places.
unsafe extern "C" fn top(command: *mut c_void) {
    // SAFETY: as above.
    let arguments = unsafe { arguments(command) };
    let mut by = By::Subsystem;
    let mut lines = LINES;
    for word in &arguments {
        match &word[..] {
            "subsystems" => by = By::Subsystem,
            "pools" => by = By::Pool,
            "places" => by = By::Place,
            _ => match word.parse() {
                Ok(number) => lines = number,
                Err(_) => return print("usage: memtop [subsystems|pools|places] [lines]\n"),
            },
        }
    }
    let mut text = String::new();
    if write_rows(&mut text, &rows(&origins(), by), lines, is_tracking()).is_ok() {
        print(&text);
    }
}

/// `memframe`, what is allocated in each frame.
unsafe extern "C" fn each_frame(_command: *mut c_void) {
    let mut text = String::new();
    if write_frames(&mut text, &frames(true), true).is_ok() {
        print(&text);
    }
}

/// Adds the commands.
pub fn add_commands() {
    // The user, the server's console and `rcon` can use these, but not other players.
    // SAFETY: C strings, and functions that can always be called for a command.
    unsafe {
        Cmd_AddCommand(
            BOTH,
            c"memreport".as_ptr(),
            report,
            c"shows how much memory is used and what for (memreport file writes it to memreport.txt)"
                .as_ptr(),
        );
        Cmd_AddCommand(
            BOTH,
            c"memtop".as_ptr(),
            top,
            c"shows what uses the most memory, by subsystem or with memtop pools or memtop places, and how many lines of it"
                .as_ptr(),
        );
        Cmd_AddCommand(
            BOTH,
            c"memframe".as_ptr(),
            each_frame,
            c"shows how much memory is allocated in each frame, and since memframe was last used"
                .as_ptr(),
        );
        Cmd_AddCommand(
            BOTH,
            c"memcheck".as_ptr(),
            check,
            c"tests whether something was written next to a block of memory, and ends the engine then"
                .as_ptr(),
        );
    }
}
