//! The functions of `prvm_edict.c` for the texts of QuakeC programs against their Rust
//! replacement.

use std::ffi::{CStr, c_char, c_int};
use std::fmt::Write as _;
use std::mem::offset_of;
use std::ptr::null_mut;
use std::slice::from_raw_parts;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::program::Program;
use dp_ffi::prvm_edict_strings::*;
use dp_oracle::prvm_edict_strings::*;
use dp_oracle::{Rng, console};

/// The programs and settings are the same for all threads, so only one test runs at a time.
fn lock() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `PRVM_KNOWNSTRINGBASE`
const KNOWN: c_int = 0x4000_0000;
/// The flag for texts of the engine.
const ENGINE: u8 = 1;
/// Texts must be shorter.
const LONGEST: usize = 16384;

/// The texts of the program itself.
const OWN: &[u8] = b"\0first\0second text\0\0last\0";

#[derive(Clone, Copy)]
struct Functions {
    get: unsafe extern "C" fn(*mut Program, c_int) -> *const c_char,
    change: unsafe extern "C" fn(*mut Program, c_int, *const c_char) -> *const c_char,
    engine: unsafe extern "C" fn(*mut Program, *const c_char) -> c_int,
    temporary: unsafe extern "C" fn(*mut Program, *const c_char, usize) -> c_int,
    allocate: unsafe extern "C" fn(*mut Program, usize, *mut *mut c_char) -> c_int,
    free: unsafe extern "C" fn(*mut Program, c_int),
}

static C: Functions = Functions {
    get: c_PRVM_GetString,
    change: c_PRVM_ChangeEngineString,
    engine: c_PRVM_SetEngineString,
    temporary: c_PRVM_SetTempString,
    allocate: c_PRVM_AllocString,
    free: c_PRVM_FreeString,
};

static RUST: Functions = Functions {
    get: PRVM_GetString,
    change: PRVM_ChangeEngineString,
    engine: PRVM_SetEngineString,
    temporary: PRVM_SetTempString,
    allocate: PRVM_AllocString,
    free: PRVM_FreeString,
};

#[derive(Clone, Debug)]
enum Action {
    Get(c_int),
    /// The number, and which text of the engine.
    Change(c_int, usize),
    Engine(usize),
    /// A text that is at this place of the program's own ones, or none.
    EngineOwn(Option<usize>),
    /// A text that is at this place of the buffer for temporary ones.
    EngineTemporary(usize),
    Temporary(Option<Vec<u8>>),
    /// A text that is temporary already, as its place and length.
    Again(usize, usize),
    /// How much of the buffer is used after a function of the program.
    Return(c_int),
    /// The length, and whether the caller wants to know where it is.
    Allocate(usize, bool),
    Free(c_int),
    /// How deep the calls of the program are, and the statement.
    Place(c_int, c_int),
    /// Whether wrong numbers are printed, and messages for developers.
    Settings(bool, bool),
}

struct Step {
    functions: Functions,
    program: *mut Program,
    texts: *const Vec<u8>,
    action: Action,
    result: String,
}

static mut STEP: *mut Step = null_mut();

extern "C" fn perform() {
    // SAFETY: the holder of the lock has set it. Nothing here has to be freed if this leaves with
    // an error.
    unsafe {
        let step = &mut *STEP;
        let (f, p) = (step.functions, step.program);
        let text = |number: usize| (*step.texts.add(number)).as_ptr().cast::<c_char>();
        let own = |place: usize| (*p).strings.cast_const().wrapping_add(place);
        let number = match &step.action {
            Action::Get(number) => {
                let text = (f.get)(p, *number);
                step.result = format!("{:?}", CStr::from_ptr(text));
                return;
            }
            Action::Change(number, new) => {
                let old = (f.change)(p, *number, text(*new));
                let is_old = |&number: &usize| text(number) == old;
                step.result = format!("{:?}", (0..TEXTS).find(is_old));
                return;
            }
            Action::Engine(number) => (f.engine)(p, text(*number)),
            Action::EngineOwn(None) => (f.engine)(p, null_mut()),
            Action::EngineOwn(Some(place)) => (f.engine)(p, own(*place)),
            Action::EngineTemporary(place) => {
                let start = (*p).temporary_strings.data.cast_const();
                (f.engine)(p, start.wrapping_add(*place).cast())
            }
            Action::Temporary(None) => (f.temporary)(p, null_mut(), 3),
            Action::Temporary(Some(text)) => (f.temporary)(p, text.as_ptr().cast(), text.len() - 1),
            Action::Again(place, length) => {
                let start = (*p).temporary_strings.data.cast_const();
                (f.temporary)(p, start.add(*place).cast(), *length)
            }
            Action::Return(used) => {
                (*p).temporary_strings.size = *used;
                0
            }
            Action::Allocate(length, false) => (f.allocate)(p, *length, null_mut()),
            Action::Allocate(length, true) => {
                let mut place = std::ptr::dangling_mut::<c_char>();
                let number = (f.allocate)(p, *length, &mut place);
                if place.is_null() {
                    step.result = "nowhere".into();
                } else {
                    let space = from_raw_parts(place.cast::<u8>(), *length);
                    assert!(space.iter().all(|&byte| byte == 0));
                    place.write(b'a' as c_char + (*length % 26) as c_char);
                    if *length == 1 {
                        place.write(0);
                    }
                }
                number
            }
            Action::Free(number) => {
                (f.free)(p, *number);
                0
            }
            Action::Place(depth, statement) => {
                ((*p).depth, (*p).statement) = (*depth, *statement);
                0
            }
            Action::Settings(debug, insane) => {
                oracle_text_settings(*debug, *insane);
                0
            }
        };
        write!(step.result, " {number}").unwrap();
    }
}

/// How many texts the engine has.
const TEXTS: usize = 400;

/// A number that depends on all bytes.
fn hash(bytes: &[u8]) -> u64 {
    let step = |hash: u64, &byte: &u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, step)
}

/// One version, with its program.
struct Side {
    functions: Functions,
    program: *mut Program,
}

impl Side {
    fn new(functions: Functions, number: c_int, tests_leaks: bool) -> Self {
        // SAFETY: only the holder of the lock uses the programs. `OWN` is only read.
        let program = unsafe {
            let program = oracle_fresh_program(number);
            (*program).name = c"game".as_ptr();
            (*program).strings = OWN.as_ptr().cast_mut().cast();
            (*program).strings_size = OWN.len() as c_int;
            (*program).pool = oracle_pool();
            (*program).tests_leaks = tests_leaks;
            (*program).error = Host_Error;
            program
        };
        Self { functions, program }
    }

    /// Does something, and tells everything about it.
    fn run(&self, texts: &[Vec<u8>], action: &Action, everything: bool) -> String {
        // SAFETY: only the holder of the lock uses the programs, and all lists have the size that
        // the program knows.
        unsafe {
            let allocated = oracle_allocations();
            let mut step = Step {
                functions: self.functions,
                program: self.program,
                texts: texts.as_ptr(),
                action: action.clone(),
                result: String::new(),
            };
            STEP = &mut step;
            let failed = oracle_catch_call(perform);
            let mut out = step.result;
            if failed {
                write!(out, "error {:?}", CStr::from_ptr(oracle_error())).unwrap();
            }
            let p = &*self.program;
            let buffer = &p.temporary_strings;
            let state = [
                oracle_allocations() - allocated,
                p.known_capacity,
                p.known_count,
                p.first_free,
                buffer.capacity,
                buffer.size,
            ];
            write!(out, " {state:?} {}", String::from_utf8_lossy(&console())).unwrap();
            if !buffer.data.is_null() && everything {
                let bytes = from_raw_parts(buffer.data, buffer.capacity as usize);
                write!(out, " {:x}", hash(bytes)).unwrap();
            }
            for i in (0..p.known_count as usize).filter(|_| everything) {
                let text = *p.known_strings.add(i);
                write!(out, "\n{} ", *p.known_flags.add(i)).unwrap();
                if text.is_null() {
                    out += "-";
                } else {
                    write!(out, "{:?}", CStr::from_ptr(text)).unwrap();
                }
                if p.tests_leaks && !text.is_null() && !(*p.known_origins.add(i)).is_null() {
                    let origin = CStr::from_ptr(*p.known_origins.add(i));
                    write!(out, " {origin:?}").unwrap();
                }
            }
            out
        }
    }

    /// Whether this is a text of the engine.
    fn is_engine(&self, number: c_int) -> bool {
        // SAFETY: the list has this size.
        unsafe {
            let place = number.wrapping_sub(KNOWN);
            let is_known = number >= KNOWN && place < (*self.program).known_count;
            is_known && *(*self.program).known_flags.add(place as usize) & ENGINE != 0
        }
    }
}

struct Pair {
    c: Side,
    rust: Side,
    texts: Vec<Vec<u8>>,
    outputs: String,
}

impl Pair {
    fn new(tests_leaks: bool) -> Self {
        let mut texts: Vec<_> = (0..TEXTS)
            .map(|i| format!("engine {i}\0").into_bytes())
            .collect();
        texts[3] = vec![0];
        // SAFETY: only the holder of the lock changes them.
        unsafe { oracle_text_settings(false, false) };
        console();
        Self {
            c: Side::new(C, 0, tests_leaks),
            rust: Side::new(RUST, 1, tests_leaks),
            texts,
            outputs: String::new(),
        }
    }

    fn run(&mut self, action: Action) {
        self.compare(action, true);
    }

    fn compare(&mut self, action: Action, everything: bool) {
        // The tests of the lists are only about texts of programs here, and about numbers.
        if matches!(action, Action::Free(number) if self.c.is_engine(number))
            || matches!(action, Action::Change(number, _) if number < c_int::MIN + KNOWN)
        {
            return;
        }
        let c = self.c.run(&self.texts, &action, everything);
        let rust = self.rust.run(&self.texts, &action, everything);
        assert!(c == rust, "{action:?}\nC:\n{c}\nRust:\n{rust}");
        self.outputs += c.split('\n').next().unwrap();
        self.outputs += "\n";
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        for side in [&self.c, &self.rust] {
            // SAFETY: nothing uses the program after this.
            unsafe {
                let p = &*side.program;
                for i in 0..p.known_count {
                    if *p.known_flags.add(i as usize) & ENGINE == 0
                        && !(*p.known_strings.add(i as usize)).is_null()
                    {
                        (side.functions.free)(side.program, KNOWN + i);
                    }
                }
            }
        }
    }
}

#[test]
fn layouts_match() {
    let rust = [
        offset_of!(Program, known_capacity),
        offset_of!(Program, known_count),
        offset_of!(Program, first_free),
        offset_of!(Program, known_strings),
        offset_of!(Program, known_flags),
        offset_of!(Program, known_origins),
        offset_of!(Program, string_buffers),
        offset_of!(Program, temporary_strings),
        offset_of!(Program, tests_leaks),
        offset_of!(Program, pool),
        KNOWN as usize,
        ENGINE as usize,
        2,
        4,
        LONGEST,
    ];
    let mut c = [0; 20];
    // SAFETY: there is enough space.
    let count = unsafe { oracle_text_layout(c.as_mut_ptr()) };
    assert_eq!(rust, c[..count]);
}

fn number(rng: &mut Rng, pair: &Pair) -> c_int {
    // SAFETY: only the holder of the lock uses it.
    let p = unsafe { &*pair.c.program };
    let own = OWN.len() as c_int;
    let buffer = &p.temporary_strings;
    match rng.below(12) {
        0 => rng.below(OWN.len()) as c_int,
        1 | 2 => own + rng.below(buffer.size as usize + 1) as c_int,
        3 => own + rng.below(buffer.capacity as usize + 3) as c_int,
        4 => {
            let end = own + buffer.capacity;
            let special = [-1, 0, own - 1, own, c_int::MIN, c_int::MAX, end, end + 1];
            special[rng.below(8)]
        }
        5 => KNOWN + p.known_count + rng.below(3) as c_int - 1,
        6 => rng.bits() as c_int,
        _ => KNOWN + rng.below(p.known_count as usize + 1) as c_int,
    }
}

fn some_text(rng: &mut Rng, length: usize) -> Vec<u8> {
    let mut text: Vec<u8> = (0..length).map(|_| b' ' + rng.below(90) as u8).collect();
    text.push(0);
    text
}

fn action(rng: &mut Rng, pair: &Pair) -> Action {
    // SAFETY: only the holder of the lock uses it.
    let p = unsafe { &*pair.c.program };
    let used = p.temporary_strings.size as usize;
    let space = p.temporary_strings.capacity as usize;
    match rng.below(24) {
        0..=4 => Action::Get(number(rng, pair)),
        5 => Action::Change(number(rng, pair), rng.below(TEXTS)),
        6..=8 => Action::Engine(rng.below(TEXTS)),
        9 => Action::EngineOwn([None, Some(0), Some(7), Some(OWN.len())][rng.below(4)]),
        10 if space > 0 => {
            let end = [used, space][rng.below(2)].max(1);
            Action::EngineTemporary(rng.below(end))
        }
        11..=13 => {
            let length = [0, 1, 20, 300, LONGEST - 1][rng.below(5)];
            Action::Temporary(Some(some_text(rng, length)))
        }
        14 if used > 400 => {
            // The buffer stays where it is.
            let place = rng.below(used - 300);
            let length = rng.below(300);
            if used + length < space {
                Action::Again(place, length)
            } else {
                Action::Return(0)
            }
        }
        15 => Action::Return(rng.below(used + 1) as c_int),
        16..=18 => {
            let length = [0, 1, 2, 30, 1000][rng.below(5)];
            Action::Allocate(length, rng.below(4) > 0)
        }
        19..=21 => Action::Free(number(rng, pair)),
        22 => Action::Place(rng.below(3) as c_int, rng.below(1000) as c_int),
        _ => Action::Settings(rng.below(3) > 0, rng.below(3) == 0),
    }
}

/// How often one of the texts must be there, so that the test is worth something.
fn expect(counts: &[(&str, usize)], outputs: &str) {
    for &(text, count) in counts {
        let found = outputs.matches(text).count();
        assert!(found >= count, "{text:?} only {found} times");
    }
}

#[test]
fn random_programs_match() {
    let _guard = lock();
    let mut outputs = String::new();
    for seed in 0..4000 {
        let mut rng = Rng(seed);
        let mut pair = Pair::new(rng.below(2) == 0);
        for step in 0..100 {
            let action = action(&mut rng, &pair);
            // Everything takes long, because it calculates a sum of the whole buffer.
            pair.compare(action, step % 10 == 9);
        }
        outputs += &pair.outputs;
    }
    expect(
        &[
            ("Invalid string offset", 20),
            ("Invalid temp-string offset", 100),
            ("Invalid constant-string offset", 20),
            ("Invalid zone-string offset (", 300),
            ("has been freed", 50),
            ("is out of bounds", 500),
            ("is not an engine string", 100),
            ("in prog->strings area", 500),
            ("new engine string", 100),
            ("cursize 0, new tempstring size", 20),
            ("enlarging tempstrings buffer (0KB -> 64KB)", 500),
            ("enlarging tempstrings buffer (64KB -> 128KB)", 50),
            ("attempt to free a NULL string", 20),
            ("attempt to free a constant string", 100),
            ("already freed string", 50),
            ("invalid string offset", 200),
            ("nowhere", 500),
        ],
        &outputs,
    );
}

/// More texts than the first lists have space for, and free places between them.
#[test]
fn many_texts_match() {
    let _guard = lock();
    for tests_leaks in [false, true] {
        let mut rng = Rng(tests_leaks.into());
        let mut pair = Pair::new(tests_leaks);
        for i in 0..1200 {
            pair.compare(Action::Place(1, i), false);
            let action = match rng.below(5) {
                0 => Action::Engine(rng.below(TEXTS)),
                1 => Action::Free(KNOWN + rng.below(i as usize + 1) as c_int),
                _ => Action::Allocate(1 + rng.below(40), true),
            };
            pair.compare(action, i % 50 == 0 || [128, 129, 256, 257].contains(&i));
        }
        pair.run(Action::Get(KNOWN + 1));
        // SAFETY: only the holder of the lock uses it.
        assert!(unsafe { (*pair.rust.program).known_capacity } > 256);
        assert!(
            !tests_leaks
                || pair
                    .c
                    .run(&pair.texts, &Action::Get(0), true)
                    .contains("from 9")
        );
    }
}

/// The search for texts that aren't used anymore marks them, and reading one saves it.
#[test]
fn flags_match() {
    let _guard = lock();
    let mut pair = Pair::new(false);
    pair.run(Action::Engine(1));
    pair.run(Action::Engine(2));
    let mark = |pair: &Pair, place: usize, flags: u8| {
        for side in [&pair.c, &pair.rust] {
            // SAFETY: there are two texts.
            unsafe { *(*side.program).known_flags.add(place) = flags };
        }
    };
    for flags in 0..8 {
        for place in 0..2 {
            mark(&pair, place, flags);
            pair.run(Action::Get(KNOWN + place as c_int));
            pair.run(Action::Change(KNOWN + place as c_int, 1 + place));
        }
    }
    // Without flags it can't be freed.
    mark(&pair, 0, 0);
    pair.run(Action::Free(KNOWN));
    mark(&pair, 0, ENGINE);
    assert!(pair.outputs.contains("owned by the engine"));
}

/// Texts that are too long, and more of them than a program may have.
#[test]
fn long_texts_match() {
    let _guard = lock();
    let mut pair = Pair::new(false);
    pair.run(Action::Temporary(None));
    for length in [LONGEST - 2, LONGEST - 1, LONGEST, LONGEST + 1] {
        pair.run(Action::Temporary(Some(some_text(&mut Rng(1), length))));
    }
    assert!(pair.outputs.contains(" 0 [0, 0, 0, 0, 65536"));
    // It is exactly full at some point.
    pair.run(Action::Return(65536 - 10));
    pair.run(Action::Temporary(Some(some_text(&mut Rng(2), 9))));
    pair.run(Action::Get(OWN.len() as c_int + 65536));
    pair.run(Action::Temporary(Some(some_text(&mut Rng(3), 0))));
    pair.run(Action::Get(OWN.len() as c_int + 65536));
    let text = some_text(&mut Rng(4), LONGEST - 1);
    for _ in 0..(1 << 28) / LONGEST {
        pair.compare(Action::Temporary(Some(text.clone())), false);
    }
    expect(&[("ran out of tempstring memory", 1)], &pair.outputs);
}
