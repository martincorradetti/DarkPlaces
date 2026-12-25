//! Pages for the guard mode, and what happens when something uses a closed one.
//!
//! The system stops the program at the instruction that does it. [`fault`] then writes which
//! block it was, and leaves the rest to what the engine does for all crashes. It can run at any
//! moment and in any thread, so it never waits for a lock and never allocates anything.

use core::ffi::CStr;
use core::fmt::{self, Write};
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use std::time::Instant;

use dp_memory::{Found, Guard, Moment, Page, Place, Range, look_up, look_up_before, short};

use super::diagnostics::START;

/// The pages for [`fault`], or null.
static RANGE: AtomicPtr<Range> = AtomicPtr::new(ptr::null_mut());

/// Reserves this many bytes of addresses for blocks from these pools, or returns `None` if the
/// system has no space for that. The pages of an earlier call stay as they are.
pub fn start(size: usize, blocks: usize, pools: &[u8]) -> Option<Guard> {
    let page = system::page_size();
    let count = (size / page).min(u32::MAX as usize - 1);
    if count == 0 {
        return None;
    }
    let table_size = count * size_of::<Page>();
    let pages = system::table(table_size).cast::<Page>();
    if pages.is_null() {
        return None;
    }
    let start = system::reserve(count * page);
    if start.is_null() {
        // SAFETY: nothing uses the table yet.
        unsafe { system::release(pages.cast(), table_size) };
        return None;
    }
    let range = Range {
        start,
        pages,
        count,
        page,
        open: system::open,
        close: system::close,
    };
    // There is no moment when nobody needs it anymore.
    RANGE.store(Box::leak(Box::new(range)), Ordering::Release);
    system::watch();
    // SAFETY: the pages are new and closed, and the table is new and zero.
    Some(unsafe { Guard::new(range, blocks, pools) })
}

/// How many blocks can have their own pages without taking from the system what the rest of the
/// program needs.
pub fn most_blocks() -> usize {
    system::most_parts().saturating_sub(OTHER_PARTS) / 2
}

/// How many parts with different rights are left for threads, libraries and large blocks.
const OTHER_PARTS: usize = 15_000;

/// What an instruction did with an address.
#[derive(Clone, Copy)]
struct Access {
    address: usize,
    /// Unknown on some computers.
    is_write: Option<bool>,
    /// Where the instruction is, or 0.
    instruction: usize,
}

/// Text of a limited length, for when nothing can be allocated.
struct Text {
    bytes: [u8; 1024],
    length: usize,
}

impl Write for Text {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let space = &mut self.bytes[self.length..];
        let count = text.len().min(space.len());
        space[..count].copy_from_slice(&text.as_bytes()[..count]);
        self.length += count;
        Ok(())
    }
}

/// Writes something at once to where errors go.
fn say(write: impl FnOnce(&mut Text) -> fmt::Result) {
    let mut text = Text {
        bytes: [0; 1024],
        length: 0,
    };
    _ = write(&mut text);
    system::write(&text.bytes[..text.length]);
}

/// Reports a wrong access, if it was to one of the pages. Returns whether it was.
fn fault(access: Access) -> bool {
    let range = RANGE.load(Ordering::Acquire);
    if range.is_null() {
        return false;
    }
    // SAFETY: the range stays until the end, and so does its table.
    let (found, is_near) = unsafe {
        let range = &*range;
        if !range.contains(access.address) {
            return false;
        }
        match look_up(range, access.address) {
            Some(found) => (Some(found), false),
            None => (look_up_before(range, access.address), true),
        }
    };
    say(|text| describe(text, access, found.as_ref(), is_near));
    // This asks the system, which could wait for something. What matters is written already.
    system::name_module(access.instruction, |name, offset| {
        say(|text| writeln!(text, "  which is {name}+{offset:#x}"));
    });
    true
}

/// `is_near` means that the address isn't in the block, which is only the nearest in front of it.
fn describe(text: &mut Text, access: Access, found: Option<&Found>, is_near: bool) -> fmt::Result {
    let Access {
        address,
        is_write,
        instruction,
    } = access;
    let what = match is_write {
        Some(true) => "written",
        Some(false) => "read",
        None => "read or written",
    };
    if is_near {
        writeln!(
            text,
            "\nMemory mistake: something was {what} where no block is"
        )?;
    }
    if let Some(found) = found {
        describe_block(text, address, found, is_near, what)?;
    } else {
        writeln!(text, "  the address is {address:#x}")?;
    }
    if instruction != 0 {
        writeln!(text, "  by the instruction at {instruction:#x}")?;
    }
    Ok(())
}

fn describe_block(
    text: &mut Text,
    address: usize,
    found: &Found,
    is_near: bool,
    what: &str,
) -> fmt::Result {
    let block = &found.block;
    let end = block.address + block.size;
    let place = match block.freed {
        Some(_) => "in a freed block",
        None if address >= end => "past the end of a block",
        None => "in front of a block",
    };
    if is_near {
        writeln!(text, "  the nearest one in front of it is")?;
    } else {
        writeln!(text, "\nMemory mistake: something was {what} {place}")?;
    }
    let name = found.pool.map(|c| c as u8);
    let name = CStr::from_bytes_until_nul(&name).unwrap_or_default();
    writeln!(
        text,
        "  block {} of {} bytes at {:#x} in the pool {}",
        block.origin.sequence,
        block.size,
        block.address,
        name.to_str().unwrap_or("?"),
    )?;
    write!(text, "  the address {address:#x} is ")?;
    if address >= end {
        writeln!(text, "{} bytes after the end", address - end)?;
    } else if address >= block.address {
        writeln!(text, "at place {}", address - block.address)?;
    } else {
        writeln!(
            text,
            "{} bytes in front of the data",
            block.address - address
        )?;
    }
    write_moment(text, "allocated", block.place, block.origin.moment)?;
    if let Some((by, moment)) = block.freed {
        write_moment(text, "freed", by, moment)?;
    }
    Ok(())
}

/// Like the function in `diagnostics`, but without allocating anything.
fn write_moment(text: &mut Text, title: &str, place: Place, moment: Moment) -> fmt::Result {
    let name = if place.file.is_null() {
        "unknown"
    } else {
        // SAFETY: names of files are constants of the program.
        let name = unsafe { CStr::from_ptr(place.file) };
        name.to_str().map_or("unknown", short)
    };
    let Moment {
        frame,
        thread,
        time,
    } = moment;
    let now = Instant::now().saturating_duration_since(*START);
    let ago = (now.as_nanos() as u64).saturating_sub(time) / 1_000_000;
    writeln!(
        text,
        "  {title} at {name}:{} in frame {frame} by thread {thread}, {ago} ms ago",
        place.line,
    )
}

/// Calls something with the name of the program or library that has this instruction, and where
/// it is there.
///
/// # Safety
///
/// The name must be a string.
#[cfg(any(
    windows,
    all(
        target_os = "linux",
        any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")
    )
))]
unsafe fn module(name: *const core::ffi::c_char, offset: usize, then: impl FnOnce(&str, usize)) {
    // SAFETY: the caller guarantees this.
    let name = unsafe { CStr::from_ptr(name) }.to_str().unwrap_or("?");
    then(name.rsplit(['/', '\\']).next().unwrap_or(name), offset);
}

#[cfg(unix)]
mod system {
    use core::ffi::{c_int, c_void};
    use core::ptr;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    type Offset = core::ffi::c_long;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    type Offset = i64;

    unsafe extern "C" {
        fn mmap(
            start: *mut c_void,
            size: usize,
            protection: c_int,
            flags: c_int,
            file: c_int,
            offset: Offset,
        ) -> *mut c_void;
        fn munmap(start: *mut c_void, size: usize) -> c_int;
        fn mprotect(start: *mut c_void, size: usize, protection: c_int) -> c_int;
        fn getpagesize() -> c_int;
        #[link_name = "write"]
        fn write_file(file: c_int, bytes: *const c_void, count: usize) -> isize;
    }

    const CLOSED: c_int = 0;
    const READ_WRITE: c_int = 3;
    const FIXED: c_int = 0x10;
    /// Private and without a file. Nothing is set aside for pages that aren't used.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const NEW: c_int = 0x2 | 0x20 | 0x4000;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const NEW: c_int = 0x2 | 0x1000 | 0x40;

    pub fn page_size() -> usize {
        // SAFETY: this has no conditions.
        unsafe { getpagesize() as usize }
    }

    /// New pages, or null.
    fn map(size: usize, protection: c_int) -> *mut u8 {
        // SAFETY: the system chooses a place that is free.
        let memory = unsafe { mmap(ptr::null_mut(), size, protection, NEW, -1, 0) };
        if memory.addr() == usize::MAX {
            ptr::null_mut()
        } else {
            memory.cast()
        }
    }

    pub fn reserve(size: usize) -> *mut u8 {
        map(size, CLOSED)
    }

    /// Memory that is zero.
    pub fn table(size: usize) -> *mut u8 {
        map(size, READ_WRITE)
    }

    /// Gives back memory from `table`.
    ///
    /// # Safety
    ///
    /// Nothing may use it anymore.
    pub unsafe fn release(start: *mut u8, size: usize) {
        // SAFETY: the caller guarantees this.
        unsafe { munmap(start.cast(), size) };
    }

    /// How many parts with different rights the program can have.
    pub fn most_parts() -> usize {
        if cfg!(any(target_os = "linux", target_os = "android")) {
            let text = std::fs::read_to_string("/proc/sys/vm/max_map_count");
            let number = text.ok().and_then(|text| text.trim().parse().ok());
            number.unwrap_or(65_530)
        } else {
            usize::MAX
        }
    }

    /// See `Range::open`.
    pub unsafe fn open(start: *mut u8, size: usize) -> bool {
        // SAFETY: the caller has pages of the range. This fails if there are too many parts, maybe
        // after some of the pages are open.
        unsafe {
            let is_open = mprotect(start.cast(), size, READ_WRITE) == 0;
            if !is_open {
                close(start, size);
            }
            is_open
        }
    }

    /// See `Range::close`.
    pub unsafe fn close(start: *mut u8, size: usize) {
        // SAFETY: the caller has pages of the range that nothing needs anymore. New ones instead
        // of them become one part with the closed pages next to them, whose number is limited.
        unsafe {
            let start = start.cast();
            if mmap(start, size, CLOSED, NEW | FIXED, -1, 0) != start {
                mprotect(start, size, CLOSED);
            }
        }
    }

    pub fn write(bytes: &[u8]) {
        // SAFETY: the bytes exist. There is nothing to do if this fails.
        unsafe { write_file(2, bytes.as_ptr().cast(), bytes.len()) };
    }

    #[cfg(all(
        target_os = "linux",
        any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")
    ))]
    pub use super::signals::{name_module, watch};

    /// On other systems, there is only the crash, without a report.
    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")
    )))]
    mod silent {
        pub fn watch() {
            _ = super::super::fault;
        }

        pub fn name_module(_instruction: usize, _then: impl FnOnce(&str, usize)) {}
    }
    #[cfg(not(all(
        target_os = "linux",
        any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")
    )))]
    pub use silent::{name_module, watch};
}

/// Signals of Linux.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")
))]
mod signals {
    use core::cell::UnsafeCell;
    use core::ffi::{c_char, c_int, c_void};
    use core::ptr;
    use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

    use super::{Access, fault, module};

    /// `struct sigaction`
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Action {
        handler: usize,
        mask: [usize; 128 / size_of::<usize>()],
        flags: c_int,
        restorer: usize,
    }

    const NOTHING: Action = Action {
        handler: 0,
        mask: [0; 128 / size_of::<usize>()],
        flags: 0,
        restorer: 0,
    };

    /// `stack_t`
    #[repr(C)]
    struct Stack {
        start: *mut c_void,
        flags: c_int,
        size: usize,
    }

    /// `Dl_info`
    #[repr(C)]
    struct Module {
        name: *const c_char,
        base: *mut c_void,
        symbol: *const c_char,
        address: *mut c_void,
    }

    unsafe extern "C" {
        fn sigaction(signal: c_int, new: *const Action, old: *mut Action) -> c_int;
        fn sigaltstack(new: *const Stack, old: *mut Stack) -> c_int;
        fn raise(signal: c_int) -> c_int;
        fn dladdr(address: *const c_void, module: *mut Module) -> c_int;
    }

    const SIGNALS: [c_int; 2] = [11, 7];
    const WITH_INFORMATION: c_int = 4;
    const ON_OTHER_STACK: c_int = 0x0800_0000;
    const STACK_IS_MISSING: c_int = 2;
    const STACK_SIZE: usize = 1 << 16;

    /// What was done for these signals before.
    struct Before(UnsafeCell<[Action; 2]>);

    // SAFETY: this is only written in `watch`, before the signals can come here.
    unsafe impl Sync for Before {}

    static BEFORE: Before = Before(UnsafeCell::new([NOTHING; 2]));

    /// From now on, wrong accesses come here first.
    pub fn watch() {
        static WATCHING: AtomicBool = AtomicBool::new(false);
        if WATCHING.swap(true, Relaxed) {
            return;
        }
        // SAFETY: the structures are as the system wants them, and the stack stays.
        unsafe {
            // The stack may be what is wrong. Only this thread, the main one, gets another.
            let mut stack = Stack {
                start: ptr::null_mut(),
                flags: 0,
                size: 0,
            };
            if sigaltstack(ptr::null(), &raw mut stack) == 0 && stack.flags == STACK_IS_MISSING {
                stack = Stack {
                    start: super::system::table(STACK_SIZE).cast(),
                    flags: 0,
                    size: STACK_SIZE,
                };
                if !stack.start.is_null() {
                    sigaltstack(&raw const stack, ptr::null_mut());
                }
            }
            let handler: unsafe extern "C" fn(c_int, *const u8, *const u8) = handle;
            let new = Action {
                handler: handler as usize,
                flags: WITH_INFORMATION | ON_OTHER_STACK,
                ..NOTHING
            };
            let before = BEFORE.0.get().cast::<Action>();
            for (i, signal) in SIGNALS.into_iter().enumerate() {
                sigaction(signal, ptr::null(), before.add(i));
                sigaction(signal, &raw const new, ptr::null_mut());
            }
        }
    }

    /// Where the instruction is, and whether it wanted to write.
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    unsafe fn instruction(context: *const u8) -> (usize, Option<bool>) {
        // The first register in `ucontext_t`, and the numbers of two others.
        let (registers, instruction, error) = if cfg!(target_arch = "x86_64") {
            (40, 16, 19)
        } else {
            (20, 14, 13)
        };
        // SAFETY: the caller has this from the system.
        unsafe {
            let registers = context.add(registers).cast::<usize>();
            let is_write = *registers.add(error) & 2 != 0;
            (*registers.add(instruction), Some(is_write))
        }
    }

    /// The same. Here, only the place of the instruction is easy to find.
    #[cfg(target_arch = "aarch64")]
    unsafe fn instruction(context: *const u8) -> (usize, Option<bool>) {
        // SAFETY: the caller has this from the system.
        unsafe { (*context.add(440).cast::<usize>(), None) }
    }

    /// The system calls this for a wrong access.
    unsafe extern "C" fn handle(signal: c_int, information: *const u8, context: *const u8) {
        // SAFETY: the system gives these to a handler, with the places in `siginfo_t`.
        unsafe {
            let code = *information.add(8).cast::<c_int>();
            let is_access = code > 0;
            if is_access {
                let address = if size_of::<usize>() == 8 { 16 } else { 12 };
                let (instruction, is_write) = instruction(context);
                fault(Access {
                    address: *information.add(address).cast::<usize>(),
                    is_write,
                    instruction,
                });
            }
            // The instruction is tried again after this, and what was there before gets the signal.
            let i = usize::from(signal == SIGNALS[1]);
            sigaction(
                signal,
                BEFORE.0.get().cast::<Action>().add(i),
                ptr::null_mut(),
            );
            if !is_access {
                // Something has sent it.
                raise(signal);
            }
        }
    }

    pub fn name_module(instruction: usize, then: impl FnOnce(&str, usize)) {
        let mut found = Module {
            name: ptr::null(),
            base: ptr::null_mut(),
            symbol: ptr::null(),
            address: ptr::null_mut(),
        };
        // SAFETY: any address is allowed, and the name is a string if there is one.
        unsafe {
            let address = ptr::without_provenance(instruction);
            if dladdr(address, &raw mut found) != 0 && !found.name.is_null() {
                module(found.name, instruction - found.base.addr(), then);
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use core::ffi::{c_char, c_int, c_void};
    use core::ptr;
    use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

    use super::{Access, fault, module};

    /// `EXCEPTION_RECORD`
    #[repr(C)]
    struct Exception {
        code: u32,
        flags: u32,
        next: *mut Exception,
        address: *mut c_void,
        count: u32,
        information: [usize; 15],
    }

    /// `EXCEPTION_POINTERS`
    #[repr(C)]
    struct Pointers {
        exception: *mut Exception,
        context: *mut c_void,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn VirtualAlloc(start: *mut c_void, size: usize, kind: u32, access: u32) -> *mut c_void;
        fn VirtualFree(start: *mut c_void, size: usize, kind: u32) -> c_int;
        fn AddVectoredExceptionHandler(
            first: u32,
            handler: unsafe extern "system" fn(*const Pointers) -> c_int,
        ) -> *mut c_void;
        fn GetStdHandle(number: u32) -> *mut c_void;
        fn WriteFile(
            file: *mut c_void,
            bytes: *const c_void,
            count: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> c_int;
        fn OutputDebugStringA(text: *const c_char);
        fn GetModuleHandleExA(
            flags: u32,
            address: *const c_void,
            module: *mut *mut c_void,
        ) -> c_int;
        fn GetModuleFileNameA(module: *mut c_void, name: *mut c_char, size: u32) -> u32;
    }

    const COMMIT: u32 = 0x1000;
    const RESERVE: u32 = 0x2000;
    const DECOMMIT: u32 = 0x4000;
    const RELEASE: u32 = 0x8000;
    const NO_ACCESS: u32 = 1;
    const READ_WRITE: u32 = 4;
    const ACCESS_VIOLATION: u32 = 0xc000_0005;
    const CONTINUE_SEARCH: c_int = 0;
    const ERROR_OUTPUT: u32 = -12_i32 as u32;
    /// The handle belongs to an address, and doesn't keep the module loaded.
    const FROM_ADDRESS: u32 = 4 | 2;

    /// On all computers for which the engine is built.
    pub fn page_size() -> usize {
        4096
    }

    pub fn reserve(size: usize) -> *mut u8 {
        // SAFETY: the system chooses a place that is free. It is null if there is none.
        unsafe { VirtualAlloc(ptr::null_mut(), size, RESERVE, NO_ACCESS).cast() }
    }

    /// Memory that is zero.
    pub fn table(size: usize) -> *mut u8 {
        // SAFETY: as above.
        unsafe { VirtualAlloc(ptr::null_mut(), size, RESERVE | COMMIT, READ_WRITE).cast() }
    }

    /// Gives back memory from `table`.
    ///
    /// # Safety
    ///
    /// Nothing may use it anymore.
    pub unsafe fn release(start: *mut u8, _size: usize) {
        // SAFETY: the caller guarantees this. The system knows the size.
        unsafe { VirtualFree(start.cast(), 0, RELEASE) };
    }

    /// There is no limit for the number of parts.
    pub fn most_parts() -> usize {
        usize::MAX
    }

    /// See `Range::open`. Only reserving goes in steps of 64 KB, but not this.
    pub unsafe fn open(start: *mut u8, size: usize) -> bool {
        // SAFETY: the caller has pages of the range.
        unsafe { !VirtualAlloc(start.cast(), size, COMMIT, READ_WRITE).is_null() }
    }

    /// See `Range::close`.
    pub unsafe fn close(start: *mut u8, size: usize) {
        // SAFETY: the caller has pages of the range that nothing needs anymore.
        unsafe { VirtualFree(start.cast(), size, DECOMMIT) };
    }

    /// Also for debuggers, because a program with a window has nowhere else to write.
    pub fn write(bytes: &[u8]) {
        let mut text = [0_u8; 1025];
        let count = bytes.len().min(1024);
        text[..count].copy_from_slice(&bytes[..count]);
        let mut written = 0;
        // SAFETY: the text exists and ends with a zero. A missing file is an error without effect.
        unsafe {
            let file = GetStdHandle(ERROR_OUTPUT);
            WriteFile(
                file,
                text.as_ptr().cast(),
                count as u32,
                &raw mut written,
                ptr::null_mut(),
            );
            OutputDebugStringA(text.as_ptr().cast());
        }
    }

    /// From now on, wrong accesses come here first.
    pub fn watch() {
        static WATCHING: AtomicBool = AtomicBool::new(false);
        if !WATCHING.swap(true, Relaxed) {
            // SAFETY: the function is as the system wants it.
            unsafe { AddVectoredExceptionHandler(1, handle) };
        }
    }

    /// The system calls this for all exceptions, before anything else.
    unsafe extern "system" fn handle(pointers: *const Pointers) -> c_int {
        static REPORTED: AtomicBool = AtomicBool::new(false);
        // SAFETY: the system gives this to a handler. The first two numbers say what it was.
        unsafe {
            let exception = (*pointers).exception;
            if (*exception).code == ACCESS_VIOLATION
                && (*exception).count >= 2
                && !REPORTED.load(Relaxed)
            {
                let [kind, address, ..] = (*exception).information;
                let access = Access {
                    address,
                    is_write: Some(kind == 1),
                    instruction: (*exception).address.addr(),
                };
                if fault(access) {
                    REPORTED.store(true, Relaxed);
                }
            }
        }
        CONTINUE_SEARCH
    }

    pub fn name_module(instruction: usize, then: impl FnOnce(&str, usize)) {
        let mut handle = ptr::null_mut();
        let mut name = [0; 512];
        // SAFETY: any address is allowed, and the name always ends with a zero because the last
        // byte isn't given to the system.
        unsafe {
            let address = ptr::without_provenance(instruction);
            if GetModuleHandleExA(FROM_ADDRESS, address, &raw mut handle) != 0 {
                GetModuleFileNameA(handle, name.as_mut_ptr(), 511);
                module(name.as_ptr(), instruction - handle.addr(), then);
            }
        }
    }
}
