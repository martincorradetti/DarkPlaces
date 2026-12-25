//! `zone.c` and its replacement do the same with the same requests: the same data, sizes,
//! order, messages and errors.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::fmt::Write;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::zone::*;
use dp_oracle::zone::*;
use dp_oracle::{Rng, console};

/// Each version has only one list of pools.
fn lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One of the versions.
#[derive(Clone, Copy)]
struct Functions {
    alloc: unsafe extern "C" fn(
        *mut Pool,
        *mut c_void,
        usize,
        usize,
        *const c_char,
        c_int,
    ) -> *mut c_void,
    free: unsafe extern "C" fn(*mut c_void, *const c_char, c_int),
    alloc_pool:
        unsafe extern "C" fn(*const c_char, c_uint, *mut Pool, *const c_char, c_int) -> *mut Pool,
    free_pool: unsafe extern "C" fn(*mut *mut Pool, *const c_char, c_int),
    empty_pool: unsafe extern "C" fn(*mut Pool, *const c_char, c_int),
    check: unsafe extern "C" fn(*mut c_void, *const c_char, c_int),
    check_all: unsafe extern "C" fn(*const c_char, c_int),
    copy: unsafe extern "C" fn(*mut Pool, *const c_char, *const c_char, c_int) -> *mut c_char,
    is_allocated: unsafe extern "C" fn(*mut Pool, *const c_void) -> bool,
    free_array: unsafe extern "C" fn(*mut Array),
    alloc_record: unsafe extern "C" fn(*mut Array) -> *mut c_void,
    free_record: unsafe extern "C" fn(*mut Array, *mut c_void),
    record_at: unsafe extern "C" fn(*const Array, usize) -> *mut c_void,
}

static C: Functions = Functions {
    alloc: c__Mem_Alloc,
    free: c__Mem_Free,
    alloc_pool: c__Mem_AllocPool,
    free_pool: c__Mem_FreePool,
    empty_pool: c__Mem_EmptyPool,
    check: c__Mem_CheckSentinels,
    check_all: c__Mem_CheckSentinelsGlobal,
    copy: c__Mem_strdup,
    is_allocated: c_Mem_IsAllocated,
    free_array: c_Mem_ExpandableArray_FreeArray,
    alloc_record: c_Mem_ExpandableArray_AllocRecord,
    free_record: c_Mem_ExpandableArray_FreeRecord,
    record_at: c_Mem_ExpandableArray_RecordAtIndex,
};

static RUST: Functions = Functions {
    alloc: _Mem_Alloc,
    free: _Mem_Free,
    alloc_pool: _Mem_AllocPool,
    free_pool: _Mem_FreePool,
    empty_pool: _Mem_EmptyPool,
    check: _Mem_CheckSentinels,
    check_all: _Mem_CheckSentinelsGlobal,
    copy: _Mem_strdup,
    is_allocated: Mem_IsAllocated,
    free_array: Mem_ExpandableArray_FreeArray,
    alloc_record: Mem_ExpandableArray_AllocRecord,
    free_record: Mem_ExpandableArray_FreeRecord,
    record_at: Mem_ExpandableArray_RecordAtIndex,
};

const FILES: [&CStr; 3] = [c"one.c", c"two.c", c"three.rs"];

/// What comes after an address. Windows writes it with 16 digits and without `0x`.
fn after_address(word: &str) -> Option<&str> {
    let digits = word.strip_prefix("0x").unwrap_or(word);
    let rest = digits.trim_start_matches(|c: char| c.is_ascii_hexdigit());
    (digits.len() < word.len() || digits.len() - rest.len() == 16).then_some(rest)
}

/// What was printed, without addresses and the places inside of the versions.
fn printed() -> String {
    let mut text = String::from_utf8(console()).unwrap();
    // Only the guard mode says this.
    if let Some(at) = text.find("^3Memory guard: ") {
        let end = at + text[at..].find('\n').unwrap() + 1;
        text.replace_range(at..end, "");
    }
    // The Rust version doesn't say where these were allocated.
    for start in ["head sentinel (alloc at ", "pool sentinel 1 (allocpool at "] {
        while let Some(at) = text.find(start) {
            let end = at + text[at..].find(", ").unwrap();
            text.replace_range(at..end, &start.replace("at ", "somewhere"));
        }
    }
    let mut out = String::with_capacity(text.len());
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let place = ["zone.c:", "zone.rs:"].iter().find_map(|name| {
            let at = word.find(name)?;
            Some(word[at + name.len()..].trim_start_matches(|c: char| c.is_ascii_digit()))
        });
        if let Some(rest) = place {
            out.push_str("HERE");
            out.push_str(rest);
        } else if let Some(rest) = after_address(word) {
            out.push_str("ADDRESS");
            out.push_str(rest);
        } else {
            out.push_str(word);
        }
    }
    out
}

/// The same without what blocks need besides their data. In C, this grows with each block that is
/// freed, see `actual_sizes`.
fn compared() -> String {
    let mut out = String::new();
    for line in printed().split_inclusive('\n') {
        let number = [("k (", "k actual)"), ("allocated size: ", "MB)\n")];
        let place = number.iter().find_map(|(start, end)| {
            let start = line.find(start)? + start.len();
            Some(start..start + line[start..].find(end)?)
        });
        if let Some(place) = place {
            out += &line[..place.start];
            out += "ACTUAL";
            out += &line[place.end..];
        } else {
            out += line;
        }
    }
    out
}

/// Calls something that may end the engine. Returns whether it did.
fn caught<F: FnMut()>(mut call: F) -> bool {
    unsafe extern "C" fn run<F: FnMut()>(call: *mut c_void) {
        // SAFETY: the function below passes its own closure.
        unsafe { (*call.cast::<F>())() }
    }
    // SAFETY: an error only skips frames without destructors.
    unsafe { oracle_catch_with(run::<F>, (&raw mut call).cast()) }
}

/// Changes a setting of both versions.
fn set(c: *mut Setting, rust: &'static OwnSetting, value: f32) {
    // SAFETY: the tests have the lock, and settings of Rust are used in the same way.
    unsafe {
        (*c).value = value;
        (*c).integer = value as c_int;
    }
    rust.change(value);
}

fn debug(messages: c_int, checks: c_int, larger: f32) {
    set(
        &raw mut c_developer_memory,
        &developer_memory,
        messages as f32,
    );
    set(
        &raw mut c_developer_memorydebug,
        &developer_memorydebug,
        checks as f32,
    );
    let (c, rust) = (
        &raw mut c_developer_memoryreportlargerthanmb,
        &developer_memoryreportlargerthanmb,
    );
    set(c, rust, larger);
    console();
}

/// The arguments of the engine. Diagnostic builds know more about blocks, but do the same.
struct Arguments([[*const c_char; 10]; 4]);

// SAFETY: constants.
unsafe impl Sync for Arguments {}

static ARGUMENTS: Arguments = Arguments({
    const fn mode(name: &'static CStr) -> [*const c_char; 10] {
        [
            c"darkplaces".as_ptr(),
            c"-memdebug".as_ptr(),
            name.as_ptr(),
            // Only for the mode guard, which has to work without space for all blocks.
            c"-memguard".as_ptr(),
            c"*".as_ptr(),
            c"-memguardblocks".as_ptr(),
            c"60".as_ptr(),
            c"-memguardsize".as_ptr(),
            c"2".as_ptr(),
            null(),
        ]
    }
    [
        mode(c"count"),
        mode(c"track"),
        mode(c"strict"),
        mode(c"guard"),
    ]
});

/// What diagnostic builds can do. Others only have one mode.
const MODES: &[usize] = if cfg!(feature = "memory_diagnostics") {
    &[0, 1, 2, 3]
} else {
    &[0]
};
/// How often the random requests start again. The other modes make them slower.
const ROUNDS: u64 = if cfg!(feature = "memory_diagnostics") {
    100
} else {
    400
};
/// This one and those after it find mistakes.
const STRICT: usize = 2;
const GUARD: usize = 3;

/// Starts both versions again, without a lock.
fn start(mode: usize) {
    // SAFETY: the caller has the lock. Pools of earlier tests stay.
    unsafe {
        oracle_set_arguments(9, ARGUMENTS.0[mode].as_ptr());
        c_Memory_Init();
        Memory_Init();
        c_Memory_Shutdown();
        Memory_Shutdown();
    }
    #[cfg(feature = "memory_diagnostics")]
    {
        // The settings only count from then on.
        // SAFETY: as above.
        unsafe { Memory_Init_Commands() };
        MEMORY_GO_ON.change(1.0);
        MEMORY_REPORTS.change(1e6);
    }
    debug(0, 0, 16.0);
}

fn lists(smallest: usize) -> [String; 2] {
    // SAFETY: all pools exist.
    unsafe {
        c_Mem_PrintList(smallest);
        c_Mem_PrintStats();
        let c = compared();
        Mem_PrintList(smallest);
        Mem_PrintStats();
        [c, compared()]
    }
}

/// A block of both versions, with the number of its pool.
struct Block {
    data: [*mut c_void; 2],
    size: usize,
    alignment: usize,
    pool: usize,
}

struct PoolPair {
    pools: [*mut Pool; 2],
    parent: Option<usize>,
    children: usize,
    /// Bytes that were counted, but not allocated, because there weren't so many.
    missing: usize,
}

struct ArrayPair {
    arrays: [Box<Array>; 2],
    records: Vec<[*mut c_void; 2]>,
}

struct Game {
    mode: usize,
    rng: Rng,
    pools: Vec<PoolPair>,
    blocks: Vec<Block>,
    counts: [usize; 14],
    texts: String,
}

fn bytes<'a>(data: *mut c_void, size: usize) -> &'a [u8] {
    // SAFETY: the tests only pass blocks of this size.
    unsafe { std::slice::from_raw_parts(data.cast(), size) }
}

/// How far the data is from the start of its memory.
fn offset(data: *mut c_void) -> usize {
    // SAFETY: the first field of the header is the start.
    unsafe { data.addr() - *data.cast::<usize>().byte_sub(56) }
}

impl Game {
    fn size(&mut self) -> usize {
        match self.rng.below(20) {
            0 => 0,
            1 => 1024,
            2..12 => 1 + self.rng.below(64),
            12..19 => 1 + self.rng.below(3000),
            _ => 1 + self.rng.below(200_000),
        }
    }

    /// Calls both versions and compares what they print, and whether they end the engine.
    fn both(&mut self, mut call: impl FnMut(&Functions, usize)) -> bool {
        let errors = [&C, &RUST].map(|functions| {
            let i = usize::from(std::ptr::eq(functions, &RUST));
            let mut out = false;
            // SAFETY of the call: see `caught`.
            out |= caught(|| call(functions, i));
            (out, compared())
        });
        assert_eq!(errors[0], errors[1]);
        self.texts += &errors[0].1;
        errors[0].0
    }

    /// Fills a block and notes it.
    fn note(&mut self, data: [*mut c_void; 2], size: usize, alignment: usize, pool: usize) {
        let value = self.rng.bits() as u8;
        for data in data {
            // SAFETY: the block has this size.
            unsafe { data.cast::<u8>().write_bytes(value, size) };
        }
        self.blocks.push(Block {
            data,
            size,
            alignment,
            pool,
        });
    }

    fn step(&mut self) {
        let kind = self.rng.below(100);
        let file = FILES[self.rng.below(3)].as_ptr();
        let line = self.rng.below(5000) as c_int;
        let pool = self.rng.below(self.pools.len());
        let pools = self.pools[pool].pools;
        let kind = match kind {
            0..35 => 0,
            35..60 => 1,
            60..76 => 2,
            76..82 => 3,
            82..84 => 4,
            84..86 => 5,
            86..88 => 6,
            88..89 => 7,
            89..91 => 8,
            91..95 => 9,
            95..98 => 10,
            98 => 11,
            _ => 12,
        };
        self.counts[kind] += 1;
        match kind {
            // A new block.
            0 if self.blocks.len() < 400 => {
                let size = self.size();
                let largest = [13, 5, 5, 5][self.rng.below(4)];
                let alignment = 1 << self.rng.below(largest);
                let mut data = [null_mut(); 2];
                self.both(|functions, i| {
                    // SAFETY: the pool exists, here and below.
                    data[i] = unsafe {
                        (functions.alloc)(pools[i], null_mut(), size, alignment, file, line)
                    };
                });
                if size == 0 {
                    assert_eq!(data, [null_mut(); 2]);
                    return;
                }
                for data in data {
                    assert_eq!(data.addr() % alignment, 0);
                    assert!(bytes(data, size).iter().all(|&byte| byte == 0));
                }
                if alignment <= 16 && self.mode != GUARD {
                    let more = 32 * usize::from(cfg!(feature = "memory_diagnostics"));
                    assert_eq!(offset(data[0]) + more, offset(data[1]));
                }
                self.note(data, size, alignment, pool);
            }
            // Free one.
            0 | 1 => {
                if self.blocks.is_empty() {
                    return;
                }
                let block = self.blocks.swap_remove(self.rng.below(self.blocks.len()));
                let null = self.rng.below(100) == 0;
                self.both(|functions, i| {
                    // SAFETY: the block exists.
                    unsafe {
                        if null {
                            (functions.free)(null_mut(), file, line);
                        }
                        (functions.free)(block.data[i], file, line);
                    }
                });
            }
            // Another size, sometimes in another pool.
            2 => {
                if self.blocks.is_empty() {
                    return;
                }
                let block = self.blocks.swap_remove(self.rng.below(self.blocks.len()));
                let size = self.size();
                let same = self.rng.below(3) > 0;
                let mut data = [null_mut(); 2];
                self.both(|functions, i| {
                    let pool = if same { null_mut() } else { pools[i] };
                    // SAFETY: the block exists.
                    data[i] =
                        unsafe { (functions.alloc)(pool, block.data[i], size, 16, file, line) };
                });
                if size > 0 {
                    assert_eq!(bytes(data[0], size), bytes(data[1], size));
                    let kept = size.min(block.size);
                    assert!(bytes(data[1], size)[kept..].iter().all(|&byte| byte == 0));
                    self.note(data, size, 16, if same { block.pool } else { pool });
                }
            }
            // A text.
            3 => {
                let text = CString::new(vec![b'a'; self.rng.below(300)]).unwrap();
                let missing = self.rng.below(20) == 0;
                let mut data = [null_mut(); 2];
                self.both(|functions, i| {
                    let text = if missing { null() } else { text.as_ptr() };
                    // SAFETY: a string or null.
                    data[i] = unsafe { (functions.copy)(pools[i], text, file, line).cast() };
                });
                if !missing {
                    let all = text.as_bytes_with_nul();
                    assert!(data.iter().all(|&data| bytes(data, all.len()) == all));
                    let more = 32 * usize::from(cfg!(feature = "memory_diagnostics"));
                    if self.mode != GUARD {
                        assert_eq!(offset(data[0]) + more, offset(data[1]));
                    }
                    self.note(data, all.len(), 1, pool);
                }
            }
            // A new pool, sometimes as a part of another.
            4 if self.pools.len() < 20 => {
                let long = "n".repeat(127);
                let names = ["Player models", "", "100% %s %n", &long];
                let name = CString::new(names[self.rng.below(4)]).unwrap();
                let parent = (self.rng.below(4) == 0).then_some(pool);
                let flags = self.rng.below(3) as c_uint;
                let mut made = [null_mut(); 2];
                self.both(|functions, i| {
                    let parent = parent.map_or(null_mut(), |_| pools[i]);
                    // SAFETY: a string.
                    made[i] =
                        unsafe { (functions.alloc_pool)(name.as_ptr(), flags, parent, file, line) };
                });
                if let Some(parent) = parent {
                    self.pools[parent].children += 1;
                }
                self.pools.push(PoolPair {
                    pools: made,
                    parent,
                    children: 0,
                    missing: 0,
                });
            }
            // Free a pool without parts.
            4 | 5 => {
                if self.pools.len() < 3 {
                    return;
                }
                let gone = 2 + self.rng.below(self.pools.len() - 2);
                if self.pools[gone].children > 0 {
                    return;
                }
                let PoolPair {
                    mut pools, parent, ..
                } = self.pools.swap_remove(gone);
                self.blocks.retain(|block| block.pool != gone);
                // The last one has its number now.
                let last = self.pools.len();
                let parts = self.pools.iter_mut().map(|part| &mut part.parent);
                for parent in parts.filter(|parent| **parent == Some(last)) {
                    *parent = Some(gone);
                }
                for block in self.blocks.iter_mut().filter(|block| block.pool == last) {
                    block.pool = gone;
                }
                if let Some(parent) = parent {
                    let parent = if parent == last { gone } else { parent };
                    self.pools[parent].children -= 1;
                }
                self.both(|functions, i| {
                    let mut none = null_mut();
                    // SAFETY: the pool exists.
                    unsafe {
                        (functions.free_pool)(&raw mut pools[i], file, line);
                        (functions.free_pool)(&raw mut none, file, line);
                    }
                });
                assert_eq!(pools, [null_mut(); 2]);
            }
            // Free everything in a pool and its parts.
            6 => {
                let mut empty = vec![pool];
                let mut done = 0;
                while let Some(&whole) = empty.get(done) {
                    let parts = self.pools.iter().enumerate();
                    let parts = parts.filter(|(_, part)| part.parent == Some(whole));
                    empty.extend(parts.map(|(i, _)| i));
                    done += 1;
                }
                self.blocks.retain(|block| !empty.contains(&block.pool));
                self.both(|functions, i| {
                    // SAFETY: the pool exists.
                    unsafe { (functions.empty_pool)(pools[i], file, line) };
                });
            }
            7 => {
                let smallest = [0, 1, 100, 1 << 30][self.rng.below(4)];
                let [c, rust] = lists(smallest);
                assert_eq!(c, rust);
                self.texts += &c;
            }
            8 => {
                let (messages, checks) = (self.rng.below(2), self.rng.below(2));
                // The second is exactly 1024 bytes.
                let larger = [0.0, 1.0 / 1024.0, 0.1, 16.0][self.rng.below(4)];
                debug(messages as c_int, checks as c_int, larger);
            }
            9 => {
                if self.blocks.is_empty() {
                    return;
                }
                let i = self.rng.below(self.blocks.len());
                let Block {
                    data, pool: owner, ..
                } = self.blocks[i];
                let owner = self.pools[owner].pools;
                let mut results = [[false; 4]; 2];
                self.both(|functions, i| {
                    // SAFETY: the block and the pools exist, and the data can be anything.
                    unsafe {
                        (functions.check)(data[i], file, line);
                        (functions.check_all)(file, line);
                        let next = data[i].wrapping_byte_add(1);
                        results[i] = [
                            (functions.is_allocated)(null_mut(), data[i]),
                            (functions.is_allocated)(owner[i], data[i]),
                            (functions.is_allocated)(pools[i], data[i]),
                            (functions.is_allocated)(null_mut(), next),
                        ];
                    }
                });
                assert_eq!(results[0], results[1]);
                assert!(results[0][..2] == [true; 2] && !results[0][3]);
            }
            10 => self.actual_sizes(),
            // A check value changes for a moment.
            11 => {
                if self.blocks.is_empty() {
                    return;
                }
                let i = self.rng.below(self.blocks.len());
                let Block {
                    data,
                    size,
                    alignment,
                    ..
                } = self.blocks[i];
                let mut place = [-4, -1, size as isize, size as isize + 3][self.rng.below(4)];
                // The closed page can begin right after the data, or up to 7 bytes later.
                if self.mode == GUARD && place >= 0 {
                    let has_rest = size % alignment.max(8) != 0;
                    place = if has_rest { size as isize } else { -1 };
                }
                let bit = 1 << self.rng.below(8);
                let what = self.rng.below(4);
                let flip = |data: *mut c_void| {
                    // SAFETY: the check values are next to the data.
                    unsafe { *data.cast::<u8>().offset(place) ^= bit };
                };
                data.into_iter().for_each(flip);
                if self.mode >= STRICT {
                    // This repairs the block, and has other messages.
                    let call = |functions: &Functions, data: *mut c_void| {
                        let ended = caught(|| {
                            // SAFETY: as below.
                            unsafe { (functions.check)(data, file, line) }
                        });
                        (ended, printed())
                    };
                    let (ended, text) = call(&RUST, data[1]);
                    let place = if place < 0 {
                        "in front of"
                    } else {
                        "past the end of"
                    };
                    let wanted = format!("something was written {place} a block\n");
                    assert!(!ended && text.contains(&wanted), "{text}");
                    assert_eq!(call(&RUST, data[1]), (false, String::new()));
                    return flip(data[0]);
                }
                let ended = self.both(|functions, i| {
                    // SAFETY: the block exists, and only these values are wrong.
                    unsafe {
                        match what {
                            0 => (functions.check)(data[i], file, line),
                            1 => (functions.check_all)(file, line),
                            _ => (functions.free)(data[i], file, line),
                        }
                    }
                });
                assert!(ended);
                data.into_iter().for_each(flip);
            }
            // Wrong requests that both versions notice.
            _ => {
                let what = self.rng.below(4);
                let ended = self.both(|functions, i| {
                    // SAFETY: these end with an error.
                    unsafe {
                        match what {
                            0 => {
                                (functions.alloc)(null_mut(), null_mut(), 5, 16, file, line);
                            }
                            1 => (functions.check)(null_mut(), file, line),
                            2 => (functions.empty_pool)(null_mut(), file, line),
                            _ => {
                                let size = isize::MAX as usize;
                                (functions.alloc)(pools[i], null_mut(), size, 16, file, line);
                            }
                        }
                    }
                });
                assert!(ended);
                if what == 3 {
                    let missing = &mut self.pools[pool].missing;
                    *missing = missing.wrapping_add(isize::MAX as usize + 16 + 60);
                }
            }
        }
    }

    /// The Rust version knows how much it got from the system, also after blocks were freed.
    fn actual_sizes(&self) {
        let blocks = self.blocks.iter();
        let blocks = blocks.map(|block| block.size + block.alignment + 60);
        let pools = self.pools.iter().map(|pool| pool.missing.wrapping_add(216));
        let all = blocks.chain(pools).fold(0, usize::wrapping_add);
        assert_eq!(Mem_TotalAllocated(), all);
        // SAFETY: all pools exist.
        assert!(unsafe { c_Mem_TotalAllocated() } >= all);
    }

    fn compare_data(&self) {
        for block in &self.blocks {
            let [c, rust] = block.data.map(|data| bytes(data, block.size));
            assert_eq!(c, rust);
        }
    }
}

fn expect(texts: &str, wanted: &[&str]) {
    let missing = wanted.iter().filter(|text| !texts.contains(**text));
    let missing = missing.fold(String::new(), |mut out, text| {
        _ = writeln!(out, "{text}");
        out
    });
    assert!(missing.is_empty(), "never printed:\n{missing}");
}

#[test]
fn random_requests_match() {
    let _guard = lock();
    let mut texts = String::new();
    for seed in 0..ROUNDS {
        let mode = MODES[seed as usize % MODES.len()];
        start(mode);
        // SAFETY: both versions have started.
        let first = unsafe { [[c_tempmempool, tempmempool], [c_zonemempool, zonemempool]] };
        let mut game = Game {
            mode,
            rng: Rng(seed),
            pools: first
                .map(|pools| PoolPair {
                    pools,
                    parent: None,
                    children: 0,
                    missing: 0,
                })
                .into(),
            blocks: Vec::new(),
            counts: [0; 14],
            texts: String::new(),
        };
        for i in 0..5000 {
            game.step();
            if i % 100 == 0 {
                game.compare_data();
                game.texts.truncate(1 << 20);
            }
        }
        debug(0, 0, 16.0);
        game.actual_sizes();
        let [c, rust] = lists(0);
        assert_eq!(c, rust);
        assert!(game.counts[..13].iter().all(|&count| count > 0));
        texts += &game.texts;
        texts += &c;
    }
    expect(
        &texts,
        &[
            "Mem_Alloc: pool Zone, file one.c:",
            "Mem_Free: pool Temporary Memory, alloc ",
            "Mem_Free: data == NULL (called at",
            "trashed head sentinel (alloc somewhere, ",
            "trashed tail sentinel (alloc at",
            ", sentinel check at",
            ", free at",
            "Mem_Alloc: pool == NULL (alloc at",
            "Mem_CheckSentinels: data == NULL",
            "Mem_EmptyPool: pool == NULL",
            "Mem_EmptyPool: pool is already free",
            "Mem_Alloc: out of memory (alloc of size 9223372036854775808",
            "has sprung a leak totalling",
            " byte change) TEMP",
            " byte change) \n",
            "bytes allocated at three.rs:",
        ],
    );
}

/// Lists with more blocks than are copied at once.
#[test]
fn long_lists_match() {
    let _guard = lock();
    start(MODES[MODES.len() - 1]);
    for count in [255, 1, 1, 255, 1, 700] {
        for i in 0..count {
            let size = 1 + i % 40;
            // SAFETY: the pools exist.
            unsafe {
                c__Mem_Alloc(
                    c_tempmempool,
                    null_mut(),
                    size,
                    16,
                    c"a.c".as_ptr(),
                    i as c_int,
                );
                _Mem_Alloc(
                    tempmempool,
                    null_mut(),
                    size,
                    16,
                    c"a.c".as_ptr(),
                    i as c_int,
                );
            }
        }
        for smallest in [0, 20] {
            let [c, rust] = lists(smallest);
            assert_eq!(c, rust);
        }
    }
}

/// Damaged pools, and pools and blocks that don't exist anymore, as far as both notice it.
#[test]
fn damaged_pools_match() {
    let _guard = lock();
    start(MODES[MODES.len() - 1]);
    let mut texts = String::new();
    // SAFETY: the pools exist, and only their check values are changed.
    let pools = unsafe {
        [&C, &RUST].map(|functions| {
            let name = c"damaged".as_ptr();
            (functions.alloc_pool)(name, 0, null_mut(), c"made.c".as_ptr(), 3)
        })
    };
    for place in [0, 212] {
        for what in 0..4 {
            let results = [(&C, pools[0]), (&RUST, pools[1])].map(|(functions, pool)| {
                // SAFETY: as above.
                unsafe {
                    *pool.cast::<u8>().add(place) ^= 4;
                    let ended = caught(|| {
                        let mut pointer = pool;
                        let file = c"use.c".as_ptr();
                        match what {
                            0 => (functions.check_all)(file, 9),
                            1 => (functions.empty_pool)(pool, file, 9),
                            2 => (functions.free_pool)(&raw mut pointer, file, 9),
                            // It isn't in the list.
                            _ => {
                                let mut other = std::mem::zeroed::<[u64; 27]>();
                                let mut other = (&raw mut other).cast();
                                (functions.free_pool)(&raw mut other, file, 9);
                            }
                        }
                    });
                    *pool.cast::<u8>().add(place) ^= 4;
                    (ended, printed())
                }
            });
            assert!(results[0].0);
            assert_eq!(results[0], results[1]);
            texts += &results[0].1;
        }
    }
    expect(
        &texts,
        &[
            "Mem_CheckSentinelsGlobal: trashed pool sentinel 1 (allocpool somewhere, sentinel check at use.c:9)",
            "Mem_EmptyPool: trashed pool sentinel 2 (allocpool at made.c:3, emptypool at use.c:9)",
            "Mem_FreePool: trashed pool sentinel 2 (allocpool at made.c:3, freepool at use.c:9)",
            "Mem_FreePool: pool already free (freepool at use.c:9)",
        ],
    );
}

#[test]
fn arrays_match() {
    let _guard = lock();
    start(MODES[MODES.len() - 1]);
    debug(1, 0, 16.0);
    let mut rng = Rng(5);
    let mut texts = String::new();
    for round in 0..60 {
        let record_size = 1 + rng.below(60);
        let piece = 1 + rng.below(if round % 4 == 0 { 2 } else { 70 }) as c_int;
        // SAFETY: the pools exist, and all zeros is an array.
        let mut pair = unsafe {
            let mut arrays =
                [Box::<Array>::new_zeroed(), Box::new_zeroed()].map(|a| a.assume_init());
            c_Mem_ExpandableArray_NewArray(&mut *arrays[0], c_zonemempool, record_size, piece);
            Mem_ExpandableArray_NewArray(&mut *arrays[1], zonemempool, record_size, piece);
            ArrayPair {
                arrays,
                records: Vec::new(),
            }
        };
        let steps = if round % 4 == 0 { 1500 } else { 400 };
        for _ in 0..steps {
            let kind = rng.below(if round % 4 == 0 { 12 } else { 8 });
            let chosen = (!pair.records.is_empty()).then(|| rng.below(pair.records.len()));
            let results = [&C, &RUST].map(|functions| {
                let i = usize::from(std::ptr::eq(functions, &RUST));
                let array: *mut Array = &mut *pair.arrays[i];
                let mut result = null_mut();
                let ended = caught(|| {
                    // SAFETY: the array and its records are valid, or it is noticed.
                    unsafe {
                        match (kind, chosen) {
                            (0 | 1, Some(chosen)) => {
                                (functions.free_record)(array, pair.records[chosen][i]);
                            }
                            (2, Some(chosen)) if record_size > 1 => {
                                let inside = pair.records[chosen][i].byte_add(1);
                                (functions.free_record)(array, inside);
                            }
                            (3, Some(chosen)) => {
                                let mut other = 0_u8;
                                (functions.free_record)(array, (&raw mut other).cast());
                                let record = pair.records[chosen][i];
                                (functions.free_record)(array, record);
                                (functions.free_record)(array, record);
                            }
                            _ => result = (functions.alloc_record)(array),
                        }
                    }
                });
                (ended, result, printed())
            });
            assert_eq!(results[0].0, results[1].0);
            assert_eq!(results[0].2, results[1].2);
            texts += &results[0].2;
            texts.truncate(1 << 20);
            let records = [results[0].1, results[1].1];
            if let (0 | 1 | 3, Some(chosen)) = (kind, chosen) {
                pair.records.swap_remove(chosen);
            } else if !records[0].is_null() {
                for record in records {
                    assert!(bytes(record, record_size).iter().all(|&byte| byte == 0));
                    // SAFETY: the record has this size.
                    unsafe { record.cast::<u8>().write_bytes(7, record_size) };
                }
                pair.records.push(records);
            }
            // SAFETY: the arrays are valid.
            unsafe {
                let range = c_Mem_ExpandableArray_IndexRange(&*pair.arrays[0]);
                assert_eq!(range, Mem_ExpandableArray_IndexRange(&*pair.arrays[1]));
                let index = rng.below(range + 80);
                let found = [
                    (C.record_at)(&*pair.arrays[0], index),
                    (RUST.record_at)(&*pair.arrays[1], index),
                ];
                assert_eq!(found[0].is_null(), found[1].is_null());
                if !found[0].is_null() {
                    let place = |i: usize| pair.records.iter().position(|pair| pair[i] == found[i]);
                    assert!(place(0).is_some() && place(0) == place(1));
                }
            }
        }
        let frees = [&C, &RUST].map(|functions| {
            let i = usize::from(std::ptr::eq(functions, &RUST));
            // SAFETY: as above.
            unsafe { (functions.free_array)(&mut *pair.arrays[i]) };
            printed()
        });
        assert_eq!(frees[0], frees[1]);
        let [c, rust] = lists(0);
        assert_eq!(c, rust);
    }
    debug(0, 0, 16.0);
    expect(&texts, &["no such record ADDRESS", "is already free!"]);
}

/// The commands, the settings, and how much memory the computer has.
#[test]
fn commands_match() {
    let _guard = lock();
    start(MODES[MODES.len() - 1]);
    // Around the size that one of the commands asks for.
    for size in [5000, 5119, 5120, 5121] {
        // SAFETY: the pools exist.
        unsafe {
            c__Mem_Alloc(c_zonemempool, null_mut(), size, 16, c"a.c".as_ptr(), 1);
            _Mem_Alloc(zonemempool, null_mut(), size, 16, c"a.c".as_ptr(), 1);
        }
    }
    let mut results = Vec::new();
    for version in 0..2 {
        let mut out = String::new();
        // SAFETY: the versions have started, and commands get strings.
        unsafe {
            if version == 0 {
                c_Memory_Init_Commands();
            } else {
                Memory_Init_Commands();
            }
            out += &printed();
            let settings = if version == 0 {
                [c_sys_memsize_physical.value, c_sys_memsize_virtual.value]
            } else {
                [sys_memsize_physical.value(), sys_memsize_virtual.value()]
            };
            assert!(settings[0] > 100.0 && settings[1] >= settings[0]);
            _ = writeln!(out, "{settings:?}");
            let known = [c"memlist", c"memstats"].map(|name| oracle_known_command(name.as_ptr()));
            for (command, words) in [
                (0, &[c"memlist"][..]),
                (0, &[c"memlist", c"0"]),
                (0, &[c"memlist", c"-1"]),
                (0, &[c"memlist", c"5x"]),
                (0, &[c"memlist", c"all"]),
                (0, &[c"memlist", c"1", c"2"]),
                (1, &[c"memstats"]),
                (1, &[c"memstats", c"x"]),
            ] {
                let words: Vec<_> = words.iter().map(|word| word.as_ptr()).collect();
                let count = words.len() as c_int;
                assert!(!oracle_try_command(known[command], count, words.as_ptr()));
                out += &printed();
            }
        }
        results.push(out);
    }
    // C doesn't have these.
    let is_new = |line: &&str| {
        let mut new = [
            "report", "top", "frame", "check", "mark", "leaks", "notices",
        ]
        .iter();
        line.starts_with("Memory diagnostics: ")
            || new.any(|name| line.starts_with(&format!("command mem{name} for 3: ")))
    };
    let new = results[1].split_inclusive('\n').filter(is_new).count();
    assert_eq!(new, 4 * (1 + usize::from(MODES.len() > 1)));
    let old = results[1]
        .split_inclusive('\n')
        .filter(|line| !is_new(line));
    results[1] = old.collect();
    assert_eq!(results[0], results[1]);
    expect(
        &results[0],
        &["unrecognized options", "2 memory pools, totalling"],
    );
    // SAFETY: nothing changes them now.
    unsafe {
        assert!(!c_mem_bigendian && !mem_bigendian);
        for (c, rust) in [
            (&raw mut c_developer_memory, &developer_memory),
            (&raw mut c_developer_memorydebug, &developer_memorydebug),
            (
                &raw mut c_developer_memoryreportlargerthanmb,
                &developer_memoryreportlargerthanmb,
            ),
            (&raw mut c_sys_memsize_physical, &sys_memsize_physical),
            (&raw mut c_sys_memsize_virtual, &sys_memsize_virtual),
        ] {
            assert!(oracle_same_setting(c.cast(), (&raw const *rust).cast()));
        }
    }
}

/// Several threads use the same pool.
#[test]
fn threads_wait_for_each_other() {
    let _guard = lock();
    for &mode in MODES {
        use_threads(mode);
    }
}

fn use_threads(mode: usize) {
    start(mode);
    // SAFETY: nothing uses the pools yet. This makes the lock.
    unsafe { Memory_Init() };
    std::thread::scope(|scope| {
        for number in 0..4_u8 {
            scope.spawn(move || {
                let mut rng = Rng(number.into());
                let mut blocks = Vec::new();
                for i in 0..20_000 {
                    let file = c"thread.c".as_ptr();
                    // SAFETY: the pool exists, and each block belongs to this thread.
                    unsafe {
                        if blocks.len() > 100 || !blocks.is_empty() && rng.below(2) == 0 {
                            let (data, size) = blocks.swap_remove(rng.below(blocks.len()));
                            assert!(bytes(data, size).iter().all(|&byte| byte == number));
                            _Mem_Free(data, file, i);
                        } else {
                            let size = 1 + rng.below(500);
                            let data = _Mem_Alloc(zonemempool, null_mut(), size, 16, file, i);
                            data.cast::<u8>().write_bytes(number, size);
                            blocks.push((data, size));
                        }
                        if i % 1000 == 0 {
                            _Mem_CheckSentinelsGlobal(file, i);
                            assert!(Mem_TotalAllocated() > 0);
                        }
                    }
                }
                for (data, _) in blocks {
                    // SAFETY: as above.
                    unsafe { _Mem_Free(data, c"thread.c".as_ptr(), 1) };
                }
            });
        }
        // Others make and free pools, or print everything.
        scope.spawn(|| {
            for i in 0..3000 {
                let (name, file) = (c"short".as_ptr(), c"pool.c".as_ptr());
                // SAFETY: the pool belongs to this thread.
                unsafe {
                    let mut pool = _Mem_AllocPool(name, 1, null_mut(), file, i);
                    for size in 1..20 {
                        _Mem_Alloc(pool, null_mut(), size, 16, file, i);
                    }
                    _Mem_FreePool(&raw mut pool, file, i);
                }
            }
        });
        scope.spawn(|| {
            for _ in 0..200 {
                Mem_PrintList(0);
                Mem_PrintStats();
                assert!(printed().contains(" Zone ("));
            }
        });
    });
    // SAFETY: the other threads have ended.
    unsafe {
        Mem_PrintStats();
        assert!(printed().starts_with("2 memory pools, totalling 0 bytes"));
        assert_eq!(Mem_TotalAllocated(), 2 * 216);
        Memory_Shutdown();
    }
}

#[test]
fn layout_matches() {
    use std::mem::offset_of;
    let mut expected = [0; 40];
    // SAFETY: there is space for all of them.
    let count = unsafe { oracle_memory_layout(expected.as_mut_ptr()) };
    let mut layout = Vec::from(memory_layout());
    layout.extend([
        size_of::<Array>(),
        offset_of!(Array, piece),
        offset_of!(Array, pieces),
        size_of::<Records>(),
        offset_of!(Records, used_count),
    ]);
    layout.extend([128, 1, 1 << 6, 16]);
    assert_eq!(layout, expected[..count]);
}
