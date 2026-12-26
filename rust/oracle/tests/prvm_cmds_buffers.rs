//! The functions of `prvm_cmds.c` for lists of texts, which QuakeC calls string buffers, against
//! their Rust replacement.

use std::ffi::{CStr, c_char, c_int, c_uint};
use std::fmt::Write as _;
use std::ptr::{null, null_mut};
use std::slice::from_raw_parts;
use std::sync::{Mutex, MutexGuard, PoisonError};

use dp_ffi::program::{ARGUMENT, Program, RETURN};
use dp_ffi::prvm_cmds_buffers::*;
use dp_ffi::text_list::TextList;
use dp_oracle::prvm_cmds_buffers::*;
use dp_oracle::prvm_edict_strings::{
    c_PRVM_GetString, oracle_allocations, oracle_catch_call, oracle_error, oracle_fresh_program,
    oracle_text_settings,
};
use dp_oracle::{Rng, console};

/// The programs are the same for all threads, so only one test runs at a time.
fn lock() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

type Builtin = unsafe extern "C" fn(*mut Program);
type Find = unsafe extern "C" fn(*mut Program, c_int, c_uint, *const c_char) -> *mut TextList;
type Set = unsafe extern "C" fn(*mut Program, *mut TextList, c_int, *const c_char);

/// The names of the functions that programs call, with both versions.
macro_rules! builtins {
    ($($name:ident $c:ident),* $(,)?) => {
        #[allow(non_camel_case_types)]
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Name { $($name),* }

        const BUILTINS: &[(Name, [Builtin; 2])] = &[$((Name::$name, [$c, $name])),*];
    };
}
builtins! {
    VM_buf_copy c_VM_buf_copy,
    VM_buf_create c_VM_buf_create,
    VM_buf_cvarlist c_VM_buf_cvarlist,
    VM_buf_del c_VM_buf_del,
    VM_buf_getsize c_VM_buf_getsize,
    VM_buf_implode c_VM_buf_implode,
    VM_buf_loadfile c_VM_buf_loadfile,
    VM_buf_sort c_VM_buf_sort,
    VM_buf_writefile c_VM_buf_writefile,
    VM_bufstr_add c_VM_bufstr_add,
    VM_bufstr_find c_VM_bufstr_find,
    VM_bufstr_free c_VM_bufstr_free,
    VM_bufstr_get c_VM_bufstr_get,
    VM_bufstr_set c_VM_bufstr_set,
    VM_matchpattern c_VM_matchpattern,
}

/// `VM_TEMPSTRING_MAXSIZE`
const LONGEST: usize = 16384;

/// What an argument is.
#[derive(Clone, Copy, Debug)]
enum Value {
    Number(f32),
    /// One of the texts of the program.
    Text(usize),
}
use Value::{Number, Text};

/// Something that both versions do.
#[derive(Clone, Debug)]
enum Action {
    Call(Name, Vec<Value>),
    /// The functions for the engine. The first number is that of the list.
    Find(c_int, c_uint),
    Set(c_int, c_int, Option<usize>),
    Del(c_int),
    Flush,
    /// Whether the program tests for leaks.
    Leaks(bool),
}

static mut CALL: (Option<Builtin>, *mut Program) = (None, null_mut());

extern "C" fn perform() {
    // SAFETY: the holder of the lock has set it to a prepared program.
    unsafe {
        let (function, program) = CALL;
        function.unwrap()(program);
    }
}

struct Side {
    /// 0 for C, 1 for Rust.
    version: usize,
    program: *mut Program,
    globals: Box<[f32; 40]>,
}

struct Pair {
    sides: [Side; 2],
    /// All texts of the program, and where each starts.
    texts: Vec<u8>,
    places: Vec<usize>,
}

impl Pair {
    fn new(texts: &[&[u8]]) -> Self {
        let mut all = vec![0];
        let mut places = Vec::new();
        for text in texts {
            places.push(all.len());
            all.extend(*text);
            all.push(0);
        }
        let sides = [0, 1].map(|version| {
            let mut globals = Box::new([0.0; 40]);
            // SAFETY: only the holder of the lock uses the programs. The texts are only read, and
            // stay as long as this.
            let program = unsafe {
                let program = oracle_fresh_program(version as c_int);
                oracle_start_lists(program, globals.as_mut_ptr());
                (*program).name = c"game".as_ptr();
                (*program).strings = all.as_mut_ptr().cast();
                (*program).strings_size = all.len() as c_int;
                program
            };
            Side {
                version,
                program,
                globals,
            }
        });
        console();
        Self {
            sides,
            texts: all,
            places,
        }
    }

    fn list(side: &Side, number: c_int) -> *mut TextList {
        // SAFETY: only the holder of the lock uses the program. This doesn't create any.
        unsafe {
            let mut lists = dp_ffi::text_list::TextLists::new(side.program);
            let list = lists.get(number as usize);
            list.map_or(null_mut(), std::ptr::from_mut)
        }
    }

    fn act(&mut self, version: usize, action: &Action) -> String {
        let text = |number: usize| self.texts[self.places[number]..].as_ptr().cast::<c_char>();
        let side = &mut self.sides[version];
        let program = side.program;
        let is_c = side.version == 0;
        let mut out = String::new();
        // SAFETY: only the holder of the lock uses the program, which is prepared.
        unsafe {
            let allocated = oracle_allocations();
            match action {
                Action::Call(name, values) => {
                    side.globals[RETURN] = 77.0;
                    for (i, value) in values.iter().enumerate() {
                        side.globals[ARGUMENT + i * 3] = match *value {
                            Number(x) => x,
                            Text(i) => f32::from_bits(self.places[i] as u32),
                        };
                    }
                    (*program).argument_count = values.len() as c_int;
                    let (_, functions) = BUILTINS.iter().find(|x| x.0 == *name).unwrap();
                    CALL = (Some(functions[version]), program);
                    if oracle_catch_call(perform) {
                        write!(out, "error {:?} ", CStr::from_ptr(oracle_error())).unwrap();
                    }
                    let result = side.globals[RETURN];
                    write!(out, "{result} {:x} ", result.to_bits()).unwrap();
                    if matches!(name, Name::VM_buf_implode | Name::VM_bufstr_get) {
                        let text = c_PRVM_GetString(program, result.to_bits() as c_int);
                        write!(out, "{:?} ", CStr::from_ptr(text)).unwrap();
                    }
                }
                &Action::Find(number, flags) => {
                    let find: Find = if is_c {
                        c_BufStr_FindCreateReplace
                    } else {
                        BufStr_FindCreateReplace
                    };
                    let list = find(program, number, flags, c"string".as_ptr());
                    write!(
                        out,
                        "{}",
                        !list.is_null() && list == Self::list(side, number)
                    )
                    .unwrap();
                }
                &Action::Set(number, place, new) => {
                    let set: Set = if is_c { c_BufStr_Set } else { BufStr_Set };
                    let new = new.map_or(null(), text);
                    set(program, Self::list(side, number), place, new);
                }
                &Action::Del(number) => {
                    let list = Self::list(side, number);
                    if is_c {
                        c_BufStr_Del(program, list)
                    } else {
                        BufStr_Del(program, list)
                    }
                }
                Action::Flush => {
                    if is_c {
                        c_BufStr_Flush(program)
                    } else {
                        BufStr_Flush(program)
                    }
                }
                &Action::Leaks(on) => {
                    (*program).depth = on.into();
                    (*program).statement = 5;
                }
            }
            (*program).temporary_strings.size = 0;
            oracle_print_lists(program);
            let mut size = 0;
            let written = oracle_written(&mut size);
            if size > 0 {
                let written = String::from_utf8_lossy(from_raw_parts(written, size));
                write!(out, "wrote {written:?} ").unwrap();
            }
            // Temporary texts and arrays of lists stay the same after the first time.
            write!(out, "blocks {} ", oracle_allocations() - allocated).unwrap();
        }
        // The line of a message is different, and the C functions have other names here.
        let printed = String::from_utf8_lossy(&console()).replace("^3c_VM", "^3VM");
        for (i, part) in printed.split(": src string").enumerate() {
            if i > 0 {
                out += ": src string";
            }
            let is_line = |x: char| x.is_ascii_digit();
            let cut = printed.matches(": src string").count() > i;
            out += if cut {
                part.trim_end_matches(is_line)
            } else {
                part
            };
        }
        out
    }

    /// Does the same with both, and returns what happened.
    fn run(&mut self, action: &Action) -> String {
        let c = self.act(0, action);
        let rust = self.act(1, action);
        if c != rust {
            // Texts can be long, so only what is around the first difference.
            let start = c
                .bytes()
                .zip(rust.bytes())
                .take_while(|(a, b)| a == b)
                .count();
            let near = |x: &str| {
                let part = &x.as_bytes()[start.saturating_sub(300)..x.len().min(start + 300)];
                String::from_utf8_lossy(part).into_owned()
            };
            panic!("{action:?}\nC:\n{}\nRust:\n{}", near(&c), near(&rust));
        }
        c
    }

    fn call(&mut self, name: Name, values: &[Value]) -> String {
        self.run(&Action::Call(name, values.to_vec()))
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        for side in &mut self.sides {
            // SAFETY: only the holder of the lock uses the programs. What they point to goes away.
            unsafe {
                (*side.program).globals = null_mut();
                (*side.program).strings = null_mut();
                (*side.program).strings_size = 0;
            }
        }
    }
}

/// How often one of the texts must be there, so that the test is worth something.
fn expect(counts: &[(&str, usize)], outputs: &str) {
    for &(text, count) in counts {
        let found = outputs.matches(text).count();
        assert!(found >= count, "{text:?} only {found} times");
    }
}

const FEW: [&[u8]; 40] = [
    b"string",
    b"",
    b"a",
    b"ab",
    b"abc",
    b"abd",
    b"b",
    b"ba",
    b"bab",
    b"B",
    b"cl_fov",
    b"cl_*",
    b"*_fov",
    b"*",
    b"?",
    b"a?c",
    b"*b*",
    b"cl_",
    b"sv_",
    b"r_*",
    b"\xff\x80",
    b"\x80",
    b"a b",
    b"abab",
    b"*ab",
    b"abcabc",
    b"lines",
    b"none",
    b"end",
    b"float",
    b"a*",
    b"??",
    b"*a*b",
    b"fov",
    b"l",
    b"abcdefghijklmnopqrstuvwxyz0123456789",
    b"data/x",
    b", ",
    b"_",
    b"a_b_c",
];

/// The files that both versions can load.
const FILES: [(&CStr, &[u8]); 4] = [
    (c"data/lines", b"one\ntwo\r\nthree\rfour\n\n\nsix"),
    (c"end", b"ends\r"),
    (c"data/l", b"a\0b\n\r\n"),
    (c"data/fov", b""),
];

fn with_files<R>(run: impl FnOnce() -> R) -> R {
    // SAFETY: the files are constants.
    let set = |used: bool| unsafe {
        for (name, data) in FILES {
            let data = if used {
                (data.as_ptr(), data.len())
            } else {
                (null(), 0)
            };
            oracle_set_file(name.as_ptr(), data.0, data.1);
        }
    };
    set(true);
    let result = run();
    set(false);
    result
}

fn number(rng: &mut Rng) -> f32 {
    let odd = [-1.0, -0.5, 0.5, 1.9, 300.0, 1e6, 999_999.0, 2e9, -2e9];
    match rng.below(30) {
        0 => odd[rng.below(9)],
        1..=5 => rng.below(130) as f32,
        _ => rng.below(6) as f32,
    }
}

fn action(rng: &mut Rng, lists: usize) -> Action {
    let list = |rng: &mut Rng| match rng.below(15) {
        0 => Number(number(rng)),
        _ => Number(rng.below(lists) as f32),
    };
    let text = |rng: &mut Rng| Text(rng.below(FEW.len()));
    let engine_list = |rng: &mut Rng| rng.below(lists + 2) as c_int - 1;
    match rng.below(100) {
        0..=2 => Action::Find(engine_list(rng), rng.below(2) as c_uint),
        3..=7 => {
            let place = rng.below(140) as c_int - 1;
            let text = (rng.below(3) > 0).then(|| rng.below(FEW.len()));
            Action::Set(engine_list(rng), place, text)
        }
        8 => Action::Del(engine_list(rng)),
        9 if rng.below(8) == 0 => Action::Flush,
        9 => Action::Leaks(rng.below(3) == 0),
        _ => {
            let (name, _) = BUILTINS[rng.below(BUILTINS.len())];
            let mut values = match name {
                Name::VM_buf_create => {
                    let format = Text(if rng.below(9) > 0 { 0 } else { 2 });
                    let mut values = vec![format, Number(number(rng))];
                    values.truncate(rng.below(3));
                    values
                }
                Name::VM_buf_del if rng.below(3) > 0 => return Action::Leaks(false),
                Name::VM_buf_del | Name::VM_buf_getsize => vec![list(rng)],
                Name::VM_buf_copy => vec![list(rng), list(rng)],
                Name::VM_buf_sort => {
                    let length = [0.0, 1.0, 2.0, -3.0][rng.below(4)];
                    vec![list(rng), Number(length), Number(rng.below(2) as f32 * 0.5)]
                }
                Name::VM_buf_implode => vec![list(rng), text(rng)],
                Name::VM_bufstr_get | Name::VM_bufstr_free => vec![list(rng), Number(number(rng))],
                Name::VM_bufstr_set => vec![list(rng), Number(number(rng)), text(rng)],
                Name::VM_bufstr_add => {
                    let new = if rng.below(9) > 0 {
                        text(rng)
                    } else {
                        Number(0.0)
                    };
                    vec![list(rng), new, Number(rng.below(2) as f32)]
                }
                Name::VM_buf_loadfile => {
                    let file = [26, 28, 34, 33, 27][rng.below(5)];
                    vec![Text(file), list(rng)]
                }
                Name::VM_buf_writefile => {
                    let file = if rng.below(9) > 0 { 1.0 } else { number(rng) };
                    let mut values = vec![Number(file), list(rng)];
                    let more = [number(rng), rng.below(6) as f32 - 1.0].map(Number);
                    values.extend(&more[..rng.below(3)]);
                    values
                }
                Name::VM_buf_cvarlist => {
                    let mut values = vec![list(rng), text(rng)];
                    values.extend((0..rng.below(2)).map(|_| text(rng)));
                    values
                }
                Name::VM_bufstr_find => {
                    let mut values = vec![list(rng), text(rng), Number(rng.below(7) as f32)];
                    values.truncate(3);
                    let more = [
                        Number(rng.below(9) as f32),
                        Number(1.0 + rng.below(3) as f32),
                    ];
                    values.extend(&more[..rng.below(3)]);
                    values
                }
                Name::VM_matchpattern => {
                    let what = [2, 3, 4, 10, 23, 25, 35, 39][rng.below(8)];
                    let mut values = vec![Text(what), text(rng), Number(rng.below(7) as f32)];
                    let places = [0.0, 1.0, 2.0, 3.7, 90.0, -0.5, 3e9, 4e9];
                    values.extend((0..rng.below(2)).map(|_| Number(places[rng.below(8)])));
                    values
                }
            };
            if rng.below(100) == 0 {
                // The program ends.
                values.clear();
                if name == Name::VM_buf_create {
                    values = vec![Text(0); 3];
                }
            }
            Action::Call(name, values)
        }
    }
}

#[test]
fn random_programs_match() {
    let _guard = lock();
    let mut outputs = String::new();
    with_files(|| {
        for seed in 0..3000 {
            let mut rng = Rng(seed);
            let mut pair = Pair::new(&FEW);
            // SAFETY: only the holder of the lock changes it.
            unsafe { oracle_set_checks(rng.below(2) as c_int) };
            for _ in 0..3 {
                pair.call(Name::VM_buf_create, &[]);
            }
            for _ in 0..80 {
                let output = pair.run(&action(&mut rng, 4));
                outputs += &output;
                outputs += "\n";
            }
            pair.run(&Action::Flush);
        }
        // SAFETY: as before. C forgets to close a file if there is no list for it.
        unsafe { oracle_set_checks(0) };
    });
    let texts = [
        ("error", 1000),
        ("wrong parameter count", 1000),
        ("invalid buffer", 5000),
        ("invalid match rule", 500),
        ("invalid string index", 100),
        ("source == destination", 300),
        ("tried to sort empty", 1000),
        ("can not add an empty string", 300),
        ("failed to open file", 300),
        ("no such file handle", 50),
        ("invalid file handle", 20),
        ("wrong start string index", 300),
        ("wrong strings count", 100),
        ("wrote", 1000),
        (", from 5", 500),
        ("flags 1", 1000),
        ("flags 128", 100),
        ("of 128", 10_000),
        ("of 256", 200),
        ("\"\u{fffd}\" 1", 100),
        ("cl_fov", 1000),
    ];
    expect(&texts, &outputs);
}

#[test]
fn searches_match() {
    let _guard = lock();
    let mut pair = Pair::new(&FEW);
    pair.call(Name::VM_buf_create, &[]);
    let list = Number(0.0);
    for i in 0..FEW.len() {
        pair.call(Name::VM_bufstr_add, &[list, Text(i), Number(1.0)]);
    }
    let mut found = 0;
    for pattern in 0..FEW.len() {
        for rule in 0..6 {
            let rule = Number(rule as f32);
            for text in (0..FEW.len()).filter(|&x| !FEW[x].is_empty()) {
                let start = Number(1.0);
                let output = pair.call(Name::VM_matchpattern, &[Text(text), Text(pattern), rule]);
                found += usize::from(output.starts_with("1 "));
                pair.call(
                    Name::VM_matchpattern,
                    &[Text(text), Text(pattern), rule, start],
                );
            }
            pair.call(Name::VM_matchpattern, &[Text(1), Text(pattern), rule]);
            for start in 0..FEW.len() {
                let values = [list, Text(pattern), rule, Number(start as f32), Number(1.0)];
                pair.call(Name::VM_bufstr_find, &values);
            }
        }
    }
    assert!((500..5000).contains(&found), "{found}");
    pair.run(&Action::Flush);
}

#[test]
fn sorted_lists_match() {
    let _guard = lock();
    for seed in 0..600 {
        let mut rng = Rng(seed);
        let texts: Vec<Vec<u8>> = (0..40)
            .map(|_| {
                let length = [0, 1, 2, 3, 6][rng.below(5)];
                (0..length).map(|_| b"ab\x7f\xf0"[rng.below(4)]).collect()
            })
            .collect();
        let texts: Vec<&[u8]> = texts.iter().map(Vec::as_slice).collect();
        let mut pair = Pair::new(&texts);
        pair.call(Name::VM_buf_create, &[]);
        let count = 1 + rng.below([5, 60, 300][seed as usize % 3]);
        for place in 0..count {
            if rng.below(5) > 0 {
                pair.run(&Action::Set(0, place as c_int, Some(rng.below(40))));
            }
        }
        for backward in [0.0, 1.0] {
            let length = Number([0.0, 1.0, 2.0, 5.0][rng.below(4)]);
            pair.call(Name::VM_buf_sort, &[Number(0.0), length, Number(backward)]);
        }
        pair.run(&Action::Flush);
    }
}

#[test]
fn long_texts_match() {
    let _guard = lock();
    let text = |length: usize, last: u8| {
        let mut text = vec![b'x'; length];
        *text.last_mut().unwrap() = last;
        text
    };
    let lengths = [
        100,
        5000,
        LONGEST - 2,
        LONGEST - 1,
        LONGEST,
        LONGEST + 50,
        40_000,
    ];
    let texts: Vec<_> = lengths
        .iter()
        .flat_map(|&x| [text(x, b'x'), text(x, b'y')])
        .collect();
    let texts: Vec<&[u8]> = texts
        .iter()
        .map(Vec::as_slice)
        .chain([&b", "[..], b""])
        .collect();
    let mut pair = Pair::new(&texts);
    let mut rng = Rng(5);
    let mut outputs = String::new();
    pair.call(Name::VM_buf_create, &[]);
    pair.call(Name::VM_buf_create, &[]);
    for _ in 0..400 {
        let some = |rng: &mut Rng| Text(rng.below(texts.len()));
        let list = Number(rng.below(2) as f32);
        let place = Number(rng.below(4) as f32);
        for (name, values) in [
            (Name::VM_bufstr_set, vec![list, place, some(&mut rng)]),
            (Name::VM_bufstr_get, vec![list, place]),
            (Name::VM_buf_implode, vec![list, some(&mut rng)]),
            (Name::VM_buf_implode, vec![list, Text(14)]),
            (Name::VM_bufstr_find, vec![list, some(&mut rng), place]),
            (
                Name::VM_matchpattern,
                vec![some(&mut rng), some(&mut rng), place],
            ),
        ] {
            outputs += &pair.call(name, &values);
        }
    }
    expect(&[("src string", 100)], &outputs);
    // The lines of files have the same limit.
    let mut file = texts[10].to_vec();
    file.extend(b"\nnext\n");
    file.extend(texts[4]);
    // SAFETY: the file stays until it is removed.
    unsafe {
        oracle_set_file(c"xx".as_ptr(), file.as_ptr(), file.len());
        let mut pair = Pair::new(&[b"xx"]);
        pair.call(Name::VM_buf_create, &[]);
        let output = pair.call(Name::VM_buf_loadfile, &[Text(0), Number(0.0)]);
        assert!(output.contains("list 0 flags 0, 3 of 128"), "{output}");
        pair.run(&Action::Flush);
        oracle_set_file(c"xx".as_ptr(), null(), 0);
    }
    pair.run(&Action::Flush);
}

#[test]
fn large_lists_match() {
    let _guard = lock();
    let mut pair = Pair::new(&FEW);
    // One with a high number needs those before it.
    pair.run(&Action::Find(200, 1));
    pair.run(&Action::Find(70, 0));
    pair.run(&Action::Find(70, 1));
    for place in [127, 128, 129, 1000, 999_999] {
        pair.run(&Action::Set(200, place, Some(3)));
        pair.call(Name::VM_buf_getsize, &[Number(200.0)]);
    }
    pair.run(&Action::Set(200, 999_999, None));
    pair.run(&Action::Set(200, 1_100_000, Some(2)));
    pair.call(Name::VM_bufstr_add, &[Number(200.0), Text(2), Number(1.0)]);
    pair.run(&Action::Del(200));
    // The number is used again.
    pair.call(Name::VM_buf_create, &[]);
    pair.run(&Action::Flush);
    pair.call(Name::VM_buf_create, &[]);
    pair.run(&Action::Flush);
}

/// C also leaves a file open if there is no list for its lines.
#[test]
fn files_are_closed() {
    let _guard = lock();
    with_files(|| {
        let mut pair = Pair::new(&FEW);
        // SAFETY: only this thread opens files here.
        unsafe {
            let before = oracle_open_files();
            pair.call(Name::VM_buf_loadfile, &[Text(26), Number(3.0)]);
            assert_eq!(oracle_open_files(), before + 1);
        }
        pair.call(Name::VM_buf_create, &[]);
        // SAFETY: as before.
        unsafe {
            let before = oracle_open_files();
            pair.call(Name::VM_buf_loadfile, &[Text(26), Number(0.0)]);
            assert_eq!(oracle_open_files(), before);
        }
        pair.run(&Action::Flush);
    });
}

/// With `prvm_stringdebug`, each use of a wrong number of a text prints a message.
#[test]
fn wrong_numbers_of_texts_match() {
    let _guard = lock();
    // SAFETY: only the holder of the lock changes it.
    unsafe { oracle_text_settings(true, false) };
    let mut pair = Pair::new(&FEW);
    pair.call(Name::VM_buf_create, &[]);
    pair.call(Name::VM_bufstr_add, &[Number(0.0), Text(2), Number(1.0)]);
    let [first, second] = [-5, -6].map(|x: i32| Number(f32::from_bits(x as u32)));
    let list = Number(0.0);
    let mut different = Vec::new();
    for (name, values) in [
        (Name::VM_buf_create, vec![first]),
        (Name::VM_buf_implode, vec![list, first]),
        (Name::VM_bufstr_set, vec![list, list, first]),
        (Name::VM_bufstr_add, vec![list, first, list]),
        (Name::VM_buf_loadfile, vec![first, list]),
        (Name::VM_buf_cvarlist, vec![list, first, second]),
        (Name::VM_bufstr_find, vec![list, first, Number(1.0)]),
        (Name::VM_bufstr_find, vec![list, first, Number(9.0)]),
        (Name::VM_matchpattern, vec![first, second, Number(1.0)]),
        (Name::VM_matchpattern, vec![first, second, Number(9.0)]),
    ] {
        let action = Action::Call(name, values);
        let [c, rust] = [0, 1].map(|version| pair.act(version, &action));
        if c != rust {
            different.push(format!("{action:?}\nC:\n{c}\nRust:\n{rust}"));
        }
    }
    pair.run(&Action::Flush);
    // SAFETY: as before.
    unsafe { oracle_text_settings(false, false) };
    assert!(different.is_empty(), "{}", different.join("\n"));
}

/// Arguments that the random programs don't have.
#[test]
fn rare_arguments_match() {
    let _guard = lock();
    let long = [b'p'; 1500];
    let texts: [&[u8]; 6] = [b"string", b"a", b"r_f?v", b"sv_a?", b"", &long];
    let mut pair = Pair::new(&texts);
    pair.call(Name::VM_buf_create, &[]);
    let list = Number(0.0);
    // A pattern without a star.
    let output = pair.call(Name::VM_buf_cvarlist, &[list, Text(2)]);
    assert!(output.contains("r_fov"), "{output}");
    pair.call(Name::VM_buf_cvarlist, &[list, Text(4), Text(3)]);
    // The order is a whole number.
    pair.call(Name::VM_bufstr_free, &[list, Number(2.0)]);
    for order in [0.5, -0.9, -1.0] {
        pair.call(Name::VM_bufstr_add, &[list, Text(1), Number(order)]);
    }
    // Only 8 bits of the flags are kept, and lists that aren't in use yet get new ones.
    for (number, flags) in [
        (3, 0x1fe),
        (3, 1),
        (3, 2),
        (1, 0x103),
        (1, 0),
        (2, 0x80),
        (2, 4),
    ] {
        pair.run(&Action::Find(number, flags));
    }
    // Paths are cut off.
    // SAFETY: only the holder of the lock changes it.
    unsafe { oracle_set_checks(1) };
    let output = pair.call(Name::VM_buf_loadfile, &[Text(5), list]);
    assert!(output.contains("failed to open file"), "{output}");
    // SAFETY: as before.
    unsafe { oracle_set_checks(0) };
    pair.run(&Action::Flush);
}
